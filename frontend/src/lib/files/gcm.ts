import { bufferToBase64 } from "$lib/crypt";
import {
    AlgorithmSchema,
    type EncryptedVault,
    EncryptedVaultSchema,
    VersionSchema,
} from "$lib/grpc/gen/folder/v1/encryption_pb";
import { create } from "@bufbuild/protobuf";

const BLOCK_SIZE = 16;

/** The number 1 in GHASH, where the first bit is the lowest power. */
const GHASH_ONE = 1n << 127n;
const GHASH_POLYNOMIAL = 0xe1n << 120n;

function multiply(a: bigint, b: bigint): bigint {
    let product = 0n;
    for (let bit = 127n; bit >= 0n; bit--) {
        if ((a >> bit) & 1n) product ^= b;
        b = b & 1n ? (b >> 1n) ^ GHASH_POLYNOMIAL : b >> 1n;
    }
    return product;
}

function power(base: bigint, exponent: number): bigint {
    let result = GHASH_ONE;
    for (; exponent > 0; exponent = Math.floor(exponent / 2)) {
        if (exponent % 2 === 1) result = multiply(result, base);
        base = multiply(base, base);
    }
    return result;
}

function toBlock(bytes: Uint8Array): bigint {
    const view = new DataView(bytes.buffer, bytes.byteOffset, BLOCK_SIZE);
    return (view.getBigUint64(0) << 64n) | view.getBigUint64(8);
}

function fromBlock(block: bigint): Uint8Array {
    const view = new DataView(new ArrayBuffer(BLOCK_SIZE));
    view.setBigUint64(0, block >> 64n);
    view.setBigUint64(8, BigInt.asUintN(64, block));
    return new Uint8Array(view.buffer);
}

interface GcmKeys {
    ctr: CryptoKey;
    gcm: CryptoKey;
    /** The GHASH key, called H in the specification. */
    hash: bigint;
    /** What GCM adds to every hash made by `#hash`. */
    hashMask: bigint;
}

/**
 * AES-256-GCM over a stream. WebCrypto can only process a whole file at once,
 * so GCM is assembled here from its CTR and GHASH.
 *
 * GHASH in JavaScript is dozens of times slower than AES. So the browser
 * hashes every chunk itself, as the additional data of an empty message, and
 * only the hashes of the chunks are joined here.
 */
class GcmStream {
    readonly #keys: Promise<GcmKeys>;
    readonly #iv: Uint8Array;
    #nextBlock = 2;
    #cryptedBytes = 0;

    /** GHASH of all chunks so far, already multiplied by H. */
    #hashed = 0n;
    /** H to the power of the number of blocks in a chunk. */
    #shift = { blocks: 0, factor: GHASH_ONE };

    constructor(key: Uint8Array<ArrayBuffer>, iv: Uint8Array) {
        this.#keys = this.#importKeys(key);
        this.#iv = iv;
    }

    async #importKeys(key: Uint8Array<ArrayBuffer>): Promise<GcmKeys> {
        const [ctr, gcm] = await Promise.all(
            ["AES-CTR", "AES-GCM"].map((name) =>
                crypto.subtle.importKey("raw", key, name, false, ["encrypt"])
            )
        );
        const [hash, hashMask] = await Promise.all([
            this.#encryptBlock(ctr, new Uint8Array(BLOCK_SIZE)),
            this.#nativeTag(gcm, new Uint8Array(0)),
        ]);
        return { ctr, gcm, hash, hashMask };
    }

    async #encryptBlock(
        key: CryptoKey,
        block: Uint8Array<ArrayBuffer>
    ): Promise<bigint> {
        const encrypted = await crypto.subtle.encrypt(
            { name: "AES-CTR", counter: block, length: 32 },
            key,
            new Uint8Array(BLOCK_SIZE)
        );
        return toBlock(new Uint8Array(encrypted));
    }

    /**
     * The tag of an empty message with this additional data. The IV repeats,
     * which is safe only because these tags never leave this class.
     */
    async #nativeTag(
        key: CryptoKey,
        additionalData: Uint8Array<ArrayBuffer>
    ): Promise<bigint> {
        const tag = await crypto.subtle.encrypt(
            { name: "AES-GCM", iv: new Uint8Array(12), additionalData },
            key,
            new Uint8Array(0)
        );
        return toBlock(new Uint8Array(tag));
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
        this.#cryptedBytes += data.length;

        const { ctr } = await this.#keys;
        return new Uint8Array(
            await crypto.subtle.encrypt(
                { name: "AES-CTR", counter, length: 32 },
                ctr,
                data
            )
        );
    }

    /** Calls must not overlap: every chunk continues the previous hash. */
    async authenticate(ciphertext: Uint8Array<ArrayBuffer>) {
        const { gcm, hash, hashMask } = await this.#keys;
        const tag = await this.#nativeTag(gcm, ciphertext);

        // The browser also hashed the length of the chunk as one more block.
        const lengthBlock = BigInt(ciphertext.length * 8) << 64n;
        const chunkHash = tag ^ hashMask ^ multiply(lengthBlock, hash);

        const blocks = Math.ceil(ciphertext.length / BLOCK_SIZE);
        if (this.#shift.blocks !== blocks) {
            this.#shift = { blocks, factor: power(hash, blocks) };
        }
        this.#hashed = multiply(this.#hashed, this.#shift.factor) ^ chunkHash;
    }

    async tag(): Promise<Uint8Array> {
        const { ctr, hash } = await this.#keys;
        const lengthBlock = BigInt(this.#cryptedBytes) * 8n;
        const mask = await this.#encryptBlock(ctr, this.#counter(1));

        return fromBlock(this.#hashed ^ multiply(lengthBlock, hash) ^ mask);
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
        await this.#gcm.authenticate(ciphertext);
        return ciphertext;
    }

    async finish(): Promise<EncryptedVault> {
        return create(EncryptedVaultSchema, {
            iv: bufferToBase64(this.#iv),
            tag: bufferToBase64(await this.#gcm.tag()),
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
        await this.#gcm.authenticate(chunk);
        return await this.#gcm.crypt(chunk);
    }

    /** Throws if the file was damaged or altered. */
    async finish() {
        if (bufferToBase64(await this.#gcm.tag()) !== this.#tag) {
            throw new Error("The authentication tag does not match");
        }
    }
}
