<script lang="ts">
    import ConfirmButton from "$lib/components/ConfirmButton.svelte";
    import Menu from "$lib/components/Menu.svelte";
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import type { DecryptedFileView } from "$lib/files/download";
    import type { TreeDirectory } from "$lib/files/tree";
    import { ZipDownload } from "$lib/files/zip.svelte";
    import type { FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
    import * as m from "$lib/paraglide/messages";
    import { formatBytes } from "$lib/utils";
    import { Download, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";

    let {
        directory,
        folderId,
        onDelete,
    }: {
        directory: TreeDirectory<DecryptedFileView>;
        folderId: FolderId;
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
            class="hover:bg-muted flex h-11 w-11 cursor-pointer items-center
                justify-center"
            onclick={() => zip.cancel()}
            title={m["common.actions.cancel"]()}
        >
            <X class="h-5 w-5" />
        </button>
    {:else}
        <button
            class="hover:bg-muted flex h-11 w-11 cursor-pointer items-center
                justify-center"
            onclick={() =>
                zip.start(directory.name, directory.path, files, folderId)}
            title={m["files.download-zip"]()}
        >
            <Download class="h-5 w-5" />
        </button>
    {/if}
    {#if onDelete}
        <Menu class="flex h-11 w-11 items-center justify-center">
            {#snippet children(close)}
                <ConfirmButton
                    onConfirm={() => deleteAll().finally(close)}
                    label={m["common.actions.delete"]()}
                    class="px-3 py-2.5"
                />
            {/snippet}
        </Menu>
    {/if}
</div>
{#if zip.isActive}
    <ProgressBar percent={zip.percent} label={directory.name} />
{/if}
{#if error}
    <span class="text-destructive w-full text-sm">{error}</span>
{/if}
