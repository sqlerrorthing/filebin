import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
    return twMerge(clsx(inputs));
}

export function formatBytes(
    bytes: number | bigint,
    decimals: number = 2
): string {
    const numBytes = Number(bytes ?? 0);
    if (!(numBytes > 0)) return "0 Bytes";

    const k = 1024;
    const dm = decimals < 0 ? 0 : decimals;
    const i = Math.floor(Math.log(numBytes) / Math.log(k));

    const unit = i === 0 ? "Bytes" : `${"KMGTPEZY"[i - 1]}B`;

    return `${parseFloat((numBytes / Math.pow(k, i)).toFixed(dm))} ${unit}`;
}

/** Formats a duration as `m:ss`, or `h:mm:ss` from one hour. */
export function formatDuration(totalSeconds: number): string {
    const seconds = Math.max(0, Math.ceil(totalSeconds));
    const h = Math.floor(seconds / 3600);
    const m = Math.floor((seconds % 3600) / 60);
    const s = String(seconds % 60).padStart(2, "0");

    return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}
