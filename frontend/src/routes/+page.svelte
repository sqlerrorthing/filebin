<script lang="ts">
    import logo from "$lib/assets/favicon.ico";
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

    const limits = $derived(limitsStore.data);
    const folderId = $derived(activeFolder.id?.value);
</script>

<div class="flex w-full flex-col items-center gap-5 text-center">
    <img src={logo} class="h-36 w-36 object-contain" alt="Filebin" />

    <div class="flex flex-col gap-2">
        <h1 class="text-3xl font-bold tracking-tight text-balance sm:text-4xl">
            {m["home.title"]()}
        </h1>
        <p class="text-muted-foreground text-balance">
            {m["home.subtitle"]()}
        </p>
    </div>

    {#if folderId && activeFolder.key && activeFolder.decrypted}
        {#await exportKey(activeFolder.key) then key}
            <a
                href={`${localizeHref(`/${folderId}`)}#${key}`}
                class="hover:text-muted-foreground underline underline-offset-4"
            >
                {m["folders.back"]({ name: activeFolder.decrypted.name })}
            </a>
        {/await}
        <UploadSummary
            uploads={uploadStore.items.filter((i) => i.folderId === folderId)}
        />
    {/if}

    <Upload newFolder />

    <div
        class="text-muted-foreground flex max-w-md flex-col gap-3 text-sm
            text-pretty"
    >
        <p>
            {m["home.limits"]({
                fileSize: limits ? formatBytes(limits.maxFileSize) : "...",
                files: limits?.maxFilesPerFolder ?? "...",
                folderSize: limits ? formatBytes(limits.maxFolderSize) : "...",
            })}
        </p>
        <p>{m["home.encryption"]()}</p>
    </div>

    <JoinShare />
</div>
