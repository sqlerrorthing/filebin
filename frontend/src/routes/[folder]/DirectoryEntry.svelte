<script lang="ts" generics="T">
    import type { TreeDirectory } from "$lib/files/tree";
    import { cn } from "$lib/utils";
    import { ChevronRight, Folder, FolderOpen } from "@lucide/svelte";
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

    const Icon = $derived(isOpen ? FolderOpen : Folder);
</script>

<div class="flex w-full flex-col gap-1">
    <div class="flex w-full flex-wrap items-center gap-x-2">
        <button
            class="hover:text-muted-foreground flex min-w-1/3 flex-1
                cursor-pointer items-center gap-2 py-1 text-left"
            onclick={() => (isOpen = !isOpen)}
            aria-expanded={isOpen}
        >
            <Icon class="h-5 w-5 shrink-0" />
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
        <div class="border-muted ml-2 border-l pl-3">
            <FileTree {directory} {getKey} {entry} {details} />
        </div>
    {/if}
</div>
