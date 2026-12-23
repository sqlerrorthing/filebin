import { exportKeyToArray } from "$lib/crypt";
import { ChunkDecryptor } from "$lib/files/gcm";
import { fileClient } from "$lib/grpc";
import type { FileId, FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
import { DownloadRequestSchema } from "$lib/grpc/gen/folder/v1/files_pb";
import * as m from "$lib/paraglide/messages";
import { create } from "@bufbuild/protobuf";

export interface Metadata {
    path: string;
    type: string;
}

export interface DecryptedFileView {
    id: FileId;
    metadata: Metadata;
    size: bigint;
}

export type PreviewKind = "image" | "video" | "audio" | "text";

/** How much is decrypted at once. Must be a multiple of 16. */
const CHUNK_BYTES = 5 * 1024 * 1024;

const MAX_TEXT_PREVIEW_BYTES = 1024 * 1024;

const PREVIEW_IMAGES = new Set([
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
    "image/bmp",
]);

/**
 * How a file can be previewed, or null if it cannot.
 *
 * The type comes from the uploader. SVG and other markup are left out on
 * purpose: opened from a blob URL, they could run scripts on our origin.
 */
export function previewKind(file: DecryptedFileView): PreviewKind | null {
    const type = file.metadata.type ?? "";

    if (PREVIEW_IMAGES.has(type)) return "image";
    if (/^video\/[\w.-]+$/.test(type)) return "video";
    if (/^audio\/[\w.-]+$/.test(type)) return "audio";
    if (
        (type.startsWith("text/") || type === "application/json") &&
        file.size <= MAX_TEXT_PREVIEW_BYTES
    ) {
        return "text";
    }

    return null;
}

/**
 * Downloads a file and decrypts it on the way. Decrypted pieces go into blobs,
 * which the browser can keep on disk, so the page never holds the whole file.
 *
 * The result is returned only after the authentication tag has been checked.
 * `onProgress` receives 0 to 100.
 */
export async function fetchFile(
    file: DecryptedFileView,
    folder: FolderId,
    key: CryptoKey,
    onProgress: (percent: number) => void,
    signal: AbortSignal
): Promise<Blob> {
    const totalSize = Number(file.size);
    const rawKey = await exportKeyToArray(key);

    const blobs: Blob[] = [];
    const chunk = new Uint8Array(CHUNK_BYTES);
    let chunkLength = 0;

    let decryptor: ChunkDecryptor | undefined;
    let received = 0;

    async function flush() {
        const encrypted = chunk.subarray(0, chunkLength);
        blobs.push(new Blob([await decryptor!!.decrypt(encrypted)]));
        chunkLength = 0;
    }

    for await (const { vault, blob } of fileClient.download(
        create(DownloadRequestSchema, { file: file.id, folder }),
        { signal }
    )) {
        if (!decryptor) {
            if (!vault) throw new Error(m["crypto.errors.decrypt"]());
            decryptor = new ChunkDecryptor(rawKey, vault);
        }

        // Parts arrive in any size, but only whole chunks can be decrypted.
        let part = blob?.part ?? new Uint8Array(0);
        received += part.length;

        while (part.length > 0) {
            const taken = part.subarray(0, CHUNK_BYTES - chunkLength);
            chunk.set(taken, chunkLength);
            chunkLength += taken.length;
            part = part.subarray(taken.length);

            if (chunkLength === CHUNK_BYTES) await flush();
        }

        onProgress(Math.min(100, Math.floor((received / totalSize) * 100)));
    }

    if (!decryptor || received !== totalSize) {
        throw new Error(`Received ${received} of ${totalSize} bytes`);
    }

    await flush();
    try {
        decryptor.finish();
    } catch (error) {
        console.error("Failed to decrypt file:", error);
        throw new Error(m["crypto.errors.decrypt"]());
    }

    return new Blob(blobs);
}

export function saveFile(name: string, data: Blob) {
    const url = URL.createObjectURL(data);

    const a = document.createElement("a");
    a.href = url;
    a.download = name || "downloaded_file";
    document.body.appendChild(a);
    a.click();
    a.remove();

    // Some mobile browsers read the blob only after the click has returned.
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
