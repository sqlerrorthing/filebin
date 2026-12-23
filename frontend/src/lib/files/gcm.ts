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
 * AES-256-GCM over a stream. WebCrypto can only process a whole file at once,
 * so GCM is assembled here from its CTR, which is fast, and a separate GHASH.
 */
class GcmStream {
    readonly #key: Uint8Array;
    readonly #ctrKey: Promise<CryptoKey>;
    readonly #iv: Uint8Array;
    readonly #hasher;
    #nextBlock = 2;
    #bytes = 0;

    constructor(key: Uint8Array<ArrayBuffer>, iv: Uint8Array) {
        this.#key = key;
        this.#ctrKey = crypto.subtle.importKey("raw", key, "AES-CTR", false, [
            "encrypt",
        ]);
        this.#iv = iv;
        this.#hasher = ghash.create(
            ctr(key, new Uint8Array(BLOCK_SIZE)).encrypt(
                new Uint8Array(BLOCK_SIZE)
            )
        );
    }

    #counter(block: number): Uint8Array<ArrayBuffer> {
        const counter = new Uint8Array(BLOCK_SIZE);
        counter.set(this.#iv, 0);
        new DataView(counter.buffer).setUint32(12, block, false);
        return counter;
    }

    /**
     * Encrypts or decrypts the next bytes, which is the same operation in CTR.
     * Only the last call may pass a length that is not a multiple of 16.
     */
    async crypt(
        data: Uint8Array<ArrayBuffer>
    ): Promise<Uint8Array<ArrayBuffer>> {
        const counter = this.#counter(this.#nextBlock);

        this.#nextBlock += Math.ceil(data.length / BLOCK_SIZE);
        this.#bytes += data.length;

        return new Uint8Array(
            await crypto.subtle.encrypt(
                { name: "AES-CTR", counter, length: 32 },
                await this.#ctrKey,
                data
            )
        );
    }

    authenticate(ciphertext: Uint8Array) {
        this.#hasher.update(ciphertext);
    }

    tag(): Uint8Array {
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
        return hash.map((byte, i) => byte ^ mask[i]);
    }
}

/** Every chunk except the last must be a multiple of 16 bytes. */
export class ChunkEncryptor {
    readonly #iv = crypto.getRandomValues(new Uint8Array(12));
    readonly #gcm: GcmStream;

    constructor(key: Uint8Array<ArrayBuffer>) {
        this.#gcm = new GcmStream(key, this.#iv);
    }

    async encrypt(chunk: Uint8Array<ArrayBuffer>): Promise<Uint8Array> {
        const ciphertext = await this.#gcm.crypt(chunk);
        this.#gcm.authenticate(ciphertext);
        return ciphertext;
    }

    finish(): EncryptedVault {
        return create(EncryptedVaultSchema, {
            iv: bufferToBase64(this.#iv),
            tag: bufferToBase64(this.#gcm.tag()),
            version: create(VersionSchema, { value: 1 }),
            algo: create(AlgorithmSchema, { value: "aes-256-gcm" }),
        });
    }
}

/**
 * Every chunk except the last must be a multiple of 16 bytes. The decrypted bytes are not authenticated until
 * `finish` returns, so nothing may use them before that.
 */
export class ChunkDecryptor {
    readonly #gcm: GcmStream;
    readonly #tag: string;

    constructor(key: Uint8Array<ArrayBuffer>, vault: EncryptedVault) {
        this.#gcm = new GcmStream(key, Uint8Array.fromBase64(vault.iv));
        this.#tag = vault.tag;
    }

    async decrypt(
        chunk: Uint8Array<ArrayBuffer>
    ): Promise<Uint8Array<ArrayBuffer>> {
        this.#gcm.authenticate(chunk);
        return await this.#gcm.crypt(chunk);
    }

    /** Throws if the file was damaged or altered. */
    finish() {
        if (bufferToBase64(this.#gcm.tag()) !== this.#tag) {
            throw new Error("The authentication tag does not match");
        }
    }
}
