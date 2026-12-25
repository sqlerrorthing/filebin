<script lang="ts">
    import { activeFolder } from "$lib/stores/folder.svelte";
    import { shareClient } from "$lib/grpc";
    import { create } from "@bufbuild/protobuf";
    import {
        ShareRequestSchema,
        SendKeyRequestSchema,
    } from "$lib/grpc/gen/folder/v1/share_pb";
    import { Code, ConnectError } from "@connectrpc/connect";
    import {
        ShareConnection,
        describeShareError,
        retryRequest,
    } from "$lib/share.svelte";
    import {
        generateEcdhKeyPair,
        exportPublicKey,
        deriveSharedSecretKey,
        generateSasEmojis,
        encryptFolderKey,
    } from "$lib/crypt/share";
    import { LoaderCircle, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";
    import * as m from "$lib/paraglide/messages";
    import SasEmojis from "./SasEmojis.svelte";

    let { onClose } = $props<{ onClose: () => void }>();

    type ShareState =
        | { step: "loading" }
        | { step: "waiting"; code: string }
        | {
              step: "sas";
              emojis: string[];
              sharedSecretKey: CryptoKey;
          }
        | { step: "success" }
        | { step: "error"; message: string };

    let shareState = $state<ShareState>({ step: "loading" });
    let copied = $state(false);

    // The receiver leaves the session right after it gets the key, so the session
    // can be closed before the response to `sendKey` arrives
    let isSendingKey = false;

    let connection = $state<ShareConnection | null>(null);
    let isDestroyed = false;

    onDestroy(() => {
        isDestroyed = true;
        connection?.close();
    });

    function showError(message: string) {
        connection?.close();
        shareState = { step: "error", message };
    }

    async function startSharing() {
        const { id: folderId, key } = activeFolder;
        if (!folderId || !key) {
            return showError("No active folder or key");
        }

        connection?.close();
        const current = new ShareConnection();
        connection = current;
        shareState = { step: "loading" };

        try {
            const keyPair = await generateEcdhKeyPair();
            const publicKey = await exportPublicKey(keyPair.publicKey);

            const events = current.events(publicKey, (sessionId, signal) =>
                shareClient.share(
                    create(ShareRequestSchema, {
                        folderId,
                        publicKey,
                        sessionId,
                    }),
                    { signal }
                )
            );

            for await (const event of events) {
                switch (event.case) {
                    case "codeIssued":
                        shareState = {
                            step: "waiting",
                            code: event.value.code,
                        };
                        break;

                    case "receiverJoined": {
                        // It comes again after each reconnection
                        if (isSendingKey || shareState.step === "sas") break;

                        const sharedSecretKey = await deriveSharedSecretKey(
                            keyPair.privateKey,
                            event.value.receiverPublicKey
                        );
                        const emojis = await generateSasEmojis(sharedSecretKey);
                        if (current.isClosed) return;

                        shareState = { step: "sas", emojis, sharedSecretKey };
                        break;
                    }

                    case "sessionClosed":
                        if (!isSendingKey) {
                            showError(m["share.session.closed"]());
                        }
                        return;
                }
            }
        } catch (e) {
            if (current.isClosed || isSendingKey) return;

            // The connection was lost for too long while nobody had joined
            if (
                shareState.step === "waiting" &&
                e instanceof ConnectError &&
                e.code === Code.NotFound
            ) {
                return startSharing();
            }

            showError(describeShareError(e));
        }
    }

    async function confirmAndSendKey() {
        const sessionId = connection?.sessionId;
        if (shareState.step !== "sas" || !activeFolder.key || !sessionId) {
            return;
        }

        const { sharedSecretKey } = shareState;

        try {
            isSendingKey = true;
            shareState = { step: "loading" };
            const encryptedFolderKey = await encryptFolderKey(
                sharedSecretKey,
                activeFolder.key
            );

            await retryRequest(() =>
                shareClient.sendKey(
                    create(SendKeyRequestSchema, {
                        sessionId,
                        encryptedFolderKey,
                    }),
                    { timeoutMs: 10_000 }
                )
            );

            connection?.close();
            shareState = { step: "success" };
        } catch (e) {
            if (!isDestroyed) showError(describeShareError(e));
        } finally {
            isSendingKey = false;
        }
    }

    async function copyCode(code: string) {
        await navigator.clipboard.writeText(code);
        copied = true;
        setTimeout(() => (copied = false), 2000);
    }

    startSharing();
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

{#snippet action(label: string, onclick: () => void)}
    <button
        class="bg-primary text-primary-foreground min-h-16 w-full cursor-pointer
            px-4 text-xl font-semibold text-balance hover:opacity-90"
        {onclick}
    >
        {label}
    </button>
{/snippet}

<div
    class="fixed inset-0 z-50 flex items-center justify-center overflow-y-auto
        bg-black/80 p-5"
>
    <div
        class="bg-background border-border m-auto flex w-full max-w-md flex-col
            gap-6 border p-5"
        role="dialog"
        aria-modal="true"
        aria-labelledby="share-title"
    >
        <div class="flex items-center justify-between gap-2">
            <h2 id="share-title" class="text-2xl font-bold tracking-tight">
                {m["share.modal.title"]()}
            </h2>
            <button
                class="hover:bg-muted -mr-3 flex h-11 w-11 shrink-0
                    cursor-pointer items-center justify-center"
                onclick={onClose}
                title={m["common.actions.close"]()}
            >
                <X class="h-5 w-5" />
            </button>
        </div>

        <div
            class="flex min-h-48 flex-col items-center justify-center gap-6
                text-center"
        >
            {#if shareState.step === "loading"}
                <LoaderCircle class="h-8 w-8 animate-spin" />
            {:else if shareState.step === "waiting"}
                {@const { code } = shareState}
                <p class="text-muted-foreground text-balance">
                    {m["share.modal.action-hint"]()}
                </p>
                <div class="flex flex-col items-center gap-1">
                    <span
                        class="text-5xl font-bold tracking-widest"
                        data-testid="share-code"
                    >
                        {code}
                    </span>
                    {#if connection?.isReconnecting}
                        <span class="text-muted-foreground text-sm">
                            {m["share.session.reconnecting"]()}
                        </span>
                    {/if}
                </div>
                {@render action(
                    copied
                        ? m["common.actions.copied"]()
                        : m["common.actions.copy-code"](),
                    () => copyCode(code)
                )}
            {:else if shareState.step === "sas"}
                <p class="text-muted-foreground text-balance">
                    {m["share.verification.match-prompt"]()}
                </p>
                <SasEmojis emojis={shareState.emojis} />
                {@render action(
                    m["share.verification.confirm-btn"](),
                    confirmAndSendKey
                )}
                <!-- A stranger has guessed the code: start again with another one -->
                <button
                    class="hover:text-muted-foreground -my-3 min-h-11
                        cursor-pointer"
                    onclick={startSharing}
                >
                    {m["share.verification.reject-btn"]()}
                </button>
            {:else if shareState.step === "success"}
                <p class="text-xl font-semibold">
                    {m["share.session.success"]()}
                </p>
                {@render action(m["common.actions.close"](), onClose)}
            {:else if shareState.step === "error"}
                <p class="text-destructive text-balance" role="alert">
                    {shareState.message}
                </p>
                {@render action(m["share.session.new-code"](), startSharing)}
            {/if}
        </div>
    </div>
</div>
