import { exportKeyToArray } from "$lib/crypt";
import { encryptFileMetadata } from "$lib/crypt/fileKey";
import { ChunkEncryptor } from "$lib/files/gcm";
import type { UploadSource } from "$lib/files/sources";
import { createUploadClient, fileClient } from "$lib/grpc";
import { streamUpload, supportsStreamUpload } from "$lib/grpc/streamUpload";
import type { OwnedFolderRef } from "$lib/grpc/gen/folder/v1/common_pb";
import {
    DeleteRequestSchema,
    FileMetadataSchema,
    type FileView,
    type InitiateUploadRequest,
    InitiateUploadRequestSchema,
    ListFilesRequestSchema,
    UploadChunkRequestSchema,
} from "$lib/grpc/gen/folder/v1/files_pb";
import * as m from "$lib/paraglide/messages";
import { activeFolder } from "$lib/stores/folder.svelte";
import { limitsStore } from "$lib/stores/limits.svelte";
import { formatBytes } from "$lib/utils";
import { create } from "@bufbuild/protobuf";
import { Code, ConnectError } from "@connectrpc/connect";

/** Size of the pieces that a streamed file is read and encrypted in. */
const STREAM_PART_BYTES = 256 * 1024;

const MAX_PARALLEL_UPLOADS = 3;

/**
 * Small files mostly wait for answers instead of using the network, so more of
 * them run at once. Only for streams: over HTTP/1.1 the browser allows 6
 * connections, and uploads would leave none for other requests.
 */
const MAX_PARALLEL_SMALL_UPLOADS = 8;
const SMALL_FILE_BYTES = 1024 * 1024;

/** Pauses before automatic retries. When they run out, the upload fails. */
const RETRY_DELAYS_MS = [1_000, 3_000, 8_000];

const SPEED_SAMPLE_MS = 500;
const SPEED_WINDOW_SAMPLES = 10;

type Status =
    | { case: "queued" }
    | { case: "uploading" }
    /** Everything is sent, the server has not confirmed the file yet. */
    | { case: "finishing" }
    /** The connection failed, the upload will start again by itself. */
    | { case: "retrying" }
    | { case: "completed" }
    | { case: "error"; error: string; canRetry: boolean };

class UploadFailure extends Error {
    constructor(
        message: string,
        /** Trying the same file again can succeed. */
        readonly canRetry: boolean,
        /** Worth trying again without asking the user. */
        readonly isTransient = false
    ) {
        super(message);
    }
}

function toFailure(error: unknown): UploadFailure {
    if (error instanceof UploadFailure) return error;

    // The browser lost access to the file: it was moved, changed or deleted.
    if (error instanceof DOMException) {
        return new UploadFailure(m["upload.errors.unreadable"](), false);
    }

    const { code, rawMessage } = ConnectError.from(error);

    switch (code) {
        case Code.Unauthenticated:
            return new UploadFailure(m["upload.errors.no-access"](), false);
        case Code.NotFound:
            return new UploadFailure(m["folders.errors.not-found"](), false);
        case Code.Aborted:
            if (rawMessage.includes("full")) {
                return new UploadFailure(
                    m["upload.errors.folder-full"](),
                    true
                );
            }
            if (rawMessage.includes("file is too large")) {
                return new UploadFailure(tooLargeMessage(), false);
            }
            break;
        case Code.InvalidArgument:
            return new UploadFailure(
                m["common.errors.generic"]({ error: rawMessage }),
                false
            );
        case Code.Unavailable:
            return new UploadFailure(
                m["upload.errors.connection"](),
                true,
                true
            );
    }

    return new UploadFailure(
        m["common.errors.generic"]({ error: rawMessage }),
        true,
        true
    );
}

function tooLargeMessage(): string {
    return m["upload.errors.too-large"]({
        limit: formatBytes(limitsStore.data?.maxFileSize ?? 0),
    });
}

/** Why a file can never be uploaded, or null if nothing is wrong with it. */
export function fileProblem(file: File): string | null {
    if (file.size === 0) return m["upload.errors.empty"]();

    const limit = limitsStore.data?.maxFileSize;
    if (limit !== undefined && file.size > limit) return tooLargeMessage();

    return null;
}

/**
 * Why a directory does not fit, or null if it does. A directory is checked as
 * a whole, so that it is not cut off in the middle.
 */
export function directoryProblem(
    sources: UploadSource[],
    /** Files and bytes that the folder holds or is about to receive. */
    used: { files: number; bytes: number }
): string | null {
    const limits = limitsStore.data;
    if (!limits) return null;

    const valid = sources.filter(({ file }) => fileProblem(file) === null);
    const bytes = valid.reduce((sum, { file }) => sum + file.size, 0);
    const freeFiles = Math.max(0, limits.maxFilesPerFolder - used.files);
    const freeBytes = Math.max(0, Number(limits.maxFolderSize) - used.bytes);

    if (valid.length > freeFiles) {
        return m["upload.errors.directory-too-many"]({
            count: valid.length,
            free: freeFiles,
        });
    }
    if (bytes > freeBytes) {
        return m["upload.errors.directory-too-large"]({
            size: formatBytes(bytes, 1),
            free: formatBytes(freeBytes, 1),
        });
    }

    return null;
}

/** Waits before a retry, and for the network when the device is offline. */
async function waitForRetry(delay: number, signal: AbortSignal) {
    await new Promise<void>((resolve) => {
        const timer = setTimeout(resolve, delay);
        signal.addEventListener(
            "abort",
            () => {
                clearTimeout(timer);
                resolve();
            },
            { once: true }
        );
    });

    if (navigator.onLine || signal.aborted) return;

    await new Promise<void>((resolve) => {
        window.addEventListener("online", () => resolve(), {
            once: true,
            signal,
        });
        signal.addEventListener("abort", () => resolve(), { once: true });
    });
}

export class UploadItem {
    readonly id = crypto.randomUUID();
    status = $state<Status>({ case: "queued" });
    sentBytes = $state(0);

    controller = new AbortController();

    /**
     * IV of the metadata sent with the last chunk. It is unique, so it shows
     * whether the server stored the file when its answer got lost.
     */
    unconfirmedIv: string | null = null;

    constructor(
        readonly file: File,
        /** The name of the file, with its directories if it has any. */
        readonly path: string,
        readonly folderKey: CryptoKey,
        readonly folder: OwnedFolderRef
    ) {}

    get folderId(): string {
        return this.folder.folderId!!.value;
    }

    get isActive(): boolean {
        return this.status.case !== "completed" && this.status.case !== "error";
    }

    /** 100 only after the server has confirmed the file. */
    get percent(): number {
        if (this.status.case === "completed") return 100;
        return Math.min(
            99,
            Math.floor((this.sentBytes / this.file.size) * 100)
        );
    }
}

type UploadedListener = (folderId: string, file: FileView) => void;

class UploadStore {
    items = $state<UploadItem[]>([]);

    /** Bytes per second over the last few seconds. */
    speed = $state(0);

    isActive = $derived(this.items.some((item) => item.isActive));

    #listeners = new Set<UploadedListener>();
    #speedTimer: ReturnType<typeof setInterval> | null = null;
    #transferred = 0;

    /** Unknown until the first stream succeeds or fails. */
    #canStream: boolean | null = null;

    /** Calls `listener` for every finished file. Returns the unsubscriber. */
    onUploaded(listener: UploadedListener): () => void {
        this.#listeners.add(listener);
        return () => this.#listeners.delete(listener);
    }

    addFiles(
        sources: UploadSource[],
        key: CryptoKey,
        ownedFolderRef: OwnedFolderRef
    ) {
        for (const { file, path } of sources) {
            const item = new UploadItem(file, path, key, ownedFolderRef);
            const failure = this.#checkLimits(item);

            if (failure) this.#fail(item, failure);
            this.items.push(item);
        }

        this.#schedule();
    }

    retry(item: UploadItem) {
        if (item.status.case !== "error") return;

        const failure = this.#checkLimits(item);
        if (failure) {
            this.#fail(item, failure);
            return;
        }

        item.controller = new AbortController();
        item.sentBytes = 0;
        item.status = { case: "queued" };
        this.#schedule();
    }

    remove(item: UploadItem) {
        item.controller.abort();
        this.items = this.items.filter((i) => i.id !== item.id);
        this.#schedule();
    }

    removeAll(folderId: string) {
        for (const item of this.items) {
            if (item.folderId === folderId) item.controller.abort();
        }
        this.items = this.items.filter((i) => i.folderId !== folderId);
        this.#schedule();
    }

    /** Files and bytes that are still on their way to the folder. */
    pending(folderId: string): { files: number; bytes: number } {
        const items = this.items.filter(
            (i) => i.folderId === folderId && i.isActive
        );
        return {
            files: items.length,
            bytes: items.reduce((sum, i) => sum + i.file.size, 0),
        };
    }

    #fail(item: UploadItem, failure: UploadFailure) {
        item.status = {
            case: "error",
            error: failure.message,
            canRetry: failure.canRetry,
        };
    }

    #checkLimits(item: UploadItem): UploadFailure | null {
        const problem = fileProblem(item.file);
        if (problem) return new UploadFailure(problem, false);

        const limits = limitsStore.data;
        const usage = activeFolder.usage;
        if (!limits || !usage || activeFolder.id?.value !== item.folderId) {
            return null;
        }

        const pending = this.pending(item.folderId);

        if (
            usage.files + pending.files >= limits.maxFilesPerFolder ||
            usage.bytes + pending.bytes + item.file.size > limits.maxFolderSize
        ) {
            return new UploadFailure(m["upload.errors.folder-full"](), true);
        }

        return null;
    }

    /** How many uploads may run at once for this file to be one of them. */
    #parallelLimit(item: UploadItem): number {
        return this.#canStream === true && item.file.size <= SMALL_FILE_BYTES
            ? MAX_PARALLEL_SMALL_UPLOADS
            : MAX_PARALLEL_UPLOADS;
    }

    #schedule() {
        let running = this.items.filter(
            (i) => i.isActive && i.status.case !== "queued"
        ).length;

        for (const item of this.items) {
            if (item.status.case !== "queued") continue;
            if (running >= this.#parallelLimit(item)) continue;

            running++;
            item.status = { case: "uploading" };
            this.#run(item).finally(() => this.#schedule());
        }

        if (this.isActive) {
            this.#startSpeedMeter();
        } else {
            this.#stopSpeedMeter();
            // Finished files count towards the total only while others run.
            this.items = this.items.filter(
                (i) => i.status.case !== "completed"
            );
        }
    }

    async #run(item: UploadItem) {
        const { signal } = item.controller;

        for (let attempt = 0; ; attempt++) {
            this.#canStream ??= supportsStreamUpload() ? null : false;
            const isStream = this.#canStream !== false && attempt === 0;

            try {
                const file =
                    (await this.#findUnconfirmed(item, signal)) ??
                    (await this.#upload(item, isStream, signal));

                await this.#verifySize(item, file);

                if (signal.aborted) return;

                item.status = { case: "completed" };
                this.#listeners.forEach((notify) =>
                    notify(item.folderId, file)
                );
                return;
            } catch (error) {
                if (signal.aborted) return;

                console.error("Upload failed:", error);
                const failure = toFailure(error);

                // A first stream that breaks usually means that the server is
                // reachable only over HTTP/1.1. Send the file in chunks.
                if (
                    isStream &&
                    this.#canStream !== true &&
                    failure.isTransient &&
                    !item.unconfirmedIv
                ) {
                    this.#canStream = false;
                    attempt--;
                    continue;
                }

                if (!failure.isTransient || attempt >= RETRY_DELAYS_MS.length) {
                    this.#fail(item, failure);
                    return;
                }

                item.status = { case: "retrying" };
                await waitForRetry(RETRY_DELAYS_MS[attempt], signal);
                if (signal.aborted) return;
            }
        }
    }

    /**
     * If the connection broke while the last chunk was being confirmed, the
     * file may be stored already. Sending it again would duplicate it.
     */
    async #findUnconfirmed(
        item: UploadItem,
        signal: AbortSignal
    ): Promise<FileView | null> {
        if (!item.unconfirmedIv) return null;

        const { files } = await fileClient.listFiles(
            create(ListFilesRequestSchema, { folder: item.folder.folderId }),
            { signal }
        );
        const found = files.find(
            (f) => f.metadata?.value?.meta?.iv === item.unconfirmedIv
        );

        item.unconfirmedIv = null;
        return found ?? null;
    }

    /**
     * Browsers silently resend a request when a reused connection breaks, so
     * the server can store a chunk twice. Such a file cannot be decrypted.
     */
    async #verifySize(item: UploadItem, file: FileView) {
        if (Number(file.size) === item.file.size) return;

        await fileClient.delete(
            create(DeleteRequestSchema, {
                folder: item.folder,
                fileId: file.id,
            })
        );
        throw new Error(
            `The server stored ${file.size} of ${item.file.size} bytes`
        );
    }

    async #upload(
        item: UploadItem,
        isStream: boolean,
        signal: AbortSignal
    ): Promise<FileView> {
        const { key, metadata } = await encryptFileMetadata(
            item.folderKey,
            new TextEncoder().encode(
                JSON.stringify({ path: item.path, type: item.file.type })
            )
        );
        const header = create(InitiateUploadRequestSchema, {
            metadata: create(FileMetadataSchema, { value: metadata }),
            folder: item.folder,
        });
        const encryptor = new ChunkEncryptor(await exportKeyToArray(key));

        item.sentBytes = 0;
        item.status = { case: "uploading" };

        const file = isStream
            ? await this.#sendStream(item, header, encryptor, signal)
            : await this.#sendChunks(item, header, encryptor, signal);

        item.unconfirmedIv = null;
        return file;
    }

    #setSent(item: UploadItem, bytes: number) {
        this.#transferred += Math.max(0, bytes - item.sentBytes);
        item.sentBytes = bytes;
    }

    async #sendStream(
        item: UploadItem,
        header: InitiateUploadRequest,
        encryptor: ChunkEncryptor,
        signal: AbortSignal
    ): Promise<FileView> {
        const { file } = item;
        const setSent = (bytes: number) => this.#setSent(item, bytes);

        let readError: unknown;

        async function* parts() {
            try {
                for (let at = 0; at < file.size; at += STREAM_PART_BYTES) {
                    // The next part is requested once the last one is taken.
                    setSent(at);

                    const part = file.slice(at, at + STREAM_PART_BYTES);
                    yield {
                        case: "data" as const,
                        value: await encryptor.encrypt(
                            new Uint8Array(await part.arrayBuffer())
                        ),
                    };
                }
            } catch (error) {
                // The request fails with a network error that hides this one.
                readError = error;
                throw error;
            }

            setSent(file.size);
            item.status = { case: "finishing" };
            item.unconfirmedIv = header.metadata!!.value!!.meta!!.iv;
            yield { case: "vault" as const, value: await encryptor.finish() };
        }

        try {
            const view = await streamUpload(header, parts(), signal);
            this.#canStream = true;
            return view;
        } catch (error) {
            throw readError ?? error;
        }
    }

    async #sendChunks(
        item: UploadItem,
        header: InitiateUploadRequest,
        encryptor: ChunkEncryptor,
        signal: AbortSignal
    ): Promise<FileView> {
        const { file } = item;
        let confirmedBytes = 0;
        let chunkLength = 0;
        let isLast = false;

        const client = createUploadClient((fraction) => {
            if (signal.aborted) return;

            this.#setSent(
                item,
                confirmedBytes + Math.floor(chunkLength * fraction)
            );
            if (isLast && fraction >= 1) item.status = { case: "finishing" };
        });

        const { uploadId, chunkSize } = await client.initiateUpload(header, {
            signal,
        });

        if (!(chunkSize > 0)) {
            throw new Error(`Invalid chunk size: ${chunkSize}`);
        }

        while (true) {
            const chunk = new Uint8Array(
                await file
                    .slice(confirmedBytes, confirmedBytes + chunkSize)
                    .arrayBuffer()
            );
            isLast = confirmedBytes + chunk.length >= file.size;

            const chunkData = await encryptor.encrypt(chunk);
            const vault = isLast ? await encryptor.finish() : undefined;

            chunkLength = chunk.length;
            if (isLast)
                item.unconfirmedIv = header.metadata!!.value!!.meta!!.iv;

            const { result } = await client.uploadChunk(
                create(UploadChunkRequestSchema, {
                    uploadId,
                    chunkData,
                    vault,
                }),
                { signal }
            );

            confirmedBytes += chunk.length;
            chunkLength = 0;
            this.#setSent(item, confirmedBytes);

            if (isLast) {
                if (result.case !== "file") {
                    throw new Error("The server did not return the file");
                }
                return result.value;
            }
        }
    }

    #startSpeedMeter() {
        if (this.#speedTimer) return;

        const samples = [this.#transferred];
        this.#speedTimer = setInterval(() => {
            samples.push(this.#transferred);
            if (samples.length > SPEED_WINDOW_SAMPLES + 1) samples.shift();

            const seconds = ((samples.length - 1) * SPEED_SAMPLE_MS) / 1000;
            this.speed = (samples[samples.length - 1] - samples[0]) / seconds;
        }, SPEED_SAMPLE_MS);
    }

    #stopSpeedMeter() {
        if (this.#speedTimer) clearInterval(this.#speedTimer);
        this.#speedTimer = null;
        this.speed = 0;
    }
}

export const uploadStore = new UploadStore();
