import * as time from "./times.ts";

// Same key, same answer.
export interface Source<T> {
    readonly key: string;
    // Rejects with text for user.
    read(signal: AbortSignal): Promise<T>;
    // Keeps from old answer what new one leaves out, such as pages read since.
    join?(before: T, now: T): T;
    // Never changes, like text behind a hash.
    readonly lasting?: boolean;
}

// Old value is to look at, not to edit: form asks for `Fresh<T>`.
export type Fresh<T> = { readonly tag: "fresh"; readonly value: T; readonly error?: undefined };
export type Answer<T> =
    | { readonly tag: "waiting"; readonly value?: undefined; readonly error?: undefined }
    | { readonly tag: "old"; readonly value: T; readonly error?: string }
    | { readonly tag: "failed"; readonly value?: undefined; readonly error: string; readonly busy: boolean } // busy: asked again
    | Fresh<T>;

export const WAITING: Answer<never> = { tag: "waiting" };

// Values, in this tab's memory only.
const KEPT = 100;
// Asked this many ms before screen opens: still new. Reading ahead needs it.
const RECENT = 3000;

// Never same time twice.
let last = 0;
const now = () => (last = Math.max(Date.now(), last + 0.001));

// times.ts decides, this acts.
class Cell<T> {
    times = time.BLANK;
    value?: T;
    failure?: unknown;
    // Settles when live question ends, any way.
    ended: Promise<void> = Promise.resolve();
    readonly screens = new Set<() => void>();
    private call = new AbortController();

    ask(source: Source<T>) {
        const at = now();
        this.call.abort();
        this.call = new AbortController();
        this.times = time.ask(this.times, at);
        this.ended = source.read(this.call.signal).then(
            (value) => {
                const times = time.hear(this.times, at);
                if (times !== this.times) this.put(times, source.join && time.isKnown(this.times) ? source.join(this.value as T, value) : value);
            },
            (error: unknown) => {
                const times = time.fail(this.times, at);
                if (times === this.times) return;
                this.failure = error;
                this.put(times);
            },
        );
    }

    put(times: time.Times, value = this.value) {
        if (!time.isLive(times)) this.call.abort();
        this.times = times;
        this.value = value;
        for (const redraw of [...this.screens]) redraw();
    }

    // Live question counts, however old: asking again on slow line only adds wait.
    sinceNow({ lasting }: Source<T>) {
        if (lasting) return -Infinity;
        return Math.min(now() - RECENT, time.isLive(this.times) ? this.times.live - 1 : Infinity);
    }

    get idle() {
        return this.screens.size === 0 && !time.isLive(this.times);
    }
}

// Sign-out drops whole map: late answer lands where nobody looks.
let cells = new Map<string, Cell<unknown>>();

export function forgetAll(): void {
    cells = new Map();
}

function cellOf<T>(key: string): Cell<T> {
    const cell = cells.get(key) ?? new Cell();
    cells.delete(key);
    cells.set(key, cell);
    if (cells.size > KEPT) {
        for (const [key, { idle }] of cells) if (idle && cells.delete(key)) break;
    }
    return cell as Cell<T>;
}

// `links` means `links` and every `links:…`.
function each(name: string, how: (cell: Cell<unknown>) => void) {
    for (const [key, cell] of [...cells]) if (key === name || key.startsWith(`${name}:`)) how(cell);
}

// Read before screen asks.
export function ahead(...sources: readonly Source<unknown>[]): void {
    for (const source of sources) {
        const cell = cellOf(source.key);
        if (time.isDue(cell.times, cell.sinceNow(source))) cell.ask(source);
    }
}

// Joins read under way.
export async function get<T>(source: Source<T>): Promise<T> {
    const cell = cellOf<T>(source.key);
    const since = cell.sinceNow(source);
    if (time.isFailed(cell.times, since)) cell.ask(source);
    for (;;) {
        if (time.isFresh(cell.times, since)) return cell.value as T;
        if (time.isFailed(cell.times, since)) throw cell.failure;
        if (time.isDue(cell.times, since)) cell.ask(source);
        await cell.ended;
    }
}

// Server changed these. On screen: stay, and read again.
export function changed(name: string): void {
    each(name, (cell) => cell.put(time.change(cell.times, now())));
}

// Failed questions of open screens, once more.
export function retry(): void {
    for (const cell of [...cells.values()]) if (cell.screens.size > 0 && time.isLost(cell.times)) cell.put(time.change(cell.times, now()));
}

// Same for one, done when new answer here.
export function again<T>(source: Source<T>): Promise<T> {
    changed(source.key);
    return get(source);
}

// Server changed it, and said what it is now.
export function settle<T>(source: Source<T>, value: T): void {
    const cell = cellOf<T>(source.key);
    cell.put(time.settle(cell.times, now()), value);
}

// Server changed part of these. `how` does same here.
export function amend<T>(name: string, how: (value: T) => T): void {
    each(name, (cell) => cell.put(time.amend(cell.times, now()), time.isKnown(cell.times) ? how(cell.value as T) : undefined));
}

// Nothing changed on server. Answer grows, such as by next page.
export function extend<T>(source: Source<T>, how: (value: T) => T): void {
    const cell = cellOf<T>(source.key);
    if (time.isKnown(cell.times)) cell.put(cell.times, how(cell.value as T));
}

const isSame = (a: Partial<Record<string, unknown>>, b: Partial<Record<string, unknown>>) => ["tag", "value", "error", "busy"].every((part) => a[part] === b[part]);

// One screen showing one source.
export class Look<T> {
    readonly key: string;
    private readonly source: Source<T>;
    private readonly cell: Cell<T>;
    private readonly since: number;
    private seen: Answer<T> = WAITING;

    constructor(source: Source<T>) {
        this.key = source.key;
        this.source = source;
        this.cell = cellOf(source.key);
        this.since = this.cell.sinceNow(source);
    }

    // Opening retries old failure. Open screen shows it.
    readonly open = (redraw: () => void) => {
        const { cell, source, since } = this;
        const tell = () => {
            if (time.isDue(cell.times, since)) cell.ask(source);
            redraw();
        };
        cell.screens.add(tell);
        if (time.isDue(cell.times, since) || time.isFailed(cell.times, since)) cell.ask(source);
        return () => {
            cell.screens.delete(tell);
            if (cell.screens.size === 0) cell.put(time.callOff(cell.times));
        };
    };

    // Same object until something changes.
    readonly answer = (): Answer<T> => {
        const { cell, since, seen } = this;
        const { times } = cell;
        const value = cell.value as T;
        const error = time.isFailed(times, since) ? (cell.failure as Error).message : undefined;
        let next: Answer<T> = WAITING;
        if (time.isFresh(times, since)) next = { tag: "fresh", value };
        else if (time.isKnown(times)) next = { tag: "old", value, error };
        else if (error !== undefined) next = { tag: "failed", error, busy: false };
        // asked again: stays until answer is here
        else if (seen.tag === "failed") next = { ...seen, busy: true };
        if (!isSame(next, seen)) this.seen = next;
        return this.seen;
    };
}
