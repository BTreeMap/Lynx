// UUID or hash: random, first eight tell apart. Anything else stays whole.
export const shortId = (id: string) => (/^([\da-f]{8}(-[\da-f]{4}){3}-[\da-f]{12}|[\w-]{40,})$/i.test(id) ? id.slice(0, 8) : id);

// Phrase, or one sentence alone: no full stop.
export const alone = (words: string) => (/^[^.]+\.$/.test(words) ? words.slice(0, -1) : words);

const THIS_YEAR = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const ANY_YEAR = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" });

// "Dec 17", or "Dec 17, 2025" in another year.
export function day(ms: number, now = Date.now()): string {
    const [date, today] = [new Date(ms), new Date(now)];
    return (date.getFullYear() === today.getFullYear() ? THIS_YEAR : ANY_YEAR).format(date);
}
