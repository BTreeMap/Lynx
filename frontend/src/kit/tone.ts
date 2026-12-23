// One colour rule for every app. A string always gets the same colours, in every app and both themes.
// The answer is a number from 0 to 7; tone.css turns it into a colour, so the theme stays in CSS.
export const TONES = 8;

const utf8 = new TextEncoder();

// FNV-1a over UTF-8, then MurmurHash3's finalizer, so that strings one letter apart land far apart.
// Not for security: anyone can find two strings with the same colours.
export function hash(text: string): number {
    let h = 0x811c9dc5;
    for (const byte of utf8.encode(text)) h = Math.imul(h ^ byte, 0x01000193);
    h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
    h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
    return (h ^ (h >>> 16)) >>> 0;
}

// The first `count` tones of the string's own order of all eight. They never repeat, and a shorter answer
// is the start of a longer one: a thing keeps its first colour wherever it is drawn with more.
export function tones(text: string, count: number): number[] {
    const left = Array.from({ length: TONES }, (_, i) => i);
    let h = hash(text);
    return Array.from({ length: Math.min(count, TONES) }, () => {
        const [tone] = left.splice(h % left.length, 1);
        h = Math.floor(h / (left.length + 1));
        return tone;
    });
}

export const tone = (text: string): number => hash(text) % TONES;
