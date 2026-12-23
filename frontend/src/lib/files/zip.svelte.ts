import {
    type DecryptedFileView,
    fetchFile,
    saveFile,
} from "$lib/files/download";
import { splitPath } from "$lib/files/tree";
import type { FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
import * as m from "$lib/paraglide/messages";
import { downloadZip } from "client-zip";

const MAX_PARALLEL_DOWNLOADS = 4;

/**
 * Names of the files inside the archive, without the first `skipped` segments
 * of their paths. Equal names get a number, or unpacking would lose files.
 */
export function zipNames(paths: string[], skipped: number): string[] {
    const used = new Set<string>();

    return paths.map((path) => {
        const segments = splitPath(path)
            .slice(skipped)
            // Windows treats a backslash as a separator when unpacking.
            .map((segment) => segment.replaceAll("\\", "_"));
        const fileName = segments.pop() || "file";
        const prefix = segments.map((segment) => `${segment}/`).join("");

        const dot = fileName.lastIndexOf(".");
        const stem = dot > 0 ? fileName.slice(0, dot) : fileName;
        const extension = dot > 0 ? fileName.slice(dot) : "";

        let name = prefix + fileName;
        // Windows and macOS do not tell upper and lower case apart.
        for (let i = 1; used.has(name.toLowerCase()); i++) {
            name = `${prefix}${stem} (${i})${extension}`;
        }

        used.add(name.toLowerCase());
        return name;
    });
}

/** Downloads files, decrypts them and saves them as one ZIP archive. */
export class ZipDownload {
    percent = $state(0);
    error = $state<string | null>(null);

    #controller = $state.raw<AbortController | null>(null);

    get isActive(): boolean {
        return this.#controller !== null;
    }

    /** `directory` is the path of the directory to pack, empty for the root. */
    async start(
        name: string,
        directory: string,
        files: DecryptedFileView[],
        folder: FolderId,
        key: CryptoKey
    ) {
        if (this.#controller) return;

        const controller = new AbortController();
        const { signal } = controller;
        this.#controller = controller;
        this.percent = 0;
        this.error = null;

        try {
            const blobs = await this.#fetchAll(files, folder, key, signal);

            // The directory itself stays in the archive, its parents do not.
            const parents = Math.max(0, splitPath(directory).length - 1);
            const names = zipNames(
                files.map((file) => file.metadata.path),
                parents
            );
            const lastModified = new Date();
            const archive = await downloadZip(
                blobs.map((input, i) => ({
                    input,
                    name: names[i],
                    lastModified,
                }))
            ).blob();

            if (!signal.aborted) saveFile(`${name}.zip`, archive);
        } catch (e) {
            if (!signal.aborted) {
                this.error = m["files.download-error"]({
                    error: e instanceof Error ? e.message : String(e),
                });
            }
        } finally {
            // Stops the other downloads after one of them has failed.
            controller.abort();
            this.#controller = null;
        }
    }

    cancel() {
        this.#controller?.abort();
    }

    async #fetchAll(
        files: DecryptedFileView[],
        folder: FolderId,
        key: CryptoKey,
        signal: AbortSignal
    ): Promise<Blob[]> {
        const total = files.reduce((sum, file) => sum + Number(file.size), 0);
        const received = files.map(() => 0);
        const blobs: Blob[] = [];
        let next = 0;

        const worker = async () => {
            while (next < files.length) {
                signal.throwIfAborted();

                const index = next++;
                const file = files[index];
                const size = Number(file.size);

                blobs[index] = await fetchFile(
                    file,
                    folder,
                    key,
                    (percent) => {
                        received[index] = (size * percent) / 100;
                        const sum = received.reduce((a, b) => a + b, 0);
                        this.percent = Math.min(
                            99,
                            Math.floor((sum / total) * 100)
                        );
                    },
                    signal
                );
            }
        };

        await Promise.all(
            Array.from({ length: MAX_PARALLEL_DOWNLOADS }, worker)
        );
        return blobs;
    }
}
