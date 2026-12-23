<script lang="ts" generics="T">
    import type { TreeDirectory } from "$lib/files/tree";
    import type { Snippet } from "svelte";
    import DirectoryEntry from "./DirectoryEntry.svelte";

    let {
        directory,
        getKey,
        entry,
        details,
    }: {
        directory: TreeDirectory<T>;
        getKey: (file: T) => string;
        /** A row for one file. */
        entry: Snippet<[T]>;
        /** What to show next to the name of a nested directory. */
        details: Snippet<[TreeDirectory<T>]>;
    } = $props();
</script>

<div class="flex flex-col gap-1">
    {#each directory.directories as child (child.path)}
        <DirectoryEntry directory={child} {getKey} {entry} {details} />
    {/each}
    {#each directory.files as file (getKey(file))}
        {@render entry(file)}
    {/each}
</div>
