// Answer is as new as its question: may lack later changes. So one live question per value,
// change calls it off, other answers are ignored. Rules only compare times: times.test.ts walks every order.
export interface Times {
    readonly live: number; // question under way
    readonly told: number; // question behind value at hand
    readonly failed: number; // question that failed, until next one
    readonly changed: number; // last change that value at hand lacks
}

const NEVER = -Infinity;
export const BLANK: Times = { live: NEVER, told: NEVER, failed: NEVER, changed: NEVER };

export const ask = (t: Times, now: number): Times => ({ ...t, live: now, failed: NEVER });
export const hear = (t: Times, at: number): Times => (at === t.live ? { ...t, live: NEVER, told: at } : t);
export const fail = (t: Times, at: number): Times => (at === t.live ? { ...t, live: NEVER, failed: at } : t);

export const callOff = (t: Times): Times => ({ ...t, live: NEVER });

// Changed, value at hand lacks it.
export const change = (t: Times, now: number): Times => ({ ...t, live: NEVER, changed: now });

// Changed, value at hand too. Live answer may lack it.
export const amend = (t: Times, now: number): Times => (isLive(t) ? change(t, now) : t);

// Changed, server said new value.
export const settle = (t: Times, now: number): Times => ({ ...t, live: NEVER, told: now });

// Screen wants question sent after `since` and after last change.
const from = (t: Times, since: number) => Math.max(t.changed, since);
export const isKnown = (t: Times) => t.told > NEVER;
export const isLive = (t: Times) => t.live > NEVER;
export const isFresh = (t: Times, since: number) => t.told > from(t, since);
export const isFailed = (t: Times, since: number) => !isFresh(t, since) && t.failed > from(t, since);
export const isDue = (t: Times, since: number) => !isFresh(t, since) && !isFailed(t, since) && t.live <= from(t, since);
// Last question failed, whoever asks.
export const isLost = (t: Times) => t.failed > Math.max(t.told, t.changed);
