// Same string, same colours, in every app. Number 0 to 7; kit.css makes it colour.
export const TONES = 8;

const utf8 = new TextEncoder();

// FNV-1a over UTF-8, then MurmurHash3 finalizer: one letter apart, far apart. Not for security.
export function hash(text: string): number {
    let h = 0x811c9dc5;
    for (const byte of utf8.encode(text)) h = Math.imul(h ^ byte, 0x01000193);
    h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
    h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
    return (h ^ (h >>> 16)) >>> 0;
}

// First `count` tones of string's own order of eight. No repeats. Shorter answer starts longer one.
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
