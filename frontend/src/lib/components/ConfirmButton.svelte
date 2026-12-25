<script lang="ts">
    import { Check, LoaderCircle, Trash } from "@lucide/svelte";
    import { onDestroy } from "svelte";
    import * as m from "$lib/paraglide/messages";
    import { cn } from "$lib/utils";

    /** Ignores the second half of an accidental double tap. */
    const ARM_DELAY_MS = 500;
    const RESET_DELAY_MS = 3_000;

    let {
        onConfirm,
        label,
        class: className,
    }: {
        onConfirm: () => Promise<void>;
        /** Shown next to the icon until the first click. */
        label?: string;
        class?: string;
    } = $props();

    let step = $state<"idle" | "arming" | "armed" | "running">("idle");
    let armTimer: ReturnType<typeof setTimeout>;
    let resetTimer: ReturnType<typeof setTimeout>;

    onDestroy(clearTimers);

    function clearTimers() {
        clearTimeout(armTimer);
        clearTimeout(resetTimer);
    }

    async function handleClick() {
        if (step === "idle") {
            step = "arming";
            armTimer = setTimeout(() => (step = "armed"), ARM_DELAY_MS);
            resetTimer = setTimeout(() => (step = "idle"), RESET_DELAY_MS);
        } else if (step === "armed") {
            clearTimers();
            step = "running";
            try {
                await onConfirm();
            } finally {
                step = "idle";
            }
        }
    }
</script>

<button
    class={cn(
        "hover:bg-muted flex cursor-pointer items-center gap-2",
        className,
        step === "arming" && "bg-muted text-muted-foreground",
        step === "armed" &&
            "bg-destructive text-primary-foreground hover:bg-destructive"
    )}
    onclick={handleClick}
    disabled={step === "running"}
    title={m["common.actions.delete"]()}
>
    {#if step === "running"}
        <LoaderCircle class="h-4 w-4 animate-spin" />
    {:else if step === "idle"}
        <Trash class="h-4 w-4" />
        {#if label}<span class="text-sm/4">{label}</span>{/if}
    {:else}
        <Check class="h-4 w-4" />
        <span class="text-sm/4">{m["common.actions.confirm"]()}</span>
    {/if}
</button>
