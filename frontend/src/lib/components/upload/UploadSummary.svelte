<script lang="ts">
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import * as m from "$lib/paraglide/messages";
    import { type UploadItem, uploadStore } from "$lib/stores/upload.svelte";
    import { formatBytes, formatDuration } from "$lib/utils";

    let { uploads }: { uploads: UploadItem[] } = $props();

    const failed = $derived(uploads.filter((u) => u.status.case === "error"));
    const active = $derived(uploads.filter((u) => u.isActive));
    const counted = $derived(uploads.filter((u) => u.status.case !== "error"));

    const totalBytes = $derived(
        counted.reduce((sum, u) => sum + u.file.size, 0)
    );
    const sentBytes = $derived(
        counted.reduce((sum, u) => sum + u.sentBytes, 0)
    );
    const percent = $derived(
        Math.min(99, Math.floor((sentBytes / totalBytes) * 100))
    );
    const retryable = $derived(
        failed.filter((u) => u.status.case === "error" && u.status.canRetry)
    );
</script>

{#if active.length > 0}
    <div class="border-muted flex w-full flex-col gap-2 border p-3">
        <div class="flex items-baseline justify-between gap-2">
            <span class="font-medium">{m["upload.total"]()}</span>
            <span class="text-2xl font-bold tabular-nums">{percent}%</span>
        </div>

        <ProgressBar {percent} label={m["upload.total"]()} class="h-2.5" />

        <div
            class="text-muted-foreground flex flex-wrap justify-between gap-x-3
                text-sm tabular-nums"
        >
            <span>
                {m["files.size-counter"]({
                    used: formatBytes(sentBytes, 1),
                    max: formatBytes(totalBytes, 1),
                })}
            </span>
            {#if uploadStore.speed > 0}
                <span>{formatBytes(uploadStore.speed, 1)}/s</span>
                <span>
                    {m["upload.time-left"]({
                        time: formatDuration(
                            (totalBytes - sentBytes) / uploadStore.speed
                        ),
                    })}
                </span>
            {/if}
        </div>

        <div class="flex items-center justify-between gap-2 text-sm">
            <span class="text-muted-foreground">
                {m["upload.files-left"]({ count: active.length })}
            </span>
            <button
                class="hover:bg-muted cursor-pointer px-2 py-1"
                onclick={() => active.forEach((u) => uploadStore.remove(u))}
            >
                {m["upload.cancel-all"]()}
            </button>
        </div>
    </div>
{/if}

{#if failed.length > 0}
    <div class="flex w-full items-center justify-between gap-2 text-sm">
        <span class="text-destructive">
            {m["upload.failed"]({ count: failed.length })}
        </span>
        {#if retryable.length > 1}
            <button
                class="hover:bg-muted cursor-pointer px-2 py-1"
                onclick={() => retryable.forEach((u) => uploadStore.retry(u))}
            >
                {m["upload.retry-all"]()}
            </button>
        {/if}
    </div>
{/if}
