<script lang="ts">
    import { onMount } from "svelte";
    import * as m from "$lib/paraglide/messages";
    import {
        expirationStore,
        MAX_DAYS,
        PRESETS,
        UNIT_SECONDS,
        type ExpirationUnit,
    } from "$lib/stores/expiration.svelte";

    const UNITS = Object.keys(UNIT_SECONDS) as ExpirationUnit[];

    const isInvalid = $derived(expirationStore.seconds === null);

    onMount(() => expirationStore.load());

    const save = () => expirationStore.save();
</script>

<div class="flex flex-col items-center gap-2">
    <label class="flex items-center gap-2">
        {m["expiration.label"]()}
        <select
            class="bg-background border-muted-foreground h-11 cursor-pointer
                border px-2"
            bind:value={expirationStore.choice}
            onchange={save}
        >
            {#each PRESETS as preset (preset)}
                <option value={preset}>
                    {m[`expiration.presets.${preset}`]()}
                </option>
            {/each}
            <option value="custom">{m["expiration.presets.custom"]()}</option>
        </select>
    </label>

    {#if expirationStore.choice === "custom"}
        <div class="flex gap-2">
            <input
                type="number"
                inputmode="numeric"
                min="1"
                step="1"
                class="bg-background border-muted-foreground h-11 w-24 border
                    px-2"
                class:border-destructive={isInvalid}
                aria-label={m["expiration.amount"]()}
                aria-invalid={isInvalid}
                bind:value={expirationStore.amount}
                oninput={save}
            />
            <select
                class="bg-background border-muted-foreground h-11 cursor-pointer
                    border px-2 text-sm"
                aria-label={m["expiration.unit"]()}
                bind:value={expirationStore.unit}
                onchange={save}
            >
                {#each UNITS as unit (unit)}
                    <option value={unit}>
                        {m[`expiration.units.${unit}`]()}
                    </option>
                {/each}
            </select>
        </div>
        <span
            class={[
                "text-sm",
                isInvalid ? "text-destructive" : "text-muted-foreground",
            ]}
        >
            {m["expiration.limit"]({ days: MAX_DAYS })}
        </span>
    {/if}
</div>
