/** A file to upload and the path to show it under. */
export interface UploadSource {
    file: File;
    /** Includes the directories if the file was picked as part of one. */
    path: string;
}

export function toSource(file: File): UploadSource {
    return { file, path: file.webkitRelativePath || file.name };
}

/**
 * Dropped or pasted entries, or null if there is no directory among them.
 * Must be called inside the event handler: later the items are gone.
 */
export function directoryEntries(
    items: DataTransferItemList
): FileSystemEntry[] | null {
    const entries = Array.from(items)
        .filter((item) => item.kind === "file")
        .map((item) => item.webkitGetAsEntry?.() ?? null)
        .filter((entry) => entry !== null);

    return entries.some((entry) => entry.isDirectory) ? entries : null;
}

/** Collects the files of the entries and of all nested directories. */
export async function readEntries(
    entries: FileSystemEntry[]
): Promise<UploadSource[]> {
    const sources: UploadSource[] = [];
    const queue = [...entries];

    for (let entry = queue.pop(); entry; entry = queue.pop()) {
        if (entry.isDirectory) {
            queue.push(...(await listDirectory(entry)));
        } else {
            const fileEntry = entry as FileSystemFileEntry;
            const file = await new Promise<File>((resolve, reject) =>
                fileEntry.file(resolve, reject)
            );
            sources.push({ file, path: entry.fullPath.replace(/^\//, "") });
        }
    }

    return sources;
}

async function listDirectory(
    directory: FileSystemEntry
): Promise<FileSystemEntry[]> {
    const reader = (directory as FileSystemDirectoryEntry).createReader();
    const entries: FileSystemEntry[] = [];

    // Browsers return the entries in batches. An empty batch is the end.
    while (true) {
        const batch = await new Promise<FileSystemEntry[]>((resolve, reject) =>
            reader.readEntries(resolve, reject)
        );
        if (batch.length === 0) return entries;
        for (const entry of batch) entries.push(entry);
    }
}
