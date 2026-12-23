import { env } from "$env/dynamic/public";
import {
    FilesService,
    type FileView,
    type InitiateUploadRequest,
    UploadRequestSchema,
} from "$lib/grpc/gen/folder/v1/files_pb";
import {
    create,
    type DescMethodUnary,
    type MessageInitShape,
    toBinary,
} from "@bufbuild/protobuf";
import { Code, ConnectError } from "@connectrpc/connect";
import { encodeEnvelope } from "@connectrpc/connect/protocol";
import { createGrpcWebTransport } from "@connectrpc/connect-web";

/** Abort when the server neither takes data nor answers for this long. */
const STALL_TIMEOUT_MS = 60_000;

type UploadPart = NonNullable<
    MessageInitShape<typeof UploadRequestSchema>["part"]
>;

/** Whether the browser can send a request body as a stream. */
export function supportsStreamUpload(): boolean {
    let isDuplexRead = false;

    // Browsers without support never read `duplex` and turn the stream into
    // text, which sets a content type.
    const { headers } = new Request(location.origin, {
        method: "POST",
        body: new ReadableStream(),
        get duplex() {
            isDuplexRead = true;
            return "half";
        },
    } as RequestInit);

    return isDuplexRead && !headers.has("Content-Type");
}

/**
 * Uploads a file as one streaming request. `parts` is read only as fast as the
 * network takes the data.
 *
 * Works only over HTTP/2 or newer: with HTTP/1.1 the browser refuses to send.
 */
export async function streamUpload(
    header: InitiateUploadRequest,
    parts: AsyncIterator<UploadPart>,
    signal: AbortSignal
): Promise<FileView> {
    const stall = new AbortController();
    let stallTimer: ReturnType<typeof setTimeout>;

    function watchStall() {
        clearTimeout(stallTimer);
        stallTimer = setTimeout(() => stall.abort(), STALL_TIMEOUT_MS);
    }

    const transport = createGrpcWebTransport({
        baseUrl: env.PUBLIC_BACKEND_URL,
        // The transport encodes the header, the other parts follow it here.
        fetch: (input, init) => {
            const first = init!.body as Uint8Array<ArrayBuffer>;
            const body = new ReadableStream<Uint8Array>(
                {
                    start: (controller) => controller.enqueue(first),
                    async pull(controller) {
                        watchStall();
                        const { done, value } = await parts.next();
                        if (done) {
                            controller.close();
                            return;
                        }

                        const message = create(UploadRequestSchema, {
                            part: value,
                        });
                        controller.enqueue(
                            encodeEnvelope(
                                0,
                                toBinary(UploadRequestSchema, message)
                            )
                        );
                    },
                },
                { highWaterMark: 0 }
            );

            return fetch(input, {
                ...init,
                body,
                duplex: "half",
            } as RequestInit);
        },
    });

    watchStall();
    try {
        // The transport refuses client streaming, but on the wire it differs
        // from a unary call only in the number of messages in the body.
        const { message } = await transport.unary(
            FilesService.method.upload as unknown as DescMethodUnary<
                typeof UploadRequestSchema,
                typeof FilesService.method.upload.output
            >,
            AbortSignal.any([signal, stall.signal]),
            undefined,
            undefined,
            { part: { case: "header", value: header } }
        );
        return message;
    } catch (error) {
        if (stall.signal.aborted) {
            throw new ConnectError("connection stalled", Code.Unavailable);
        }
        throw error;
    } finally {
        clearTimeout(stallTimer!);
    }
}
