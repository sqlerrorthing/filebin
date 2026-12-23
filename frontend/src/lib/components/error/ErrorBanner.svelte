<script lang="ts">
    import * as m from "$lib/paraglide/messages";

    let { error }: { error: string } = $props();
</script>

<div class="border-destructive w-full max-w-full border-2 p-1">
    <span class="text-destructive-foreground"
        >{m["common.errors.generic"]({ error })}</span
    >
</div>
