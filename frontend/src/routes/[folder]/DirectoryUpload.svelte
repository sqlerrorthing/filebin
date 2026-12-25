<script lang="ts">
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import * as m from "$lib/paraglide/messages";
    import { type UploadItem, uploadStore } from "$lib/stores/upload.svelte";
    import { X } from "@lucide/svelte";

    let {
        path,
        uploads,
    }: {
        path: string;
        /** All uploads of the directory, with the completed ones. */
        uploads: UploadItem[];
    } = $props();

    const failed = $derived(uploads.filter((u) => u.status.case === "error"));
    const counted = $derived(uploads.filter((u) => u.status.case !== "error"));
    const totalBytes = $derived(
        counted.reduce((sum, u) => sum + u.file.size, 0)
    );
    const sentBytes = $derived(
        counted.reduce((sum, u) => sum + u.sentBytes, 0)
    );
    const isActive = $derived(uploads.some((u) => u.isActive));
    const percent = $derived(
        Math.min(99, Math.floor((sentBytes / totalBytes) * 100))
    );

    function cancel() {
        uploads
            .filter((u) => u.status.case !== "completed")
            .forEach((u) => uploadStore.remove(u));
    }
</script>

{#if isActive}
    <span class="font-medium tabular-nums">{percent}%</span>
{/if}
<button
    class="hover:bg-muted flex h-11 w-11 cursor-pointer items-center
        justify-center"
    onclick={cancel}
    title={m["common.actions.cancel"]()}
>
    <X class="h-5 w-5" />
</button>
{#if failed.length > 0}
    <span class="text-destructive w-full text-sm">
        {m["upload.failed"]({ count: failed.length })}
    </span>
{/if}
{#if isActive}
    <ProgressBar {percent} label={path} />
{/if}
