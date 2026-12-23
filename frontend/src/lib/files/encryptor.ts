import { bufferToBase64 } from "$lib/crypt";
import {
    AlgorithmSchema,
    type EncryptedVault,
    EncryptedVaultSchema,
    VersionSchema,
} from "$lib/grpc/gen/folder/v1/encryption_pb";
import { create } from "@bufbuild/protobuf";
import { ghash } from "@noble/ciphers/_polyval.js";
import { ctr } from "@noble/ciphers/aes.js";

const BLOCK_SIZE = 16;

/**
 * Chunked AES-256-GCM. WebCrypto can only encrypt a whole file at once, so GCM
 * is assembled here from CTR and GHASH.
 *
 * Every chunk except the last must be a multiple of 16 bytes.
 */
export class ChunkEncryptor {
    readonly #key: Uint8Array;
    readonly #iv = crypto.getRandomValues(new Uint8Array(12));
    readonly #hasher;
    #nextBlock = 2;
    #bytes = 0;

    constructor(key: Uint8Array) {
        this.#key = key;
        this.#hasher = ghash.create(
            ctr(key, new Uint8Array(BLOCK_SIZE)).encrypt(
                new Uint8Array(BLOCK_SIZE)
            )
        );
    }

    #counter(block: number): Uint8Array {
        const counter = new Uint8Array(BLOCK_SIZE);
        counter.set(this.#iv, 0);
        new DataView(counter.buffer).setUint32(12, block, false);
        return counter;
    }

    encrypt(chunk: Uint8Array): Uint8Array {
        const encrypted = ctr(
            this.#key,
            this.#counter(this.#nextBlock)
        ).encrypt(chunk);

        this.#nextBlock += Math.ceil(chunk.length / BLOCK_SIZE);
        this.#bytes += chunk.length;
        this.#hasher.update(encrypted);

        return encrypted;
    }

    finish(): EncryptedVault {
        const lengths = new Uint8Array(BLOCK_SIZE);
        new DataView(lengths.buffer).setBigUint64(
            8,
            BigInt(this.#bytes) * 8n,
            false
        );
        this.#hasher.update(lengths);

        const hash = this.#hasher.digest();
        const mask = ctr(this.#key, this.#counter(1)).encrypt(
            new Uint8Array(BLOCK_SIZE)
        );

        return create(EncryptedVaultSchema, {
            iv: bufferToBase64(this.#iv),
            tag: bufferToBase64(hash.map((byte, i) => byte ^ mask[i])),
            version: create(VersionSchema, { value: 1 }),
            algo: create(AlgorithmSchema, { value: "aes-256-gcm" }),
        });
    }
}
