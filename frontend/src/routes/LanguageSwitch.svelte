<script lang="ts">
    import { setLocale, getLocale, locales } from "$lib/paraglide/runtime";
    import { cn } from "$lib/utils";
    import * as m from "$lib/paraglide/messages";

    const currentLocale = getLocale();
</script>

<div class="flex items-center">
    {#each locales as l}
        <button
            class={cn(
                "hover:text-foreground cursor-pointer px-2 py-2 uppercase",
                currentLocale === l && "text-foreground font-semibold"
            )}
            aria-pressed={currentLocale === l}
            onclick={() => setLocale(l)}
            title={`${m[`languages.${l}`]({}, { locale: l })} (${m[`languages.${l}`]()})`}
        >
            {l}
        </button>
    {/each}
</div>
