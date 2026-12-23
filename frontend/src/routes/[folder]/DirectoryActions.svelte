<script lang="ts">
    import ConfirmButton from "$lib/components/ConfirmButton.svelte";
    import type { DecryptedFileView } from "$lib/files/download";
    import * as m from "$lib/paraglide/messages";
    import { formatBytes } from "$lib/utils";

    let {
        files,
        onDelete,
    }: {
        files: DecryptedFileView[];
        onDelete?: (file: DecryptedFileView) => Promise<void>;
    } = $props();

    let error = $state<string | null>(null);

    const bytes = $derived(
        files.reduce((sum, file) => sum + Number(file.size), 0)
    );

    async function deleteAll() {
        error = null;
        try {
            // The list shrinks while the files are being deleted.
            for (const file of [...files]) await onDelete?.(file);
        } catch (e) {
            error = m["files.delete-error"]({
                error: e instanceof Error ? e.message : String(e),
            });
        }
    }
</script>

<div class="ml-auto flex items-center gap-2">
    <span class="text-muted-foreground text-sm whitespace-nowrap">
        {m["files.directory-info"]({
            count: files.length,
            size: formatBytes(bytes, 1),
        })}
    </span>
    {#if onDelete}
        <ConfirmButton onConfirm={deleteAll} class="p-2" />
    {/if}
</div>
{#if error}
    <span class="text-destructive w-full text-sm">{error}</span>
{/if}
