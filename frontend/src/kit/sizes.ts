// How long text can be, as `length` counts it. One unit is 3 bytes at most and server takes four times as many: what fits here fits there.
export const SIZE = { name: 64, line: 256, note: 4096, link: 16_384, text: 2_097_152 } as const;

// What to say then. `maxLength` would cut pasted text and say nothing.
export function tooLong(what: string, text: string, most: number): string | undefined {
    const over = text.length - most;
    return over > 0 ? `${what} is ${over.toLocaleString("en")} ${over === 1 ? "character" : "characters"} too long.` : undefined;
}
