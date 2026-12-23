<script lang="ts">
    import ConfirmButton from "$lib/components/ConfirmButton.svelte";
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import type { DecryptedFileView } from "$lib/files/download";
    import type { TreeDirectory } from "$lib/files/tree";
    import { ZipDownload } from "$lib/files/zip.svelte";
    import type { FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
    import * as m from "$lib/paraglide/messages";
    import { formatBytes } from "$lib/utils";
    import { FolderDown, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";

    let {
        directory,
        folderId,
        key,
        onDelete,
    }: {
        directory: TreeDirectory<DecryptedFileView>;
        folderId: FolderId;
        key: CryptoKey;
        onDelete?: (file: DecryptedFileView) => Promise<void>;
    } = $props();

    let deleteError = $state<string | null>(null);

    const zip = new ZipDownload();
    onDestroy(() => zip.cancel());

    const files = $derived(directory.allFiles);
    const bytes = $derived(
        files.reduce((sum, file) => sum + Number(file.size), 0)
    );
    const error = $derived(deleteError ?? zip.error);

    async function deleteAll() {
        deleteError = null;
        try {
            // The list shrinks while the files are being deleted.
            for (const file of [...files]) await onDelete?.(file);
        } catch (e) {
            deleteError = m["files.delete-error"]({
                error: e instanceof Error ? e.message : String(e),
            });
        }
    }
</script>

<div class="ml-auto flex items-center">
    <span class="text-muted-foreground mr-2 text-sm whitespace-nowrap">
        {m["files.directory-info"]({
            count: files.length,
            size: formatBytes(bytes, 1),
        })}
    </span>
    {#if zip.isActive}
        <span class="text-sm tabular-nums">{zip.percent}%</span>
        <button
            class="hover:bg-muted cursor-pointer p-2"
            onclick={() => zip.cancel()}
            title={m["common.actions.cancel"]()}
        >
            <X class="h-4 w-4" />
        </button>
    {:else}
        <button
            class="hover:bg-muted cursor-pointer p-2"
            onclick={() =>
                zip.start(directory.name, directory.path, files, folderId, key)}
            title={m["files.download-zip"]()}
        >
            <FolderDown class="h-4 w-4" />
        </button>
    {/if}
    {#if onDelete}
        <ConfirmButton onConfirm={deleteAll} class="p-2" />
    {/if}
</div>
{#if zip.isActive}
    <ProgressBar percent={zip.percent} label={directory.name} />
{/if}
{#if error}
    <span class="text-destructive w-full text-sm">{error}</span>
{/if}
