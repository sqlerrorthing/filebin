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

    /** Characters that are not used in codes, but look like the ones that are. */
    const LOOKALIKES: Record<string, string> = {
        ...{ O: "0", I: "1", L: "1", B: "8" },
        ...{ А: "A", В: "8", Е: "E", З: "3", К: "K", М: "M", Н: "H" },
        ...{ О: "0", Р: "P", С: "C", Т: "T", У: "Y", Х: "X" },
    };

    /** Codes use only digits and letters that exist in both keyboard layouts. */
    function normalize(text: string): string {
        return Array.from(text.toUpperCase(), (c) => LOOKALIKES[c] ?? c)
            .filter((c) => /[0-9ACEHKMPTXY]/.test(c))
            .join("")
            .slice(0, length);
    }

    function handleInput(event: Event) {
        // No maxlength, because it would cut a pasted "K7M 4XP"
        const value = normalize(input.value);
        // Changing the text that a keyboard is composing makes it repeat letters
        if (!(event as InputEvent).isComposing) input.value = value;
        if (value === code) return;

        code = value;
        onInput();
        if (code.length === length) onComplete(code);
    }

    function moveCaretToEnd() {
        input.setSelectionRange(input.value.length, input.value.length);
    }
</script>

<!-- One field instead of a field per character: Android keyboards insert a copied
     code as typed text, and it must not be cut to its first character -->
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
        autocomplete="off"
        autocapitalize="characters"
        autocorrect="off"
        spellcheck="false"
        aria-label={label}
        class="absolute inset-0 h-full w-full cursor-text text-base opacity-0"
        oninput={handleInput}
        onclick={moveCaretToEnd}
        onfocus={() => (isFocused = true)}
        onblur={() => (isFocused = false)}
    />
</div>
