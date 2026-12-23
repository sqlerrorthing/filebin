<script lang="ts">
    import { cn } from "$lib/utils";

    let {
        percent,
        label,
        class: className,
    }: {
        percent: number;
        label: string;
        class?: string;
    } = $props();
</script>

<div
    class={cn("bg-muted h-1.5 w-full overflow-hidden", className)}
    role="progressbar"
    aria-label={label}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={percent}
>
    <div
        class="bg-primary h-full transition-[width] duration-200 ease-out"
        style:width="{percent}%"
    ></div>
</div>
