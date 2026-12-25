<script lang="ts">
    import { shareClient } from "$lib/grpc";
    import { create } from "@bufbuild/protobuf";
    import { JoinRequestSchema } from "$lib/grpc/gen/folder/v1/share_pb";
    import { Code, ConnectError } from "@connectrpc/connect";
    import { ShareConnection, describeShareError } from "$lib/share.svelte";
    import {
        generateEcdhKeyPair,
        exportPublicKey,
        deriveSharedSecretKey,
        generateSasEmojis,
        decryptFolderKey,
    } from "$lib/crypt/share";
    import { exportKey } from "$lib/crypt";
    import { LoaderCircle } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { localizeHref } from "$lib/paraglide/runtime";
    import { onDestroy } from "svelte";
    import * as m from "$lib/paraglide/messages";
    import CodeInput from "$lib/components/share/join-share/CodeInput.svelte";

    const digits = 6;

    let isOpen = $state(false);

    type JoinState =
        | { step: "input" }
        | { step: "connecting" }
        | { step: "sas"; emojis: string[] }
        | { step: "decrypting" }
        | { step: "error"; message: string };

    let joinState = $state<JoinState>({ step: "input" });

    let connection = $state<ShareConnection | null>(null);

    onDestroy(() => cancelSession());

    function cancelSession() {
        connection?.close();
        connection = null;
        joinState = { step: "input" };
    }

    function showError(message: string) {
        joinState = { step: "error", message };
    }

    async function handleJoin(code: string) {
        cancelSession();
        joinState = { step: "connecting" };

        const current = new ShareConnection();
        connection = current;

        try {
            const keyPair = await generateEcdhKeyPair();
            const publicKey = await exportPublicKey(keyPair.publicKey);

            const events = current.events(publicKey, (sessionId, signal) =>
                shareClient.join(
                    create(JoinRequestSchema, { code, publicKey, sessionId }),
                    { signal }
                )
            );

            let sharedSecretKey: CryptoKey | null = null;

            for await (const event of events) {
                switch (event.case) {
                    case "sessionConnected": {
                        sharedSecretKey = await deriveSharedSecretKey(
                            keyPair.privateKey,
                            event.value.senderPublicKey
                        );
                        const emojis = await generateSasEmojis(sharedSecretKey);
                        if (current.isClosed) return;
                        joinState = { step: "sas", emojis };
                        break;
                    }

                    case "keyReceived": {
                        joinState = { step: "decrypting" };

                        const { encryptedFolderKey, folderId } = event.value;

                        const folderKey = await decryptFolderKey(
                            sharedSecretKey!!,
                            encryptedFolderKey
                        );
                        const keyString = await exportKey(folderKey);
                        if (current.isClosed) return;

                        // Leaving the page closes the session
                        await goto(
                            localizeHref(`/${folderId!!.value}#${keyString}`)
                        );
                        return;
                    }

                    case "sessionClosed":
                        // The sender closed the session without sending the key
                        current.close();
                        return showError(m["share.session.closed"]());
                }
            }
        } catch (e) {
            if (current.isClosed) return;
            current.close();
            showError(
                e instanceof ConnectError && e.code === Code.InvalidArgument
                    ? m["share.errors.invalid-code"]()
                    : describeShareError(e)
            );
        }
    }

    function clearError() {
        if (joinState.step === "error") joinState = { step: "input" };
    }
</script>

<div class="flex w-full flex-col gap-3">
    {#if !isOpen}
        <button
            class="text-muted-foreground hover:text-foreground mx-auto min-h-11
                cursor-pointer underline underline-offset-4"
            onclick={() => (isOpen = true)}
        >
            {m["home.enter-code"]()}
        </button>
    {:else if joinState.step === "input" || joinState.step === "error"}
        {@const s = joinState}

        <div class="flex flex-col items-center justify-center gap-2">
            <p class="text-sm font-medium">
                {m["share.modal.enter-code"]({ len: digits })}
            </p>

            <CodeInput
                length={digits}
                label={m["share.modal.enter-code"]({ len: digits })}
                onComplete={handleJoin}
                onInput={clearError}
            />

            {#if s.step === "error"}
                <span
                    class="text-destructive text-center text-sm text-balance"
                    role="alert"
                >
                    {s.message}
                </span>
            {/if}
        </div>
    {:else if joinState.step === "connecting"}
        <div
            class="text-muted-foreground flex flex-col items-center
                justify-center gap-3 py-4"
        >
            <div class="flex items-center gap-2">
                <LoaderCircle class="text-primary h-5 w-5 animate-spin" />
                {connection?.isReconnecting
                    ? m["share.session.reconnecting"]()
                    : m["share.session.connecting"]()}
            </div>
            <button
                type="button"
                class="bg-muted hover:bg-muted/80 text-foreground cursor-pointer
                    px-3 py-1 text-xs"
                onclick={cancelSession}
            >
                {m["common.actions.close"]()}
            </button>
        </div>
    {:else if joinState.step === "sas"}
        {@const s = joinState}
        <div class="flex flex-col items-center justify-center gap-3 py-2">
            <div class="text-muted-foreground text-center text-xs">
                {m["share.verification.verify-sender"]()}
            </div>
            <div
                class="bg-muted flex max-w-full flex-wrap items-center
                    justify-center gap-2 p-4 sm:gap-4"
            >
                {#each s.emojis as emoji}
                    <span class="text-2xl select-none sm:text-4xl">{emoji}</span
                    >
                {/each}
            </div>
            <div class="text-primary flex items-center gap-2 text-xs">
                <LoaderCircle class="h-3 w-3 animate-spin" />
                {connection?.isReconnecting
                    ? m["share.session.reconnecting"]()
                    : m["share.session.waiting-sender"]()}
            </div>
            <button
                type="button"
                class="bg-muted hover:bg-muted/80 text-foreground mt-2
                    cursor-pointer px-3 py-1 text-xs"
                onclick={cancelSession}
            >
                {m["common.actions.close"]()}
            </button>
        </div>
    {:else if joinState.step === "decrypting"}
        <div
            class="text-muted-foreground flex items-center justify-center gap-2
                py-4"
        >
            <LoaderCircle class="text-primary h-5 w-5 animate-spin" />
            {m["share.session.decrypting"]()}
        </div>
    {/if}
</div>
