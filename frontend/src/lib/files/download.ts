import { decryptBlob } from "$lib/crypt";
import { fileClient } from "$lib/grpc";
import type { FileId, FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
import {
    EncryptedBlobsSchema,
    type EncryptedVault,
} from "$lib/grpc/gen/folder/v1/encryption_pb";
import { DownloadRequestSchema } from "$lib/grpc/gen/folder/v1/files_pb";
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

/** Downloads and decrypts a file. `onProgress` receives 0 to 100. */
export async function fetchFile(
    file: DecryptedFileView,
    folder: FolderId,
    key: CryptoKey,
    onProgress: (percent: number) => void,
    signal: AbortSignal
): Promise<Uint8Array<ArrayBuffer>> {
    const totalSize = Number(file.size);
    const encrypted = new Uint8Array(totalSize);
    let vault: EncryptedVault | undefined;
    let received = 0;

    for await (const chunk of fileClient.download(
        create(DownloadRequestSchema, { file: file.id, folder }),
        { signal }
    )) {
        vault ??= chunk.vault;

        const part = chunk.blob?.part;
        if (part) {
            encrypted.set(part, received);
            received += part.length;
            onProgress(Math.floor((received / totalSize) * 100));
        }
    }

    if (received !== totalSize) {
        throw new Error(`Received ${received} of ${totalSize} bytes`);
    }

    return new Uint8Array(
        await decryptBlob(
            key,
            create(EncryptedBlobsSchema, { meta: vault, data: encrypted })
        )
    );
}

export function saveFile(name: string, data: Uint8Array<ArrayBuffer>) {
    const url = URL.createObjectURL(new Blob([data]));

    const a = document.createElement("a");
    a.href = url;
    a.download = name || "downloaded_file";
    document.body.appendChild(a);
    a.click();
    a.remove();

    // Some mobile browsers read the blob only after the click has returned.
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
