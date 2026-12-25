<script lang="ts">
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import type { DecryptedFileView } from "$lib/files/download";
    import { ZipDownload } from "$lib/files/zip.svelte";
    import type { FolderId } from "$lib/grpc/gen/folder/v1/common_pb";
    import * as m from "$lib/paraglide/messages";
    import { X } from "@lucide/svelte";
    import { formatBytes } from "$lib/utils";
    import { onDestroy } from "svelte";

    let {
        name,
        files,
        bytes,
        folderId,
    }: {
        name: string;
        files: DecryptedFileView[];
        bytes: number;
        folderId: FolderId;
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
                class="hover:bg-muted flex h-11 w-11 cursor-pointer items-center
                    justify-center"
                onclick={() => zip.cancel()}
                title={m["common.actions.cancel"]()}
            >
                <X class="h-5 w-5" />
            </button>
        </div>
        <ProgressBar percent={zip.percent} label={m["files.download-all"]()} />
    {:else}
        <button
            class="bg-primary text-primary-foreground flex min-h-14
                cursor-pointer items-center justify-center px-3 text-lg
                font-semibold hover:opacity-90"
            onclick={() => zip.start(name, "", files, folderId)}
        >
            {m["files.download-all-size"]({ size: formatBytes(bytes, 1) })}
        </button>
    {/if}
    {#if zip.error}
        <span class="text-destructive text-sm">{zip.error}</span>
    {/if}
</div>
