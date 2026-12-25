import { Code, ConnectError } from "@connectrpc/connect";
import { create } from "@bufbuild/protobuf";
import { farewellClient } from "$lib/grpc";
import {
    LeaveRequestSchema,
    type ShareEvent,
} from "$lib/grpc/gen/folder/v1/share_pb";
import * as m from "$lib/paraglide/messages";

/** The server sends something every 5 seconds, so a silent connection is dead. */
const SILENCE_TIMEOUT_MS = 15_000;

const MAX_RETRY_DELAY_MS = 5_000;

/** How many times to try if the server has not answered even once. */
const MAX_FIRST_ATTEMPTS = 4;

/** Another attempt would end with the same error. */
function isFinalError(e: unknown): boolean {
    return (
        !(e instanceof ConnectError) ||
        [
            Code.InvalidArgument,
            Code.NotFound,
            Code.PermissionDenied,
            Code.Unimplemented,
        ].includes(e.code)
    );
}

/** Waits before the next attempt, but not after the network or the tab is back. */
async function retryDelay(attempt: number, signal?: AbortSignal) {
    if (signal?.aborted) return;

    const events = new AbortController();
    await new Promise<void>((resolve) => {
        const options = { signal: events.signal };
        const timer = setTimeout(
            resolve,
            Math.min(500 * 2 ** attempt, MAX_RETRY_DELAY_MS)
        );
        events.signal.addEventListener("abort", () => clearTimeout(timer));

        window.addEventListener("online", () => resolve(), options);
        document.addEventListener("visibilitychange", () => resolve(), options);
        signal?.addEventListener("abort", () => resolve(), options);
    });
    events.abort();
}

/** Repeats a request that is safe to repeat until the server answers. */
export async function retryRequest<T>(request: () => Promise<T>): Promise<T> {
    for (let attempt = 0; ; attempt++) {
        try {
            return await request();
        } catch (e) {
            if (isFinalError(e) || attempt + 1 >= MAX_FIRST_ATTEMPTS) throw e;
        }
        await retryDelay(attempt);
    }
}

export function describeShareError(e: unknown): string {
    if (e instanceof ConnectError) {
        return e.code === Code.NotFound
            ? m["share.session.closed"]()
            : m["share.errors.connection"]();
    }
    return e instanceof Error ? e.message : String(e);
}

/** A participant's side of a share session, which survives lost connections. */
export class ShareConnection {
    isReconnecting = $state(false);
    sessionId: string | undefined;

    private publicKey: Uint8Array | undefined;
    private readonly controller = new AbortController();

    constructor() {
        window.addEventListener("pagehide", () => this.close(), {
            signal: this.controller.signal,
        });
    }

    get isClosed(): boolean {
        return this.controller.signal.aborted;
    }

    /** Leaves the session, so the other participant does not wait in vain. */
    close() {
        if (this.isClosed) return;
        this.controller.abort();

        if (this.sessionId && this.publicKey) {
            farewellClient
                .leave(
                    create(LeaveRequestSchema, {
                        sessionId: this.sessionId,
                        publicKey: this.publicKey,
                    })
                )
                // The server closes the abandoned session by itself later
                .catch(() => {});
        }
    }

    /**
     * Events of the session until it is closed by either side. After a
     * reconnection the server repeats those that are still relevant.
     */
    async *events(
        publicKey: Uint8Array,
        connect: (
            sessionId: string | undefined,
            signal: AbortSignal
        ) => AsyncIterable<ShareEvent>
    ): AsyncGenerator<ShareEvent["event"]> {
        this.publicKey = publicKey;

        for (let attempt = 0; !this.isClosed; attempt++) {
            const attemptController = new AbortController();
            const signal = AbortSignal.any([
                this.controller.signal,
                attemptController.signal,
            ]);

            let silenceTimer: ReturnType<typeof setTimeout> | undefined;
            const expectMessage = () => {
                clearTimeout(silenceTimer);
                silenceTimer = setTimeout(
                    () => attemptController.abort(),
                    SILENCE_TIMEOUT_MS
                );
            };

            try {
                expectMessage();
                for await (const { sessionId, event } of connect(
                    this.sessionId,
                    signal
                )) {
                    if (this.isClosed) return;
                    expectMessage();

                    attempt = 0;
                    this.sessionId = sessionId;
                    this.isReconnecting = false;

                    // A message without an event only keeps the connection alive
                    if (event.case) yield event;
                    if (event.case === "sessionClosed") return;
                }
            } catch (e) {
                if (this.isClosed) return;
                if (
                    isFinalError(e) ||
                    (!this.sessionId && attempt + 1 >= MAX_FIRST_ATTEMPTS)
                ) {
                    throw e;
                }
            } finally {
                clearTimeout(silenceTimer);
                attemptController.abort();
            }

            this.isReconnecting = true;
            await retryDelay(attempt, this.controller.signal);
        }
    }
}
