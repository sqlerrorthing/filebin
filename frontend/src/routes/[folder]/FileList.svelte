<script lang="ts">
    import type {
        FileId,
        FolderId,
        OwnedFolderRef,
    } from "$lib/grpc/gen/folder/v1/common_pb";
    import { fileClient } from "$lib/grpc";
    import { LoaderCircle } from "@lucide/svelte";
    import { create } from "@bufbuild/protobuf";
    import {
        DeleteRequestSchema,
        type FileView,
        ListFilesRequestSchema,
    } from "$lib/grpc/gen/folder/v1/files_pb";
    import { type UploadItem, uploadStore } from "$lib/stores/upload.svelte";
    import ErrorBanner from "$lib/components/error/ErrorBanner.svelte";
    import UploadSummary from "$lib/components/upload/UploadSummary.svelte";
    import DirectoryActions from "./DirectoryActions.svelte";
    import DirectoryUpload from "./DirectoryUpload.svelte";
    import DownloadAll from "./DownloadAll.svelte";
    import FileTree from "./FileTree.svelte";
    import FileEntry from "./FileEntry.svelte";
    import { decryptBlobAsString } from "$lib/crypt";
    import { getFileKey } from "$lib/crypt/fileKey";
    import { type DecryptedFileView, fetchFile } from "$lib/files/download";
    import { rawFileUrl } from "$lib/files/raw";
    import { buildTree } from "$lib/files/tree";
    import * as m from "$lib/paraglide/messages";
    import UploadEntry from "./UploadEntry.svelte";
    import { activeFolder } from "$lib/stores/folder.svelte";
    import { limitsStore } from "$lib/stores/limits.svelte";
    import { formatBytes } from "$lib/utils";
    import { onMount } from "svelte";
    import { SvelteMap } from "svelte/reactivity";

    let {
        id,
        uploads,
        key,
        ownedRef,
    }: {
        id: FolderId;
        uploads: UploadItem[];
        key: CryptoKey;
        ownedRef: OwnedFolderRef | null;
    } = $props();

    let isLoading = $state(true);
    let error = $state<string | null>(null);
    let isShiftHeld = $state(false);

    const files = new SvelteMap<string, DecryptedFileView>();
    /** Files deleted while a list request was running must not come back. */
    const deletedIds = new Set<string>();

    const usedBytes = $derived(
        [...files.values()].reduce((sum, file) => sum + Number(file.size), 0)
    );
    const visibleUploads = $derived(
        uploads.filter((u) => u.status.case !== "completed")
    );

    const fileTree = $derived(
        buildTree(files.values(), (file) => file.metadata.path)
    );
    const uploadTree = $derived(
        buildTree(visibleUploads, (upload) => upload.path)
    );

    $effect(() => {
        if (!isLoading && !error) {
            activeFolder.usage = { files: files.size, bytes: usedBytes };
        }
    });

    onMount(() => {
        refresh();
        return uploadStore.onUploaded((folderId, file) => {
            if (folderId === id.value) addFile(file);
        });
    });

    /** Loads the list again, to catch up after a lost connection. */
    export async function refresh() {
        const shownIds = [...files.keys()];

        try {
            const response = await fileClient.listFiles(
                create(ListFilesRequestSchema, { folder: id })
            );
            const listed = new Set(response.files.map((f) => f.id?.value));

            await Promise.all(response.files.map(addFile));
            for (const fileId of shownIds) {
                if (!listed.has(fileId)) files.delete(fileId);
            }
            error = null;
        } catch (e) {
            // A failed refresh keeps the list that is already on the screen.
            if (isLoading) error = e instanceof Error ? e.message : String(e);
        } finally {
            isLoading = false;
        }
    }

    export async function addFile(file: FileView) {
        if (!file.id || !file.metadata?.value || files.has(file.id.value)) {
            return;
        }

        const fileId = file.id;
        const fileKey = await getFileKey(key, file.metadata.value.meta);
        let metadata;
        try {
            metadata = JSON.parse(
                await decryptBlobAsString(fileKey, file.metadata.value)
            );
        } catch (e) {
            console.error("Failed to decrypt file metadata:", e);
            metadata = { path: m["crypto.errors.decrypt"](), type: "" };
        }

        if (!deletedIds.has(fileId.value)) {
            files.set(fileId.value, {
                id: fileId,
                metadata,
                size: file.size,
                key: fileKey,
            });
        }
    }

    export function removeFile(fileId: string) {
        deletedIds.add(fileId);
        files.delete(fileId);
    }

    async function deleteFile(folder: OwnedFolderRef, fileId: FileId) {
        await fileClient.delete(
            create(DeleteRequestSchema, { folder, fileId })
        );
        removeFile(fileId.value);
    }
</script>

<svelte:window
    onkeydown={(event) => (isShiftHeld = event.shiftKey)}
    onkeyup={(event) => (isShiftHeld = event.shiftKey)}
    onblur={() => (isShiftHeld = false)}
/>

{#if isLoading}
    <div class="flex items-center justify-center">
        <LoaderCircle class="h-auto w-8 animate-spin" />
    </div>
{:else if error}
    <ErrorBanner {error} />
{:else}
    <div class="flex flex-col gap-4">
        <div
            class="text-muted-foreground flex flex-wrap justify-between gap-x-3
                text-sm"
        >
            <span>
                {m["files.counter"]({
                    count: files.size,
                    max: limitsStore.data?.maxFilesPerFolder ?? "...",
                })}
            </span>
            <span>
                {m["files.size-counter"]({
                    used: formatBytes(usedBytes, 1),
                    max: limitsStore.data
                        ? formatBytes(limitsStore.data.maxFolderSize, 1)
                        : "...",
                })}
            </span>
        </div>

        <UploadSummary {uploads} />

        {#if visibleUploads.length > 0}
            <FileTree directory={uploadTree} getKey={(upload) => upload.id}>
                {#snippet entry(upload)}
                    <UploadEntry {upload} />
                {/snippet}
                {#snippet details(directory)}
                    <DirectoryUpload
                        path={directory.path}
                        uploads={uploads.filter((u) =>
                            u.path.startsWith(`${directory.path}/`)
                        )}
                    />
                {/snippet}
            </FileTree>
        {/if}

        {#if files.size > 0}
            <FileTree directory={fileTree} getKey={(file) => file.id.value}>
                {#snippet entry(file)}
                    <FileEntry
                        {file}
                        {isShiftHeld}
                        onFetch={(onProgress, signal) =>
                            fetchFile(file, id, onProgress, signal)}
                        getRawUrl={() => rawFileUrl(file, id)}
                        hasOwnKey={file.key !== key}
                        onDelete={ownedRef
                            ? () => deleteFile(ownedRef, file.id)
                            : undefined}
                    />
                {/snippet}
                {#snippet details(directory)}
                    <DirectoryActions
                        {directory}
                        folderId={id}
                        onDelete={ownedRef
                            ? (file) => deleteFile(ownedRef, file.id)
                            : undefined}
                    />
                {/snippet}
            </FileTree>
        {:else if visibleUploads.length === 0}
            <p class="text-muted-foreground py-4 text-center">
                {m["files.empty"]()}
            </p>
        {/if}

        {#if files.size > 0}
            <DownloadAll
                name={activeFolder.decrypted?.name ||
                    m["folders.default-name"]()}
                files={fileTree.allFiles}
                bytes={usedBytes}
                folderId={id}
            />
        {/if}
    </div>
{/if}
