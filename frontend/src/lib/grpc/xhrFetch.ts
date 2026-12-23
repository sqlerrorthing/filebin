import { Code, ConnectError } from "@connectrpc/connect";

/** Abort a request when no byte moves in either direction for this long. */
const STALL_TIMEOUT_MS = 60_000;

/**
 * A `fetch` replacement built on XMLHttpRequest, because `fetch` cannot report
 * how much of a request body has been sent.
 *
 * `onProgress` receives the sent share of the body, from 0 to 1.
 */
export function xhrFetch(
    onProgress: (fraction: number) => void
): typeof globalThis.fetch {
    return (input, init) =>
        new Promise<Response>((resolve, reject) => {
            const signal = init?.signal;

            if (signal?.aborted) {
                reject(signal.reason);
                return;
            }

            const xhr = new XMLHttpRequest();
            let stallTimer: ReturnType<typeof setTimeout>;

            const onAbort = () => xhr.abort();

            function settle(action: () => void) {
                clearTimeout(stallTimer);
                signal?.removeEventListener("abort", onAbort);
                action();
            }

            function fail(message: string) {
                settle(() =>
                    reject(new ConnectError(message, Code.Unavailable))
                );
            }

            function watchStall() {
                clearTimeout(stallTimer);
                stallTimer = setTimeout(() => {
                    fail("connection stalled");
                    xhr.abort();
                }, STALL_TIMEOUT_MS);
            }

            xhr.open(
                init?.method ?? "GET",
                input instanceof Request ? input.url : input
            );
            xhr.responseType = "arraybuffer";

            new Headers(init?.headers).forEach((value, name) =>
                xhr.setRequestHeader(name, value)
            );

            xhr.upload.onprogress = (event) => {
                watchStall();
                if (event.lengthComputable && event.total > 0) {
                    onProgress(event.loaded / event.total);
                }
            };
            xhr.onprogress = watchStall;

            xhr.onerror = () => fail("connection lost");
            xhr.onabort = () => settle(() => reject(signal?.reason));
            xhr.onload = () =>
                settle(() => {
                    const headers = new Headers();
                    for (const line of xhr
                        .getAllResponseHeaders()
                        .trim()
                        .split(/[\r\n]+/)) {
                        const separator = line.indexOf(":");
                        if (separator > 0) {
                            headers.append(
                                line.slice(0, separator),
                                line.slice(separator + 1).trim()
                            );
                        }
                    }

                    resolve(
                        new Response(xhr.response, {
                            status: xhr.status,
                            statusText: xhr.statusText,
                            headers,
                        })
                    );
                });

            signal?.addEventListener("abort", onAbort, { once: true });
            watchStall();
            xhr.send(init?.body as XMLHttpRequestBodyInit | null | undefined);
        });
}
