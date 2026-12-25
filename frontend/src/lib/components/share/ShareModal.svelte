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
    import { LoaderCircle, Check, ShieldCheck, Copy, X } from "@lucide/svelte";
    import { onDestroy } from "svelte";
    import * as m from "$lib/paraglide/messages";

    let { onClose } = $props<{ onClose: () => void }>();

    type ShareState =
        | { step: "loading" }
        | { step: "waiting"; code: string; ttl: number }
        | {
              step: "sas";
              emojis: string[];
              sharedSecretKey: CryptoKey;
          }
        | { step: "success" }
        | { step: "error"; message: string };

    let shareState = $state<ShareState>({ step: "loading" });
    let copied = $state(false);

    let secondsLeft = $state(0);

    // The receiver leaves the session right after it gets the key, so the session
    // can be closed before the response to `sendKey` arrives
    let isSendingKey = false;

    $effect(() => {
        if (shareState.step !== "waiting") return;

        secondsLeft = shareState.ttl;

        const interval = setInterval(() => {
            secondsLeft = Math.max(0, secondsLeft - 1);
            if (secondsLeft === 0) {
                clearInterval(interval);
            }
        }, 1000);

        return () => clearInterval(interval);
    });

    let formattedTime = $derived(() => {
        const minutes = Math.floor(secondsLeft / 60);
        const seconds = secondsLeft % 60;
        return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
    });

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
                    case "codeRotated":
                        shareState = {
                            step: "waiting",
                            code: event.value.code,
                            ttl: event.value.ttlSeconds,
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

<div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
>
    <div
        class="bg-card relative flex w-full max-w-md flex-col gap-4 border p-6
            shadow-lg"
    >
        <button
            class="text-muted-foreground hover:text-foreground absolute top-4
                right-4 cursor-pointer"
            onclick={onClose}
        >
            <X class="h-5 w-5" />
        </button>

        <h2 class="flex items-center gap-2 text-xl font-bold">
            <ShieldCheck class="text-primary h-6 w-6" />
            {m["share.modal.title"]()}
        </h2>

        {#if shareState.step === "loading"}
            <div class="flex flex-col items-center justify-center gap-3 py-8">
                <LoaderCircle class="text-primary h-8 w-8 animate-spin" />
                <p class="text-muted-foreground">{m["share.session.init"]()}</p>
            </div>
        {:else if shareState.step === "waiting"}
            {@const waitingState = shareState}
            <div class="flex flex-col items-center justify-center gap-4 py-6">
                <p class="text-muted-foreground text-center text-sm">
                    {m["share.modal.action-hint"]()}
                </p>
                <div class="bg-muted flex items-center gap-3 p-4">
                    <span class="font-mono text-3xl font-bold tracking-widest"
                        >{waitingState.code}</span
                    >
                    <button
                        class="hover:bg-background cursor-pointer border p-2"
                        onclick={() => copyCode(waitingState.code)}
                        title={m["common.actions.copy-code"]()}
                    >
                        {#if copied}
                            <Check class="h-5 w-5 text-green-500" />
                        {:else}
                            <Copy class="h-5 w-5" />
                        {/if}
                    </button>
                </div>
                <div
                    class="text-muted-foreground flex items-center gap-2
                        text-xs"
                >
                    <LoaderCircle class="h-3 w-3 animate-spin" />
                    <span>
                        {connection?.isReconnecting
                            ? m["share.session.reconnecting"]()
                            : formattedTime()}
                    </span>
                </div>
            </div>
        {:else if shareState.step === "sas"}
            <div class="flex flex-col items-center justify-center gap-4 py-4">
                <div class="bg-primary/10 text-primary p-3 text-center text-sm">
                    {m["share.verification.match-prompt"]()}
                </div>
                <div
                    class="bg-muted flex max-w-full flex-wrap items-center
                        justify-center gap-2 p-4 sm:gap-4"
                >
                    {#each shareState.emojis as emoji}
                        <span class="text-2xl select-none sm:text-4xl"
                            >{emoji}</span
                        >
                    {/each}
                </div>
                <p class="text-muted-foreground text-center text-xs">
                    {m["share.verification.instruction"]()}
                </p>
                <button
                    class="bg-primary text-primary-foreground flex w-full
                        cursor-pointer items-center justify-center gap-2 py-2
                        font-medium hover:opacity-90"
                    onclick={confirmAndSendKey}
                >
                    <Check class="h-4 w-4" />
                    {m["share.verification.confirm-btn"]()}
                </button>
            </div>
        {:else if shareState.step === "success"}
            <div class="flex flex-col items-center justify-center gap-4 py-8">
                <div
                    class="flex h-12 w-12 items-center justify-center
                        text-green-500"
                >
                    <Check class="h-6 w-6" />
                </div>
                <p class="text-center font-medium">
                    {m["share.session.success"]()}
                </p>
                <button
                    class="bg-muted hover:bg-muted/80 cursor-pointer px-4 py-2
                        text-sm"
                    onclick={onClose}
                >
                    {m["common.actions.close"]()}
                </button>
            </div>
        {:else if shareState.step === "error"}
            <div class="flex flex-col items-center justify-center gap-4 py-6">
                <p class="text-destructive text-center">{shareState.message}</p>
                <button
                    class="bg-primary text-primary-foreground cursor-pointer
                        px-4 py-2 text-sm hover:opacity-90"
                    onclick={startSharing}
                >
                    {m["share.session.new-code"]()}
                </button>
            </div>
        {/if}
    </div>
</div>
