<script lang="ts">
    import Upload from "$lib/components/upload/Upload.svelte";
    import JoinShare from "$lib/components/share/JoinShare.svelte";
    import { limitsStore } from "$lib/stores/limits.svelte";
    import * as m from "$lib/paraglide/messages";
    import { formatBytes } from "$lib/utils";
    import { activeFolder } from "$lib/stores/folder.svelte";
    import { uploadStore } from "$lib/stores/upload.svelte";
    import { localizeHref } from "$lib/paraglide/runtime";
    import { exportKey } from "$lib/crypt";
    import UploadSummary from "$lib/components/upload/UploadSummary.svelte";

    const folderId = $derived(activeFolder.id?.value);
</script>

<div
    class="mx-auto flex w-full max-w-md flex-col items-center justify-center
        gap-4"
>
    {#if folderId && activeFolder.key && activeFolder.decrypted}
        {#await exportKey(activeFolder.key) then key}
            <a
                href={`${localizeHref(`/${folderId}`)}#${key}`}
                class="hover:text-primary text-sm underline"
            >
                {m["folders.back"]({ name: activeFolder.decrypted.name })}
            </a>
        {/await}
        <UploadSummary
            uploads={uploadStore.items.filter((i) => i.folderId === folderId)}
        />
    {/if}
    <Upload newFolder />
    <span class="text-muted-foreground text-sm">
        {m["files.limit-info"]({
            limit: limitsStore.loading
                ? "..."
                : (formatBytes(limitsStore.data?.maxFileSize ?? 0) ?? "Error"),
        })}
    </span>
    <JoinShare />
</div>
