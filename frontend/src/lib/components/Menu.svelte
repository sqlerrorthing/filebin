<script lang="ts">
    import { EllipsisVertical } from "@lucide/svelte";
    import type { Snippet } from "svelte";
    import * as m from "$lib/paraglide/messages";
    import { cn } from "$lib/utils";

    let {
        children,
        class: className,
    }: {
        /** The items. Receives a function that closes the menu. */
        children: Snippet<[() => void]>;
        class?: string;
    } = $props();

    let isOpen = $state(false);
    let root: HTMLElement;
    let trigger: HTMLButtonElement;

    const close = () => (isOpen = false);

    function closeFromOutside(event: Event) {
        if (isOpen && !root.contains(event.target as Node)) close();
    }

    function handleKeydown(event: KeyboardEvent) {
        if (isOpen && event.key === "Escape") {
            close();
            trigger.focus();
        }
    }

    /** The menu of the last row can open below the edge of the screen. */
    function reveal(node: HTMLElement) {
        node.scrollIntoView({ block: "nearest" });
    }
</script>

<svelte:window
    onpointerdown={closeFromOutside}
    onfocusin={closeFromOutside}
    onkeydown={handleKeydown}
/>

<div class="relative" bind:this={root}>
    <button
        class={cn(
            "hover:bg-muted block cursor-pointer",
            className,
            isOpen && "bg-muted"
        )}
        bind:this={trigger}
        onclick={() => (isOpen = !isOpen)}
        aria-expanded={isOpen}
        title={m["common.actions.more"]()}
    >
        <EllipsisVertical class="h-4 w-4" />
    </button>

    {#if isOpen}
        <div
            class="bg-popover text-popover-foreground border-border absolute
                top-full right-0 z-10 flex w-max flex-col border shadow-lg"
            use:reveal
        >
            {@render children(close)}
        </div>
    {/if}
</div>
