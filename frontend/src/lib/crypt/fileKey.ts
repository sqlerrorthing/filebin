import {
    type EncryptedBlobs,
    type EncryptedVault,
} from "$lib/grpc/gen/folder/v1/encryption_pb";
import { bufferToBase64, encryptBlob, exportKeyToArray } from "./index";

/** Version 1 files are encrypted with the key of the folder itself. */
const OWN_KEY_VERSION = 2;

/**
 * Derives the key of one file. It opens only that file, because neither the
 * key of the folder nor the keys of other files can be calculated from it.
 */
async function deriveFileKey(
    folderKey: CryptoKey,
    metadataIv: string
): Promise<CryptoKey> {
    const encoder = new TextEncoder();
    const secret = await window.crypto.subtle.importKey(
        "raw",
        await exportKeyToArray(folderKey),
        "HKDF",
        false,
        ["deriveKey"]
    );

    return await window.crypto.subtle.deriveKey(
        {
            name: "HKDF",
            hash: "SHA-256",
            salt: encoder.encode(metadataIv),
            info: encoder.encode("filebin file key"),
        },
        secret,
        { name: "AES-GCM", length: 256 },
        true,
        ["encrypt", "decrypt"]
    );
}

/**
 * Encrypts the metadata of a new file with a new key. The content must be
 * encrypted with the same key. The random IV of the metadata, which is stored
 * next to it, makes the key unique.
 */
export async function encryptFileMetadata(
    folderKey: CryptoKey,
    metadata: Uint8Array<ArrayBuffer>
): Promise<{ key: CryptoKey; metadata: EncryptedBlobs }> {
    const iv = window.crypto.getRandomValues(new Uint8Array(12));
    const key = await deriveFileKey(folderKey, bufferToBase64(iv));

    return {
        key,
        metadata: await encryptBlob(key, metadata, iv, OWN_KEY_VERSION),
    };
}

/** The key that a file and its metadata are encrypted with. */
export async function getFileKey(
    folderKey: CryptoKey,
    metadataVault: EncryptedVault | undefined
): Promise<CryptoKey> {
    return metadataVault?.version?.value === OWN_KEY_VERSION
        ? await deriveFileKey(folderKey, metadataVault.iv)
        : folderKey;
}
