// The first eight characters of a UUID or a hash. They are random, so eight tell them apart.
// Anything else says something with every character, and stays whole.
export const shortId = (id: string) => (/^([\da-f]{8}(-[\da-f]{4}){3}-[\da-f]{12}|[\w-]{40,})$/i.test(id) ? id.slice(0, 8) : id);

const THIS_YEAR = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const ANY_YEAR = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" });

// "Dec 17" this year, "Dec 17, 2025" otherwise.
export function day(ms: number, now = Date.now()): string {
    const [date, today] = [new Date(ms), new Date(now)];
    return (date.getFullYear() === today.getFullYear() ? THIS_YEAR : ANY_YEAR).format(date);
}
