export const UNIT_SECONDS = {
    minutes: 60,
    hours: 60 * 60,
    days: 24 * 60 * 60,
} as const;

export type ExpirationUnit = keyof typeof UNIT_SECONDS;

/** Must match the limits of the server. */
export const MAX_DAYS = 365;
const MAX_SECONDS = MAX_DAYS * UNIT_SECONDS.days;

export const PRESETS = ["hour", "day", "week", "month", "year"] as const;

export type ExpirationPreset = (typeof PRESETS)[number];

const PRESET_SECONDS: Record<ExpirationPreset, number> = {
    hour: UNIT_SECONDS.hours,
    day: UNIT_SECONDS.days,
    week: 7 * UNIT_SECONDS.days,
    month: 30 * UNIT_SECONDS.days,
    year: MAX_SECONDS,
};

const STORAGE_KEY = "expiration";

/** How long new folders are kept. The browser remembers the last choice. */
class ExpirationStore {
    choice = $state<ExpirationPreset | "custom">("week");
    amount = $state<number | null>(14);
    unit = $state<ExpirationUnit>("days");

    /** The chosen lifetime, or null if the custom one is not allowed. */
    get seconds(): number | null {
        if (this.choice !== "custom") return PRESET_SECONDS[this.choice];

        const { amount } = this;
        if (amount === null || !Number.isInteger(amount) || amount < 1) {
            return null;
        }

        const seconds = amount * UNIT_SECONDS[this.unit];
        return seconds <= MAX_SECONDS ? seconds : null;
    }

    load() {
        try {
            const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}");

            if (saved.choice === "custom" || PRESETS.includes(saved.choice)) {
                this.choice = saved.choice;
            }
            if (Number.isInteger(saved.amount)) this.amount = saved.amount;
            if (Object.hasOwn(UNIT_SECONDS, saved.unit)) this.unit = saved.unit;
        } catch (e) {
            console.error("Failed to load the expiration:", e);
        }
    }

    save() {
        if (this.seconds === null) return;

        const { choice, amount, unit } = this;
        localStorage.setItem(
            STORAGE_KEY,
            JSON.stringify({ choice, amount, unit })
        );
    }
}

export const expirationStore = new ExpirationStore();
