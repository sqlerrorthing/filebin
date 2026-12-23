<script lang="ts">
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import * as m from "$lib/paraglide/messages";
    import { type UploadItem, uploadStore } from "$lib/stores/upload.svelte";
    import { formatBytes, formatDuration } from "$lib/utils";
    import { X } from "@lucide/svelte";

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
    <div class="flex w-full flex-col gap-1 text-sm">
        <div class="flex items-center gap-2">
            <span class="font-medium tabular-nums">{percent}%</span>
            <span
                class="text-muted-foreground min-w-0 flex-1 truncate
                    tabular-nums"
            >
                {m["files.size-counter"]({
                    used: formatBytes(sentBytes, 1),
                    max: formatBytes(totalBytes, 1),
                })}
                {#if uploadStore.speed > 0}
                    · {m["upload.time-left"]({
                        time: formatDuration(
                            (totalBytes - sentBytes) / uploadStore.speed
                        ),
                    })}
                {/if}
            </span>
            <button
                class="hover:bg-muted cursor-pointer p-2"
                onclick={() => active.forEach((u) => uploadStore.remove(u))}
                title={m["upload.cancel-all"]()}
            >
                <X class="h-4 w-4" />
            </button>
        </div>
        <ProgressBar {percent} label={m["upload.total"]()} class="h-1" />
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
