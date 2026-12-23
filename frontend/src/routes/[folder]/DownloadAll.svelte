<script lang="ts">
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import type { DecryptedFileView } from "$lib/files/download";
    import { ZipDownload } from "$lib/files/zip.svelte";
    import type { FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
    import * as m from "$lib/paraglide/messages";
    import { FolderDown, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";

    let {
        name,
        files,
        folderId,
        key,
    }: {
        name: string;
        files: DecryptedFileView[];
        folderId: FolderId;
        key: CryptoKey;
    } = $props();

    const zip = new ZipDownload();
    onDestroy(() => zip.cancel());
</script>

<div class="flex flex-col gap-1">
    {#if zip.isActive}
        <div class="flex items-center gap-2 text-sm">
            <span class="flex-1">{m["files.download-all"]()}</span>
            <span class="tabular-nums">{zip.percent}%</span>
            <button
                class="hover:bg-muted cursor-pointer p-2"
                onclick={() => zip.cancel()}
                title={m["common.actions.cancel"]()}
            >
                <X class="h-4 w-4" />
            </button>
        </div>
        <ProgressBar percent={zip.percent} label={m["files.download-all"]()} />
    {:else}
        <button
            class="hover:bg-muted flex cursor-pointer items-center
                justify-center gap-2 border px-3 py-2 text-sm"
            onclick={() => zip.start(name, "", files, folderId, key)}
        >
            <FolderDown class="h-4 w-4" />
            {m["files.download-all"]()}
        </button>
    {/if}
    {#if zip.error}
        <span class="text-destructive text-sm">{zip.error}</span>
    {/if}
</div>
