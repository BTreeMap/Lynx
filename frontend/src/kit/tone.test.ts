import { expect, it } from 'vitest';
import cases from './tone-cases.json';
import { hash, tone, tones, TONES } from './tone.ts';

it('gives a string the same tones as every other app', () => {
    expect(cases.map(([s]) => [s, hash(s as string), tones(s as string, 3)])).toEqual(cases);
});

it('starts many tones with the one, and repeats none', () => {
    for (let i = 0; i < 1000; i++) {
        const all = tones(`user-${i}`, TONES);
        expect(new Set(all).size).toBe(TONES);
        expect(all[0]).toBe(tone(`user-${i}`));
        expect(tones(`user-${i}`, 3)).toEqual(all.slice(0, 3));
    }
});
