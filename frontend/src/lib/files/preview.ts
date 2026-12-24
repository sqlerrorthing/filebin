import type { DecryptedFileView } from "$lib/files/download";
import { baseName } from "$lib/files/tree";

export type PreviewKind = "image" | "svg" | "video" | "audio" | "pdf" | "text";

export interface PreviewFormat {
    kind: PreviewKind;
    /** The MIME type the browser should treat the content as. */
    type: string;
}

const MAX_TEXT_PREVIEW_BYTES = 1024 * 1024;

/** Used when the uploader's system did not know the type of the file. */
const TYPES_BY_EXTENSION: Record<string, string> = {
    png: "image/png",
    apng: "image/apng",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    jfif: "image/jpeg",
    gif: "image/gif",
    webp: "image/webp",
    avif: "image/avif",
    bmp: "image/bmp",
    ico: "image/x-icon",
    heic: "image/heic",
    heif: "image/heif",
    svg: "image/svg+xml",
    mp4: "video/mp4",
    m4v: "video/mp4",
    webm: "video/webm",
    ogv: "video/ogg",
    mov: "video/quicktime",
    mkv: "video/x-matroska",
    mp3: "audio/mpeg",
    m4a: "audio/mp4",
    aac: "audio/aac",
    wav: "audio/wav",
    ogg: "audio/ogg",
    oga: "audio/ogg",
    opus: "audio/ogg",
    flac: "audio/flac",
    weba: "audio/webm",
    pdf: "application/pdf",
};

/** Files that are certainly not text, so they are not worth downloading. */
const BINARY_EXTENSIONS = new Set(
    (
        "zip rar 7z tar gz tgz bz2 xz zst jar apk aab ipa iso dmg img " +
        "exe msi dll so dylib bin class wasm deb rpm " +
        "doc docx xls xlsx ppt pptx odt ods odp epub " +
        "ttf otf woff woff2 psd db sqlite"
    ).split(" ")
);

/**
 * How to try to preview a file, or null if it cannot be previewed.
 *
 * The type comes from the uploader, so markup such as HTML must never get
 * into a blob URL with its own type: it could run scripts on our origin.
 */
export function previewFormat(file: DecryptedFileView): PreviewFormat | null {
    const name = baseName(file.metadata.path).toLowerCase();
    const extension = name.includes(".") ? name.split(".").pop()! : "";
    const type = file.metadata.type || TYPES_BY_EXTENSION[extension] || "";

    if (type === "image/svg+xml") return { kind: "svg", type };
    if (/^image\/[\w.-]+$/.test(type)) return { kind: "image", type };
    // Systems take TypeScript files for MPEG-TS, which browsers do not play.
    if (/^video\/[\w.-]+$/.test(type) && !/\.[cm]?tsx?$/.test(name)) {
        return { kind: "video", type };
    }
    if (/^audio\/[\w.-]+$/.test(type)) return { kind: "audio", type };
    if (type === "application/pdf") {
        // Without a built-in viewer the browser would show an empty frame.
        return navigator.pdfViewerEnabled ? { kind: "pdf", type } : null;
    }
    // Many text files, such as .md or .yaml, have no known type, so the final
    // decision is made by `decodeText` from the content.
    if (
        file.size <= MAX_TEXT_PREVIEW_BYTES &&
        !BINARY_EXTENSIONS.has(extension)
    ) {
        return { kind: "text", type: "text/plain" };
    }

    return null;
}

/** Decodes a file as text, or returns null if it is binary. */
export async function decodeText(data: Blob): Promise<string | null> {
    const bytes = new Uint8Array(await data.arrayBuffer());

    // Windows programs often save text as UTF-16 with a byte order mark.
    const encoding =
        bytes[0] === 0xff && bytes[1] === 0xfe
            ? "utf-16le"
            : bytes[0] === 0xfe && bytes[1] === 0xff
              ? "utf-16be"
              : "utf-8";

    // Text in an old one-byte encoding stays readable apart from its
    // non-Latin letters, so only a zero character means a binary file.
    const text = new TextDecoder(encoding).decode(bytes);
    return text.includes("\0") ? null : text;
}

/** A data URL has no access to our origin, even if opened in a new tab. */
export function toDataUrl(data: Blob, type: string): Promise<string> {
    return new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result as string);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(data.slice(0, data.size, type));
    });
}
