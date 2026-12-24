<script lang="ts">
    import { portal } from "$lib/actions/portal";
    import type { DecryptedFileView } from "$lib/files/download";
    import {
        decodeText,
        type PreviewFormat,
        toDataUrl,
    } from "$lib/files/preview";
    import { baseName } from "$lib/files/tree";
    import * as m from "$lib/paraglide/messages";
    import { Download, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";

    let {
        file,
        format,
        data,
        onDownload,
        onClose,
    }: {
        file: DecryptedFileView;
        format: PreviewFormat;
        data: Blob;
        onDownload: () => void;
        onClose: () => void;
    } = $props();

    const name = $derived(baseName(file.metadata.path));

    /** The browser does not support the format or the file is damaged. */
    let isUnsupported = $state(false);

    // The component is created anew for every preview, so the props are fixed.
    // svelte-ignore state_referenced_locally
    const { kind, type } = format;
    // svelte-ignore state_referenced_locally
    const url = URL.createObjectURL(data.slice(0, data.size, type));
    onDestroy(() => URL.revokeObjectURL(url));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

{#snippet unsupported()}
    <p class="text-muted-foreground text-center">
        {m["files.no-preview"]()}
    </p>
{/snippet}

<div
    use:portal
    class="bg-background/95 fixed inset-0 z-50 flex flex-col gap-3 p-4"
    role="dialog"
    aria-modal="true"
    aria-label={name}
>
    <div class="flex items-center gap-2">
        <span class="min-w-0 flex-1 truncate font-medium">
            {name}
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
        {#if isUnsupported}
            {@render unsupported()}
        {:else if kind === "image"}
            <img
                src={url}
                alt={name}
                class="max-h-full max-w-full object-contain"
                onerror={() => (isUnsupported = true)}
            />
        {:else if kind === "svg"}
            {#await toDataUrl(data, type) then dataUrl}
                <img
                    src={dataUrl}
                    alt={name}
                    class="h-full w-full object-contain"
                    onerror={() => (isUnsupported = true)}
                />
            {/await}
        {:else if kind === "video"}
            <!-- svelte-ignore a11y_media_has_caption -->
            <video
                src={url}
                controls
                class="max-h-full max-w-full"
                onerror={() => (isUnsupported = true)}
            ></video>
        {:else if kind === "audio"}
            <audio
                src={url}
                controls
                class="w-full max-w-md"
                onerror={() => (isUnsupported = true)}
            ></audio>
        {:else if kind === "pdf"}
            <iframe src={url} title={name} class="h-full w-full"></iframe>
        {:else}
            {#await decodeText(data) then text}
                {#if text === null}
                    {@render unsupported()}
                {:else}
                    <pre
                        class="bg-card h-full w-full overflow-auto p-3 text-sm
                            wrap-anywhere whitespace-pre-wrap">{text}</pre>
                {/if}
            {/await}
        {/if}
    </div>
</div>
