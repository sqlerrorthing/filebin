import { env } from "$env/dynamic/public";
import { exportKey } from "$lib/crypt";
import type { DecryptedFileView } from "$lib/files/download";
import { splitPath } from "$lib/files/tree";
import type { FolderId } from "$lib/grpc/gen/folder/v1/common_pb";

/**
 * A direct link to the decrypted content of a file. The server decrypts it, so
 * unlike other links this one sends the key of the folder to the server.
 */
export async function rawFileUrl(
    file: DecryptedFileView,
    folder: FolderId,
    key: CryptoKey
): Promise<string> {
    const backend = env.PUBLIC_BACKEND_URL.replace(/\/+$/, "");
    const path = splitPath(file.metadata.path)
        .map(encodeURIComponent)
        .join("/");

    return `${backend}/raw/${folder.value}/${path}?key=${await exportKey(key)}`;
}
