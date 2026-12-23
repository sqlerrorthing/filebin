export interface TreeDirectory<T> {
    name: string;
    /** Path from the root without slashes at the ends. Empty for the root. */
    path: string;
    directories: TreeDirectory<T>[];
    /** Files that lie directly in this directory. */
    files: T[];
    /** Files at any depth. */
    allFiles: T[];
}

/**
 * Splits a path into names. Paths come from the uploader, so empty and
 * relative segments are dropped.
 */
export function splitPath(path: string): string[] {
    return path
        .split("/")
        .filter((name) => name !== "" && name !== "." && name !== "..");
}

/** The last segment of a path. */
export function baseName(path: string): string {
    return splitPath(path).at(-1) ?? path;
}

/**
 * Groups files into directories by their paths. Files of the root keep their
 * order, everything else is sorted by name.
 */
export function buildTree<T>(
    files: Iterable<T>,
    getPath: (file: T) => string
): TreeDirectory<T> {
    const createDirectory = (name: string, path: string): TreeDirectory<T> => ({
        name,
        path,
        directories: [],
        files: [],
        allFiles: [],
    });

    const root = createDirectory("", "");
    const byPath = new Map([["", root]]);

    for (const file of files) {
        let directory = root;
        directory.allFiles.push(file);

        for (const name of splitPath(getPath(file)).slice(0, -1)) {
            const path = directory.path ? `${directory.path}/${name}` : name;
            let child = byPath.get(path);

            if (!child) {
                child = createDirectory(name, path);
                byPath.set(path, child);
                directory.directories.push(child);
            }

            directory = child;
            directory.allFiles.push(file);
        }

        directory.files.push(file);
    }

    const { compare } = new Intl.Collator(undefined, { numeric: true });
    for (const directory of byPath.values()) {
        directory.directories.sort((a, b) => compare(a.name, b.name));

        if (directory !== root) {
            directory.files.sort((a, b) =>
                compare(baseName(getPath(a)), baseName(getPath(b)))
            );
        }
    }

    return root;
}
