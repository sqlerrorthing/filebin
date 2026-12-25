import { createClient } from "@connectrpc/connect";
import { createGrpcWebTransport } from "@connectrpc/connect-web";
import { env } from "$env/dynamic/public";
import { FolderService } from "$lib/grpc/gen/folder/v1/folder_pb";
import { FilesService } from "$lib/grpc/gen/folder/v1/files_pb";
import { ShareService } from "$lib/grpc/gen/folder/v1/share_pb";
import { xhrFetch } from "./xhrFetch";

const transport = createGrpcWebTransport({
    baseUrl: env.PUBLIC_BACKEND_URL,
});

export const folderClient = createClient(FolderService, transport);
export const fileClient = createClient(FilesService, transport);
export const shareClient = createClient(ShareService, transport);

/** A share client whose requests are sent even if the page is being closed. */
export const farewellClient = createClient(
    ShareService,
    createGrpcWebTransport({
        baseUrl: env.PUBLIC_BACKEND_URL,
        fetch: (input, init) => fetch(input, { ...init, keepalive: true }),
    })
);

/** A files client that reports how much of each request body has been sent. */
export function createUploadClient(onProgress: (fraction: number) => void) {
    return createClient(
        FilesService,
        createGrpcWebTransport({
            baseUrl: env.PUBLIC_BACKEND_URL,
            fetch: xhrFetch(onProgress),
        })
    );
}
