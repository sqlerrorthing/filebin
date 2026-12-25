<script lang="ts">
    import "./layout.css";
    import favicon from "$lib/assets/favicon.ico";
    import { limitsStore } from "$lib/stores/limits.svelte";
    import { onMount, type Snippet } from "svelte";
    import { page } from "$app/state";
    import * as m from "$lib/paraglide/messages";
    import { ParaglideMessage } from "@inlang/paraglide-js-svelte";
    import LanguageSwitch from "./LanguageSwitch.svelte";
    import { uploadStore } from "$lib/stores/upload.svelte";
    import { localizeHref } from "$lib/paraglide/runtime";

    let { children } = $props();

    const isHome = $derived(page.route.id === "/");

    onMount(async () => {
        if (!limitsStore.data && !limitsStore.hasCalled) {
            await limitsStore.fetch();
        }
    });

    function confirmLeaving(event: BeforeUnloadEvent) {
        if (uploadStore.isActive) event.preventDefault();
    }
</script>

<svelte:window onbeforeunload={confirmLeaving} />

<svelte:head>
    <title>Filebin</title>
    <link rel="icon" href={favicon} />
</svelte:head>

<div class="mx-auto flex min-h-screen w-full max-w-xl flex-col px-5">
    {#if !isHome}
        <header class="pt-8">
            <a
                href={localizeHref("/")}
                title={m["common.actions.home"]()}
                class="inline-block"
            >
                <img
                    src={favicon}
                    class="h-14 w-14 object-contain"
                    alt={m["common.actions.home"]()}
                />
            </a>
        </header>
    {/if}

    <main class={["flex flex-1 flex-col py-6", isHome && "justify-center"]}>
        {@render children()}
    </main>

    <footer
        class="text-muted-foreground flex flex-wrap items-center justify-center
            gap-x-6 gap-y-1 py-4 text-sm"
    >
        <LanguageSwitch />

        {#snippet link({
            children,
            options,
        }: {
            children?: Snippet;
            options: Record<string, unknown>;
        })}
            <a
                href={options.to as string}
                class="hover:text-foreground py-2 underline underline-offset-4"
                target="_blank"
            >
                {@render children?.()}
            </a>
        {/snippet}

        <span>
            <ParaglideMessage
                message={m["footer.source-code"]}
                inputs={{ url: "https://github.com/sqlerrorthing/filebin" }}
                {link}
            />
        </span>
        <span>
            <ParaglideMessage
                message={m["footer.made-by"]}
                inputs={{
                    author: "sqlerrorthing",
                    authorUrl: "https://github.com/sqlerrorthing",
                }}
                {link}
            />
        </span>
    </footer>
</div>
