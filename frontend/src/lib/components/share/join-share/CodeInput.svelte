<script lang="ts">
    import { onMount } from "svelte";
    import { cn } from "$lib/utils";

    let {
        length,
        label,
        onComplete,
        onInput,
    }: {
        length: number;
        label: string;
        onComplete: (code: string) => void;
        onInput: () => void;
    } = $props();

    let input: HTMLInputElement;
    let code = $state("");
    let isFocused = $state(false);

    onMount(() => input.focus());

    function handleInput() {
        // No maxlength, because it would cut a pasted "123 456"
        const digits = input.value.replace(/\D/g, "").slice(0, length);
        input.value = digits;
        if (digits === code) return;

        code = digits;
        onInput();
        if (code.length === length) onComplete(code);
    }

    function moveCaretToEnd() {
        input.setSelectionRange(input.value.length, input.value.length);
    }
</script>

<!-- One field instead of a field per digit: Android keyboards insert a copied
     code as typed text, and it must not be cut to its first digit -->
<div
    class="relative mx-auto flex w-full max-w-sm justify-center gap-1.5
        sm:gap-2"
>
    {#each { length }, i}
        <span
            aria-hidden="true"
            class={cn(
                `border-muted-foreground bg-background text-foreground flex
                aspect-5/6 max-w-10 min-w-0 flex-1 items-center justify-center
                border font-mono text-[clamp(1rem,4vw,1.125rem)]`,
                i < code.length && "border-primary",
                isFocused &&
                    i === Math.min(code.length, length - 1) &&
                    "border-primary ring-primary ring-1"
            )}
        >
            {code[i] ?? ""}
        </span>
    {/each}
    <input
        bind:this={input}
        type="text"
        inputmode="numeric"
        autocomplete="one-time-code"
        aria-label={label}
        class="absolute inset-0 h-full w-full cursor-text text-base opacity-0"
        oninput={handleInput}
        onclick={moveCaretToEnd}
        onfocus={() => (isFocused = true)}
        onblur={() => (isFocused = false)}
    />
</div>
