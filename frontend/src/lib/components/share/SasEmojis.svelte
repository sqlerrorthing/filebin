<script lang="ts">
    let { emojis }: { emojis: string[] } = $props();
</script>

<div class="flex justify-center gap-3 sm:gap-4">
    {#each emojis as emoji}
        <span class="text-4xl select-none">{emoji}</span>
    {/each}
</div>
