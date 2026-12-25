<script lang="ts">
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import { baseName } from "$lib/files/tree";
    import * as m from "$lib/paraglide/messages";
    import { type UploadItem, uploadStore } from "$lib/stores/upload.svelte";
    import { formatBytes } from "$lib/utils";
    import { RotateCcw, X } from "@lucide/svelte";

    let { upload }: { upload: UploadItem } = $props();

    const status = $derived(upload.status);
    const name = $derived(baseName(upload.path));
</script>

<div class="border-border flex w-full flex-col gap-1 border-b pt-1 pb-3">
    <div class="flex items-center gap-2">
        <span class="min-w-0 flex-1 truncate" title={upload.path}>
            {name}
        </span>

        {#if status.case !== "error"}
            <span class="font-medium tabular-nums">{upload.percent}%</span>
        {:else if status.canRetry}
            <button
                class="hover:bg-muted flex h-11 w-11 cursor-pointer items-center
                    justify-center"
                onclick={() => uploadStore.retry(upload)}
                title={m["common.actions.retry"]()}
            >
                <RotateCcw class="h-5 w-5" />
            </button>
        {/if}

        <button
            class="hover:bg-muted flex h-11 w-11 cursor-pointer items-center
                justify-center"
            onclick={() => uploadStore.remove(upload)}
            title={m["common.actions.cancel"]()}
        >
            <X class="h-5 w-5" />
        </button>
    </div>

    {#if status.case === "error"}
        <span class="text-destructive text-sm">{status.error}</span>
    {:else}
        <ProgressBar percent={upload.percent} label={name} />
        <span class="text-muted-foreground text-sm tabular-nums">
            {#if status.case === "queued" || status.case === "finishing" || status.case === "retrying"}
                {m[`upload.status.${status.case}`]()}
            {:else}
                {m["files.size-counter"]({
                    used: formatBytes(upload.sentBytes, 1),
                    max: formatBytes(upload.file.size, 1),
                })}
            {/if}
        </span>
    {/if}
</div>
