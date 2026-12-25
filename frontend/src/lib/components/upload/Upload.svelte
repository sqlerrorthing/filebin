<script lang="ts">
    import ExpirationPicker from "./ExpirationPicker.svelte";
    import { LoaderCircle } from "@lucide/svelte";
    import * as m from "$lib/paraglide/messages";
    import { exportKey, generateCryptoKey } from "$lib/crypt";
    import { createFolder } from "$lib/folders/create";
    import { goto } from "$app/navigation";
    import { onMount } from "svelte";
    import { activeFolder } from "$lib/stores/folder.svelte.js";
    import { localizeHref } from "$lib/paraglide/runtime";
    import {
        directoryProblem,
        fileProblem,
        uploadStore,
    } from "$lib/stores/upload.svelte.js";
    import {
        directoryEntries,
        readEntries,
        toSource,
        type UploadSource,
    } from "$lib/files/sources";
    import { expirationStore } from "$lib/stores/expiration.svelte";
    import { portal } from "$lib/actions/portal";

    let {
        newFolder = false,
    }: {
        /** Always upload into a new folder, even if one is open already. */
        newFolder?: boolean;
    } = $props();

    let loading = $state(false);
    let error = $state<string | null>(null);
    let fileInput = $state<HTMLInputElement | null>(null);
    let directoryInput = $state<HTMLInputElement | null>(null);
    let isDragging = $state(false);

    /** What the open folder holds and is about to receive. */
    function usedSpace() {
        const pending = uploadStore.pending(activeFolder.id?.value ?? "");
        return {
            files: (activeFolder.usage?.files ?? 0) + pending.files,
            bytes: (activeFolder.usage?.bytes ?? 0) + pending.bytes,
        };
    }

    async function handleFiles(files: Iterable<File>) {
        const sources = Array.from(files, toSource);
        await handleUpload(async () => sources);
    }

    async function handleUpload(
        getSources: () => Promise<UploadSource[]>,
        isDirectory = false
    ) {
        if (loading) return;

        loading = true;
        error = null;

        try {
            const sources = await getSources();
            if (sources.length === 0) {
                if (isDirectory) error = m["upload.errors.directory-empty"]();
                return;
            }

            if (isDirectory) {
                error = directoryProblem(
                    sources,
                    newFolder ? { files: 0, bytes: 0 } : usedSpace()
                );
                if (error) return;
            }

            if (!newFolder && activeFolder.ownedRef && activeFolder.key) {
                uploadStore.addFiles(
                    sources,
                    activeFolder.key,
                    activeFolder.ownedRef
                );
            } else {
                const problems = sources.map(({ file }) => fileProblem(file));
                if (problems.every((problem) => problem !== null)) {
                    error = problems[0];
                    return;
                }

                const lifetime = expirationStore.seconds;
                if (lifetime === null) {
                    error = m["expiration.invalid"]();
                    return;
                }

                const key = await generateCryptoKey();
                const folder = await createFolder(
                    key,
                    m["folders.default-name"](),
                    lifetime
                );

                await activeFolder.set(folder.folder!!, key, folder.token!!);

                uploadStore.addFiles(sources, key, activeFolder.ownedRef!!);

                const exportedKey = await exportKey(key);
                await goto(
                    `${localizeHref(`/${folder.folder!!.id!!.value}`)}#${exportedKey}`
                );
            }
        } catch (e: any) {
            error = e.toString();
        } finally {
            loading = false;
        }
    }

    function getExtensionFromMime(mime: string): string {
        switch (mime) {
            case "image/png":
                return "png";
            case "image/jpeg":
                return "jpg";
            case "image/gif":
                return "gif";
            case "image/webp":
                return "webp";
            case "image/svg+xml":
                return "svg";
            case "video/mp4":
                return "mp4";
            case "video/webm":
                return "webm";
            case "video/ogg":
                return "ogv";
            case "text/plain":
                return "txt";
            default:
                return "bin";
        }
    }

    function isInput(target: HTMLElement): boolean {
        const isInput =
            target.tagName === "INPUT" || target.tagName === "TEXTAREA";
        const isEditable =
            target.hasAttribute("contenteditable") || target.isContentEditable;

        return isInput || isEditable;
    }

    function handlePaste(event: ClipboardEvent) {
        const target = event.target as HTMLElement | null;

        if (target && isInput(target)) {
            return;
        }

        const activeEl = document.activeElement as HTMLElement | null;
        if (activeEl && activeEl !== document.body && isInput(activeEl)) {
            return;
        }

        const items = event.clipboardData?.items;
        if (!items) return;

        const entries = directoryEntries(items);
        if (entries) {
            handleUpload(() => readEntries(entries), true);
            return;
        }

        const files: File[] = [];

        for (const item of items) {
            if (item.kind === "file") {
                const file = item.getAsFile();
                if (!file) continue;

                if (
                    file.type.startsWith("video/") ||
                    file.type.startsWith("image/")
                ) {
                    let fileName = file.name;
                    if (
                        !fileName ||
                        fileName === "image.png" ||
                        fileName === "blob"
                    ) {
                        const ext = getExtensionFromMime(file.type);
                        fileName = `clipboard.${ext}`;
                    }

                    const validFile =
                        fileName !== file.name
                            ? new File([file], fileName, { type: file.type })
                            : file;

                    files.push(validFile);
                } else {
                    const ext = getExtensionFromMime(file.type);
                    const fileName =
                        file.name && file.name !== "blob"
                            ? file.name
                            : `clipboard.${ext}`;
                    const binFile = new File([file], fileName, {
                        type: file.type || "application/octet-stream",
                    });
                    files.push(binFile);
                }
            } else if (item.kind === "string" && item.type === "text/plain") {
                item.getAsString((text) => {
                    if (!text) return;
                    const textFile = new File([text], `clipboard.txt`, {
                        type: "text/plain",
                    });
                    handleFiles([textFile]);
                });
            }
        }

        if (files.length > 0) {
            handleFiles(files);
        }
    }

    function onFileSelect(event: Event) {
        const input = event.target as HTMLInputElement;
        if (input.files) {
            // Resetting the input empties its live list, so copy it first.
            const sources = Array.from(input.files, toSource);
            handleUpload(async () => sources, input === directoryInput);
            input.value = "";
        }
    }

    function handleDrop(event: DragEvent) {
        isDragging = false;
        if (event.dataTransfer?.types.includes("Files")) {
            event.preventDefault();

            const entries = directoryEntries(event.dataTransfer.items);
            if (entries) {
                handleUpload(() => readEntries(entries), true);
            } else {
                handleFiles(event.dataTransfer.files);
            }
        }
    }

    function handleDragOver(event: DragEvent) {
        if (!event.dataTransfer?.types.includes("Files")) return;

        event.preventDefault();
        isDragging = true;
    }

    function handleDragLeave(event: DragEvent) {
        // Without a related target the pointer has left the window.
        if (event.relatedTarget === null) isDragging = false;
    }

    onMount(() => {
        loading = false;
        error = null;

        document.addEventListener("paste", handlePaste);
        return () => {
            document.removeEventListener("paste", handlePaste);
        };
    });
</script>

<svelte:window
    ondragover={handleDragOver}
    ondragleave={handleDragLeave}
    ondrop={handleDrop}
/>

<input
    type="file"
    multiple
    bind:this={fileInput}
    onchange={onFileSelect}
    class="hidden"
/>
<input
    type="file"
    webkitdirectory
    bind:this={directoryInput}
    onchange={onFileSelect}
    class="hidden"
/>

{#if error}
    <p class="text-destructive text-center">{error}</p>
{/if}

{#if isDragging}
    <div
        use:portal
        class="bg-primary/10 border-primary pointer-events-none fixed inset-0
            z-50 flex items-center justify-center border-2"
    >
        <p
            class="bg-background text-primary rounded px-4 py-2 font-medium
                shadow"
        >
            {m["files.drop-zone"]()}
        </p>
    </div>
{/if}

{#if newFolder}
    <div class="flex w-full max-w-md gap-2">
        <button
            class="bg-primary text-primary-foreground flex min-h-16 flex-1
                cursor-pointer items-center justify-center text-xl font-semibold
                hover:opacity-90 disabled:opacity-50"
            onclick={() => fileInput?.click()}
            disabled={loading}
            title={m["upload.pick-files"]()}
        >
            {#if loading}
                <LoaderCircle class="animate-spin" />
            {:else}
                {m["upload.files"]()}
            {/if}
        </button>
        <button
            class="hover:bg-muted flex min-h-16 flex-1 cursor-pointer
                items-center justify-center border text-xl font-semibold
                disabled:opacity-50"
            onclick={() => directoryInput?.click()}
            disabled={loading}
            title={m["upload.pick-directory"]()}
        >
            {m["upload.directory"]()}
        </button>
    </div>
    <ExpirationPicker />
{:else}
    <div class="flex flex-wrap justify-center gap-x-6">
        <button
            class="hover:text-muted-foreground min-h-11 cursor-pointer
                disabled:opacity-50"
            onclick={() => fileInput?.click()}
            disabled={loading}
        >
            {m["upload.add-files"]()}
        </button>
        <button
            class="hover:text-muted-foreground min-h-11 cursor-pointer
                disabled:opacity-50"
            onclick={() => directoryInput?.click()}
            disabled={loading}
        >
            {m["upload.add-directory"]()}
        </button>
    </div>
{/if}
