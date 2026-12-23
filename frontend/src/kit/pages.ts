// List read page by page. `next`: way to following page, null at end.
export interface Pages<T> {
    readonly items: readonly T[];
    readonly next: string | null;
}

// One more page. Fits only if list still ends where page was asked for.
export function append<T>(list: Pages<T>, at: string, page: Pages<T>, id: (item: T) => string): Pages<T> {
    if (list.next !== at) return list;
    const here = new Set(list.items.map(id));
    return { items: [...list.items, ...page.items.filter((item) => !here.has(id(item)))], next: page.next };
}

// First page read again, older pages kept: long list stays long, reader keeps place.
// No overlap: news may hide between, so only new page is true.
export function renew<T>(list: Pages<T>, first: Pages<T>, id: (item: T) => string): Pages<T> {
    const last = first.items.at(-1);
    if (first.next === null || last === undefined) return first;
    const meet = list.items.findIndex((item) => id(item) === id(last));
    const now = new Set(first.items.map(id));
    const rest = meet < 0 ? [] : list.items.slice(meet + 1).filter((item) => !now.has(id(item)));
    return rest.length ? { items: [...first.items, ...rest], next: list.next } : first;
}
