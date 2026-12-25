<script lang="ts">
    import { activeFolder } from "$lib/stores/folder.svelte";
    import { page } from "$app/state";
    import { folderClient, useGrpc } from "$lib/grpc";
    import { onDestroy, onMount } from "svelte";
    import * as m from "$lib/paraglide/messages";
    import { exportKey, importKeyFromUrlSafe } from "$lib/crypt";
    import ErrorBanner from "$lib/components/error/ErrorBanner.svelte";
    import { Check, Link, LoaderCircle, Share2 } from "@lucide/svelte";
    import ShareModal from "$lib/components/share/ShareModal.svelte";
    import { create } from "@bufbuild/protobuf";
    import {
        DeleteFolderRequestSchema,
        GetFolderRequestSchema,
    } from "$lib/grpc/gen/folder/v1/folder_pb";
    import {
        type FolderId,
        FolderIdSchema,
    } from "$lib/grpc/gen/folder/v1/common_pb";
    import type { DateTime } from "$lib/grpc/gen/google/type/datetime_pb";
    import { Code, ConnectError } from "@connectrpc/connect";
    import FolderName from "./FolderName.svelte";
    import { goto } from "$app/navigation";
    import { getLocale, localizeHref } from "$lib/paraglide/runtime";
    import FileList from "./FileList.svelte";
    import { uploadStore } from "$lib/stores/upload.svelte";
    import { limitsStore } from "$lib/stores/limits.svelte";
    import Upload from "$lib/components/upload/Upload.svelte";
    import ConfirmButton from "$lib/components/ConfirmButton.svelte";

    const useGetFolder = useGrpc(folderClient.getFolder);
    const useDeleteFolder = useGrpc(folderClient.deleteFolder);

    /** Pause before the updates stream connects again. */
    const RECONNECT_DELAY_MS = 3_000;

    const updatesController = new AbortController();
    onDestroy(() => updatesController.abort());

    let filesList: FileList | null = $state(null);

    const uploads = $derived(
        uploadStore.items.filter((u) => u.folderId === activeFolder.id?.value)
    );
    const isFull = $derived.by(() => {
        const limits = limitsStore.data;
        const usage = activeFolder.usage;
        return (
            !!limits &&
            !!usage &&
            (usage.files >= limits.maxFilesPerFolder ||
                usage.bytes >= limits.maxFolderSize)
        );
    });

    let localLoading = $state(true);
    let localError = $state<string | null>(null);
    let deleteError = $state<string | null>(null);

    const isLoading = $derived(localLoading || activeFolder.isDecrypting);
    const errorMessage = $derived(localError || activeFolder.error);

    const routeFolderId = $derived(page.params.folder);

    onMount(async () => {
        const keyString = page.url.hash.replace("#", "");

        if (
            activeFolder.key !== null &&
            activeFolder.id !== null &&
            activeFolder.id.value === routeFolderId &&
            (await exportKey(activeFolder.key)) === keyString
        ) {
            localLoading = false;
            listenForUpdates(activeFolder.id);
            return;
        }

        try {
            localLoading = true;
            const key = await importKeyFromUrlSafe(keyString);

            await useGetFolder.call(
                create(GetFolderRequestSchema, {
                    id: create(FolderIdSchema, {
                        value: routeFolderId,
                    }),
                })
            );

            if (useGetFolder.error instanceof ConnectError) {
                if (useGetFolder.error.code === Code.NotFound) {
                    localError = m["folders.errors.not-found"]();
                } else if (useGetFolder.error.code === Code.InvalidArgument) {
                    localError = m["folders.errors.incorrect-id"]();
                } else {
                    localError = useGetFolder.error.toString();
                }
            }

            if (useGetFolder.data) {
                await activeFolder.set(useGetFolder.data, key, undefined);

                listenForUpdates(useGetFolder.data.id!!);
            }
        } catch (e: any) {
            localError = e.message;
        } finally {
            localLoading = false;
        }
    });

    async function listenForUpdates(id: FolderId) {
        const { signal } = updatesController;

        for (let isFirst = true; !signal.aborted; isFirst = false) {
            if (!isFirst) {
                await new Promise((r) => setTimeout(r, RECONNECT_DELAY_MS));
                if (signal.aborted) return;
                filesList?.refresh();
            }

            try {
                for await (const { update } of folderClient.updates(
                    { id },
                    { signal }
                )) {
                    switch (update.case) {
                        case "folderDeleted":
                            await leaveDeletedFolder();
                            return;
                        case "newFile":
                            if (update.value.file) {
                                await filesList?.addFile(update.value.file);
                            }
                            break;
                        case "fileDeleted":
                            filesList?.removeFile(update.value.fileId!!.value);
                            break;
                    }
                }
            } catch (e) {
                if (!signal.aborted) console.error("Updates stream error:", e);
            }
        }
    }

    async function leaveDeletedFolder() {
        if (updatesController.signal.aborted) return;
        updatesController.abort();

        uploadStore.removeAll(routeFolderId!!);
        activeFolder.clear();
        await goto(localizeHref("/"), { replaceState: true });
    }

    async function deleteFolder() {
        if (!activeFolder.ownedRef) {
            return;
        }

        deleteError = null;

        try {
            const resp = await useDeleteFolder.call(
                create(DeleteFolderRequestSchema, {
                    ownedFolder: activeFolder.ownedRef,
                })
            );

            if (resp) await leaveDeletedFolder();
        } finally {
            deleteError = useDeleteFolder.error?.message ?? null;
        }
    }

    let isSharing = $state(false);
    let isLinkCopied = $state(false);

    async function copyLink() {
        const key = await exportKey(activeFolder.key!!);
        const path = localizeHref(`/${activeFolder.id!!.value}`);
        await navigator.clipboard.writeText(`${location.origin}${path}#${key}`);

        isLinkCopied = true;
        setTimeout(() => (isLinkCopied = false), 2000);
    }

    function formatDate(date: DateTime): string {
        return new Date(
            Date.UTC(
                date.year,
                date.month - 1,
                date.day,
                date.hours,
                date.minutes
            )
        ).toLocaleString(getLocale(), {
            dateStyle: "medium",
            timeStyle: "short",
        });
    }
</script>

{#if isLoading}
    <div class="flex justify-center">
        <LoaderCircle class="h-auto w-8 animate-spin" />
    </div>
{:else if errorMessage}
    <ErrorBanner error={errorMessage} />
{:else if activeFolder.decrypted}
    <div class="flex flex-col gap-4">
        <div class="flex items-center">
            <div class="min-w-0 flex-1">
                <FolderName />
            </div>

            <div class="flex items-center">
                <button
                    class="hover:bg-muted flex h-11 w-11 cursor-pointer
                        items-center justify-center"
                    onclick={copyLink}
                    title={isLinkCopied
                        ? m["common.actions.copied"]()
                        : m["common.actions.copy-link"]()}
                >
                    {#if isLinkCopied}
                        <Check class="h-5 w-5 text-green-500" />
                    {:else}
                        <Link class="h-5 w-5" />
                    {/if}
                </button>
                <button
                    class="hover:bg-muted flex h-11 w-11 cursor-pointer
                        items-center justify-center"
                    onclick={() => (isSharing = true)}
                    title={m["share.modal.title"]()}
                >
                    <Share2 class="h-5 w-5" />
                </button>
                {#if activeFolder.token}
                    <ConfirmButton
                        onConfirm={deleteFolder}
                        class="h-11 min-w-11 justify-center px-3"
                    />
                {/if}
            </div>
        </div>

        {#if deleteError}
            <ErrorBanner error={deleteError} />
        {/if}

        {#if activeFolder.decrypted.expiredAt}
            <span class="text-muted-foreground text-sm">
                {m["folders.expires"]({
                    date: formatDate(activeFolder.decrypted.expiredAt),
                })}
            </span>
        {/if}

        <FileList
            id={activeFolder.id!!}
            {uploads}
            key={activeFolder.key!!}
            ownedRef={activeFolder.ownedRef}
            bind:this={filesList}
        />

        {#if activeFolder.token}
            <div class="flex justify-center">
                {#if isFull}
                    <span class="text-muted-foreground text-sm">
                        {m["files.full"]()}
                    </span>
                {:else}
                    <Upload />
                {/if}
            </div>
        {/if}
    </div>

    {#if isSharing}
        <ShareModal onClose={() => (isSharing = false)} />
    {/if}
{/if}
