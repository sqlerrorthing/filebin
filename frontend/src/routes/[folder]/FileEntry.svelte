<script lang="ts">
    import { Check, Download, Link, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";
    import ConfirmButton from "$lib/components/ConfirmButton.svelte";
    import Menu from "$lib/components/Menu.svelte";
    import ProgressBar from "$lib/components/ProgressBar.svelte";
    import { type DecryptedFileView, saveFile } from "$lib/files/download";
    import { previewFormat } from "$lib/files/preview";
    import { baseName } from "$lib/files/tree";
    import * as m from "$lib/paraglide/messages";
    import { formatBytes } from "$lib/utils";
    import FilePreview from "./FilePreview.svelte";

    let {
        file,
        hasOwnKey,
        isShiftHeld,
        onDelete,
        onFetch,
        getRawUrl,
    }: {
        file: DecryptedFileView;
        /** Otherwise the raw link opens the whole folder. */
        hasOwnKey: boolean;
        /** Shows all buttons of the row under the pointer instead of the menu. */
        isShiftHeld: boolean;
        onDelete?: () => Promise<void>;
        onFetch: (
            onProgress: (percent: number) => void,
            signal: AbortSignal
        ) => Promise<Blob>;
        getRawUrl: () => Promise<string>;
    } = $props();

    let progress = $state(0);
    let error = $state<string | null>(null);
    let fetching = $state.raw<AbortController | null>(null);
    let preview = $state.raw<Blob | null>(null);
    let isLinkCopied = $state(false);
    let isHovered = $state(false);

    const rawLinkHint = $derived(
        hasOwnKey
            ? m["files.raw-link-file-hint"]()
            : m["files.raw-link-folder-hint"]()
    );
    const fileName = $derived(baseName(file.metadata.path));
    const format = $derived(previewFormat(file));

    onDestroy(() => fetching?.abort());

    async function load(use: (data: Blob) => void) {
        if (fetching) return;

        const controller = new AbortController();
        fetching = controller;
        progress = 0;
        error = null;

        try {
            const data = await onFetch(
                (percent) => (progress = percent),
                controller.signal
            );
            if (!controller.signal.aborted) use(data);
        } catch (e) {
            if (!controller.signal.aborted) {
                error = m["files.download-error"]({
                    error: e instanceof Error ? e.message : String(e),
                });
            }
        } finally {
            fetching = null;
        }
    }

    async function copyRawLink(closeMenu?: () => void) {
        await navigator.clipboard.writeText(await getRawUrl());

        isLinkCopied = true;
        setTimeout(() => {
            isLinkCopied = false;
            closeMenu?.();
        }, 1000);
    }

    async function handleDelete() {
        error = null;
        try {
            await onDelete?.();
        } catch (e) {
            error = m["files.delete-error"]({
                error: e instanceof Error ? e.message : String(e),
            });
        }
    }
</script>

{#snippet name()}
    <span class="min-w-0 truncate" title={file.metadata.path}>
        {fileName}
    </span>
{/snippet}

{#snippet linkIcon()}
    {#if isLinkCopied}
        <Check class="h-5 w-5 text-green-500" />
    {:else}
        <Link class="h-5 w-5" />
    {/if}
{/snippet}

<div
    class="border-border flex w-full flex-col gap-1 border-b"
    role="group"
    aria-label={fileName}
    onpointerenter={() => (isHovered = true)}
    onpointerleave={() => (isHovered = false)}
>
    <div class="flex w-full items-center gap-2">
        {#if format}
            <button
                class="hover:text-muted-foreground flex min-w-0 flex-1
                    cursor-pointer items-center gap-2 py-3 text-left"
                onclick={() => load((data) => (preview = data))}
                title={m["common.actions.preview"]()}
            >
                {@render name()}
            </button>
        {:else}
            <div class="flex min-w-0 flex-1 items-center gap-2 py-3">
                {@render name()}
            </div>
        {/if}

        <span class="text-muted-foreground text-sm whitespace-nowrap">
            {formatBytes(file.size, 1)}
        </span>

        <div class="flex items-center">
            {#if fetching}
                <span class="text-sm tabular-nums">{progress}%</span>
                <button
                    class="hover:bg-muted flex h-11 w-11 cursor-pointer
                        items-center justify-center"
                    onclick={() => fetching?.abort()}
                    title={m["common.actions.cancel"]()}
                >
                    <X class="h-5 w-5" />
                </button>
            {:else}
                <button
                    class="hover:bg-muted flex h-11 w-11 cursor-pointer
                        items-center justify-center"
                    onclick={() => load((data) => saveFile(fileName, data))}
                    title={m["common.actions.download"]()}
                >
                    <Download class="h-5 w-5" />
                </button>
            {/if}
            {#if isShiftHeld && isHovered}
                <button
                    class="hover:bg-muted flex h-11 w-11 cursor-pointer
                        items-center justify-center"
                    onclick={() => copyRawLink()}
                    title={isLinkCopied
                        ? m["common.actions.copied"]()
                        : `${m["files.copy-raw-link"]()}. ${rawLinkHint}`}
                >
                    {@render linkIcon()}
                </button>
                {#if onDelete}
                    <ConfirmButton
                        onConfirm={handleDelete}
                        class="h-11 min-w-11 justify-center px-3"
                    />
                {/if}
            {:else}
                <Menu class="flex h-11 w-11 items-center justify-center">
                    {#snippet children(close)}
                        <button
                            class="hover:bg-muted flex cursor-pointer
                                items-center gap-2 px-3 py-2.5 text-left"
                            onclick={() => copyRawLink(close)}
                        >
                            {@render linkIcon()}
                            <span class="flex flex-col text-sm">
                                {isLinkCopied
                                    ? m["common.actions.copied"]()
                                    : m["files.copy-raw-link"]()}
                                <span class="text-muted-foreground text-xs">
                                    {rawLinkHint}
                                </span>
                            </span>
                        </button>
                        {#if onDelete}
                            <ConfirmButton
                                onConfirm={() => handleDelete().finally(close)}
                                label={m["common.actions.delete"]()}
                                class="px-3 py-2.5"
                            />
                        {/if}
                    {/snippet}
                </Menu>
            {/if}
        </div>
    </div>

    {#if fetching}
        <ProgressBar percent={progress} label={fileName} />
    {/if}
    {#if error}
        <span class="text-destructive text-sm">{error}</span>
    {/if}
</div>

{#if preview && format}
    {@const data = preview}
    <FilePreview
        {file}
        {format}
        {data}
        onDownload={() => saveFile(fileName, data)}
        onClose={() => (preview = null)}
    />
{/if}
