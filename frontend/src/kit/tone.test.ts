import { assert, test } from "vitest";
import cases from "./tone-cases.json" with { type: "json" };
import { hash, tone, tones, TONES } from "./tone.ts";

test("fixed answers: the same string has the same tones in every app", () => {
    assert.deepEqual(cases.map(([s]) => [s, hash(s as string), tones(s as string, 4)]), cases);
});

test("one tone is the start of many, and none repeats", () => {
    for (let i = 0; i < 10_000; i++) {
        const all = tones(`user-${i}`, TONES);
        assert.equal(new Set(all).size, TONES);
        assert.equal(all[0], tone(`user-${i}`));
        assert.deepEqual(tones(`user-${i}`, 3), all.slice(0, 3));
    }
});

// Pearson's test, 80,000 strings. Fair hash fails once in 1,000. This run is always the same.
test("every tone and every ordered pair is equally likely", () => {
    const n = 80_000;
    for (const make of [String, (i: number) => `site-${i}.example`, (i: number) => `alias-${i.toString(36)}@duck.com`]) {
        const one = new Map<number, number>();
        const two = new Map<number, number>();
        for (let i = 0; i < n; i++) {
            const [a, b] = tones(make(i), 2);
            one.set(a, (one.get(a) ?? 0) + 1);
            two.set(a * TONES + b, (two.get(a * TONES + b) ?? 0) + 1);
        }
        const spread = (seen: Map<number, number>, cells: number) => {
            assert.equal(seen.size, cells);
            return [...seen.values()].reduce((sum, x) => sum + (x - n / cells) ** 2 / (n / cells), 0);
        };
        assert.ok(spread(one, 8) < 24.3, `${make(1)}: ${spread(one, 8)}`);
        assert.ok(spread(two, 56) < 93.2, `${make(1)}: ${spread(two, 56)}`);
    }
});
