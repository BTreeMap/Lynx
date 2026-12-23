import { assert, test } from "vitest";
import { append, renew, type Pages } from "./pages.ts";

const SIZE = 2;
const id = (x: string) => x;
// Answer of server with these items.
const read = (all: string, after: string | null): Pages<string> => {
    const from = after === null ? 0 : all.indexOf(after) + 1;
    const items = [...all.slice(from, from + SIZE)];
    return { items, next: from + SIZE < all.length ? items[SIZE - 1] : null };
};
const upTo = (all: string, pages: number) => {
    let list = read(all, null);
    for (let i = 1; i < pages && list.next; i++) list = append(list, list.next, read(all, list.next), id);
    return list;
};

// Every list up to six items, and every list one add, remove or move to top away.
function* pairs() {
    for (let n = 0; n <= 6; n++) {
        const all = "abcdef".slice(0, n);
        yield [all, all];
        yield [all, `x${all}`];
        for (const item of all) {
            yield [all, all.replace(item, "")];
            yield [all, item + all.replace(item, "")];
        }
    }
}

test("pages add up to the whole list", () => {
    for (const [all] of pairs()) assert.deepEqual(upTo(all, 9), { items: [...all], next: null });
});

test("a list renewed begins as the server says, repeats nothing, and goes on from where it ends", () => {
    for (const [before, now] of pairs()) {
        for (let n = 1; n <= 4; n++) {
            const first = read(now, null);
            const list = renew(upTo(before, n), first, id);
            assert.deepEqual(list.items.slice(0, first.items.length), first.items);
            assert.equal(new Set(list.items).size, list.items.length);
            if (before === now) assert.deepEqual(list, upTo(before, n), "nothing new, so nothing changes");
            // On server, not in list: must come with later pages.
            let rest = list;
            while (rest.next) rest = append(rest, rest.next, read(now.includes(rest.next) ? now : before, rest.next), id);
            for (const item of now) assert.ok(rest.items.includes(item), `${before} to ${now}: ${item} is missing`);
        }
    }
});

test("a page that was asked for by another list is left out", () => {
    const list = upTo("abcdef", 2);
    assert.equal(append(list, "b", read("abcdef", "b"), id), list);
});
