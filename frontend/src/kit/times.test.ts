import { assert, test } from "vitest";
import * as rules from "./times.ts";
import type { Times } from "./times.ts";

// Walks every state any run of events can reach. Rules only compare times,
// so state = ranks of its times: finite.
interface State {
    readonly t: Times;
    readonly sent: readonly number[]; // still answerable, called off too, up to three
    readonly since: number; // what open screen asks for, 0: none
    readonly last: number; // last change on server
    readonly lacks: boolean; // value at hand lacks a change
}

type Rules = typeof rules;

const NONE = -Infinity;
const timesOf = (s: State) => [...Object.values(s.t), ...s.sent, s.since, s.last].filter((x) => x > 0) as number[];

// Even numbers, same order: room between any two.
function ranked(s: State): State {
    const order = [...new Set(timesOf(s))].sort((a, b) => a - b);
    const rank = (x: number) => (x > 0 ? 2 * order.indexOf(x) + 2 : x);
    const { live, told, failed, changed } = s.t;
    const t = { live: rank(live), told: rank(told), failed: rank(failed), changed: rank(changed) };
    return { t, sent: s.sent.map(rank), since: rank(s.since), last: rank(s.last), lacks: s.lacks };
}

function check(r: Rules): number {
    const send = (s: State, now: number): State => ({ ...s, t: r.ask(s.t, now), sent: [...s.sent, now].slice(-3) });

    const redrawn = (s: State, now: number): State => {
        if (!s.since || !r.isDue(s.t, s.since)) return s;
        assert.ok(!r.isFresh(s.t, s.since), "a fresh value is not asked for again");
        return send(s, now + 2);
    };

    function* steps(s: State): Generator<[string, State]> {
        const now = Math.max(0, ...timesOf(s)) + 2;
        yield ["change", redrawn({ ...s, t: r.change(s.t, now), last: now, lacks: true }, now)];
        yield ["settle", redrawn({ ...s, t: r.settle(s.t, now), last: now, lacks: false }, now)];
        if (r.isKnown(s.t)) yield ["amend", redrawn({ ...s, t: r.amend(s.t, now), last: now }, now)];
        for (const at of s.sent) {
            const rest = { ...s, sent: s.sent.filter((x) => x !== at) };
            const heard = r.hear(s.t, at);
            yield ["answer", redrawn(heard === s.t ? rest : { ...rest, t: heard, lacks: s.last > at }, now)];
            const failed = r.fail(s.t, at);
            assert.ok(at === s.t.live || failed === s.t, "a question that was called off fails unheard");
            yield ["failure", redrawn({ ...rest, t: failed }, now)];
        }
        if (s.since) {
            if (r.isLost(s.t)) yield ["retry", redrawn({ ...s, t: r.change(s.t, now) }, now)];
            yield ["close", { ...s, since: 0, t: r.callOff(s.t) }];
            return;
        }
        // Screen asks since it opened, or a moment earlier.
        for (let since = 1; since <= now; since++) {
            const open = { ...s, since };
            yield ["open", r.isDue(s.t, since) || r.isFailed(s.t, since) ? send(open, now + 2) : open];
        }
        if (r.isDue(s.t, 1)) yield ["ahead", send(s, now)];
    }

    const holds = ({ t, since, lacks }: State) => {
        if (!since) return;
        const fresh = r.isFresh(t, since);
        const failed = r.isFailed(t, since);
        assert.ok(!(fresh && failed), "a screen shows one thing at a time");
        if (fresh) {
            assert.ok(!lacks, "a fresh value has every change");
            assert.ok(t.told > since, "a fresh value was asked for in time");
        } else if (failed) {
            assert.ok(r.isLost(t), "a retry asks again for every failure on screen");
        } else {
            assert.ok(t.live > since, "nobody waits for nothing");
            assert.ok(r.isFresh(r.hear(t, t.live), since), "the answer under way is the one that is wanted");
            assert.ok(r.isFailed(r.fail(t, t.live), since), "and if it fails, the screen says so");
        }
    };

    const seen = new Set<string>();
    const todo: [State, string][] = [];
    const visit = (s: State, way: string) => {
        const state = ranked(s);
        const key = JSON.stringify([...Object.values(state.t).map(String), state.sent, state.since, String(state.last), state.lacks]);
        if (!seen.has(key)) todo.push([state, way]);
        seen.add(key);
    };
    visit({ t: r.BLANK, sent: [], since: 0, last: NONE, lacks: false }, "");
    for (const [s, way] of todo) {
        try {
            holds(s);
            for (const [name, next] of steps(s)) visit(next, `${way} ${name}`);
        } catch (e) {
            throw new Error(`${(e as Error).message}, after:${way}`, { cause: e });
        }
    }
    return seen.size;
}

test("the rules hold in every state that can be reached", () => {
    assert.ok(check(rules) > 3000);
});

// Check that misses wrong rules proves nothing.
const broken: Record<string, Partial<Rules>> = {
    "takes any answer": { hear: (t, at) => ({ ...t, live: NONE, told: at }) },
    "takes any answer newer than the one at hand": { hear: (t, at) => (at > t.told ? { ...t, live: NONE, told: at } : t) },
    "takes any failure": { fail: (t, at) => ({ ...t, live: NONE, failed: at }) },
    "forgets to note a change": { change: (t) => ({ ...t, live: NONE }) },
    "amends a value while an answer is under way": { amend: (t) => t },
    "settles a change while an answer is under way": { settle: (t, now) => ({ ...t, told: now }) },
    "calls any value fresh": { isFresh: rules.isKnown },
    "shows a failure from before the screen opened": { isFailed: (t) => t.failed > NONE },
    "retries nothing": { isLost: () => false },
    "waits for an answer from before the screen opened": { isDue: (t, since) => !rules.isFresh(t, since) && !rules.isFailed(t, since) && t.live === NONE },
};
for (const [what, change] of Object.entries(broken)) {
    test(`the check notices a version that ${what}`, () => {
        assert.throws(() => check({ ...rules, ...change }), /after:/);
    });
}
