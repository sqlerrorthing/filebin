<script lang="ts" generics="T">
    import type { TreeDirectory } from "$lib/files/tree";
    import { cn } from "$lib/utils";
    import { ChevronRight } from "@lucide/svelte";
    import type { Snippet } from "svelte";
    import FileTree from "./FileTree.svelte";

    let {
        directory,
        getKey,
        entry,
        details,
    }: {
        directory: TreeDirectory<T>;
        getKey: (file: T) => string;
        entry: Snippet<[T]>;
        details: Snippet<[TreeDirectory<T>]>;
    } = $props();

    let isOpen = $state(false);
</script>

<div class="flex w-full flex-col">
    <div
        class="border-border flex w-full flex-wrap items-center gap-x-2
            border-b"
    >
        <button
            class="hover:text-muted-foreground flex min-w-1/3 flex-1
                cursor-pointer items-center gap-2 py-3 text-left"
            onclick={() => (isOpen = !isOpen)}
            aria-expanded={isOpen}
        >
            <span class="min-w-0 truncate" title={directory.path}>
                {directory.name}
            </span>
            <ChevronRight
                class={cn(
                    "h-4 w-4 shrink-0 transition-transform",
                    isOpen && "rotate-90"
                )}
            />
        </button>

        {@render details(directory)}
    </div>

    {#if isOpen}
        <div class="pl-6">
            <FileTree {directory} {getKey} {entry} {details} />
        </div>
    {/if}
</div>
