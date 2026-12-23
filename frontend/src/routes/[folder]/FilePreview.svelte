<script lang="ts">
    import { portal } from "$lib/actions/portal";
    import type { DecryptedFileView, PreviewKind } from "$lib/files/download";
    import * as m from "$lib/paraglide/messages";
    import { Download, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";

    let {
        file,
        kind,
        data,
        onDownload,
        onClose,
    }: {
        file: DecryptedFileView;
        kind: PreviewKind;
        data: Uint8Array<ArrayBuffer>;
        onDownload: () => void;
        onClose: () => void;
    } = $props();

    // The component is created anew for every preview, so the props are fixed.
    // svelte-ignore state_referenced_locally
    const url = URL.createObjectURL(
        new Blob([data], { type: file.metadata.type })
    );
    onDestroy(() => URL.revokeObjectURL(url));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

<div
    use:portal
    class="bg-background/95 fixed inset-0 z-50 flex flex-col gap-3 p-4"
    role="dialog"
    aria-modal="true"
    aria-label={file.metadata.path}
>
    <div class="flex items-center gap-2">
        <span class="min-w-0 flex-1 truncate font-medium">
            {file.metadata.path}
        </span>
        <button
            class="hover:bg-muted cursor-pointer p-2"
            onclick={onDownload}
            title={m["common.actions.download"]()}
        >
            <Download class="h-5 w-5" />
        </button>
        <button
            class="hover:bg-muted cursor-pointer p-2"
            onclick={onClose}
            title={m["common.actions.close"]()}
        >
            <X class="h-5 w-5" />
        </button>
    </div>

    <div class="flex min-h-0 flex-1 items-center justify-center">
        {#if kind === "image"}
            <img
                src={url}
                alt={file.metadata.path}
                class="max-h-full max-w-full object-contain"
            />
        {:else if kind === "video"}
            <!-- svelte-ignore a11y_media_has_caption -->
            <video src={url} controls class="max-h-full max-w-full"></video>
        {:else if kind === "audio"}
            <audio src={url} controls class="w-full max-w-md"></audio>
        {:else}
            <pre
                class="bg-card h-full w-full overflow-auto p-3 text-sm
                    wrap-anywhere whitespace-pre-wrap">{new TextDecoder().decode(
                    data
                )}</pre>
        {/if}
    </div>
</div>
