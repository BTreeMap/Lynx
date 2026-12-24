import { assert, test } from "vitest";
import { again, ahead, amend, changed, extend, forgetAll, get, Look, retry, settle, type Source } from "./answers.ts";

function server() {
    const calls: { answer: (value: string) => Promise<void>; refuse: (why: string) => Promise<void>; signal: AbortSignal }[] = [];
    const source = (key: string, more: Partial<Source<string>> = {}): Source<string> => ({
        key,
        read: (signal) => new Promise((resolve, reject) => calls.push({ answer: (value) => (resolve(value), soon()), refuse: (why) => (reject(new Error(why)), soon()), signal })),
        ...more,
    });
    return { calls, source };
}
const soon = () => new Promise<void>((done) => setTimeout(done));

async function anHourLater(rest: () => Promise<void>) {
    const { now } = Date;
    Date.now = () => now() + 3_600_000;
    await rest().finally(() => (Date.now = now));
}

const screen = (source: Source<string>) => {
    const look = new Look(source);
    const shows = (tag: string, value?: string, error?: string, busy = false) => {
        const now = look.answer();
        assert.deepEqual([now.tag, now.value, now.error, now.tag === "failed" && now.busy], [tag, value, error, busy]);
    };
    return { close: look.open(() => {}), shows };
};

test("a screen joins what was read ahead, and the next one shows the answer at once", async () => {
    const { calls, source } = server();
    ahead(source("a"));
    const one = screen(source("a"));
    one.shows("waiting");
    await calls[0].answer("text");
    one.shows("fresh", "text");
    one.close();
    screen(source("a")).shows("fresh", "text");
    assert.equal(calls.length, 1);
});

test("an answer of an hour ago is shown while it is read again", async () => {
    const { calls, source } = server();
    ahead(source("b"));
    await calls[0].answer("before");
    await anHourLater(async () => {
        const s = screen(source("b"));
        s.shows("old", "before");
        await calls[1].answer("now");
        s.shows("fresh", "now");
    });
});

test("a screen on a slow line joins the read under way, however old", async () => {
    const { calls, source } = server();
    ahead(source("s"));
    await anHourLater(async () => {
        const s = screen(source("s"));
        await calls[0].answer("text");
        s.shows("fresh", "text");
        assert.equal(calls.length, 1);
    });
});

test("what was read ahead before a change is not taken for the answer after it", async () => {
    const { calls, source } = server();
    const s = screen(source("c"));
    await calls[0].answer("one");
    const done = again(source("c"));
    s.shows("old", "one");
    assert.equal(calls.length, 2);
    await calls[1].answer("two");
    assert.equal(await done, "two");
    s.shows("fresh", "two");
});

test("an answer on its way when somebody signs out reaches nobody", async () => {
    const { calls, source } = server();
    ahead(source("d"));
    forgetAll();
    await calls[0].answer("of the one before");
    screen(source("d")).shows("waiting");
});

test("a failure keeps what is shown, and a new screen tries again", async () => {
    const { calls, source } = server();
    const s = screen(source("e"));
    await calls[0].refuse("No connection");
    s.shows("failed", undefined, "No connection");
    s.close();
    const next = screen(source("e"));
    next.shows("waiting");
    await calls[1].answer("text");
    changed("e");
    await calls[2].refuse("No connection");
    next.shows("old", "text", "No connection");
});

test("a retry asks again for what failed, and the failure stays until the answer is here", async () => {
    const { calls, source } = server();
    const [lost, fine] = [screen(source("r:1")), screen(source("r:2"))];
    await calls[0].refuse("No connection");
    await calls[1].answer("text");
    screen(source("r:3")).close();
    lost.shows("failed", undefined, "No connection");
    retry();
    assert.equal(calls.length, 4);
    lost.shows("failed", undefined, "No connection", true);
    fine.shows("fresh", "text");
    await calls[3].refuse("Too many requests");
    lost.shows("failed", undefined, "Too many requests");
    retry();
    lost.shows("failed", undefined, "Too many requests", true);
    await calls[4].answer("text");
    lost.shows("fresh", "text");
});

test("leaving calls the read off, and a change of the same thing outlives an answer from before it", async () => {
    const { calls, source } = server();
    const s = screen(source("f:1"));
    await calls[0].answer("a");
    s.close();
    ahead({ ...source("f:2") });
    amend<string>("f", (v) => v + "!");
    assert.ok(calls[1].signal.aborted);
    await calls[1].answer("b");
    screen(source("f:1")).shows("fresh", "a!");
    screen(source("f:2")).shows("waiting");
    screen(source("g")).close();
    assert.ok(calls.at(-1)!.signal.aborted);
});

test("a settled answer needs no read, a lasting one is read once, and more of a value is no news", async () => {
    const { calls, source } = server();
    settle(source("h"), "a");
    extend(source("h"), (v) => v + "b");
    screen(source("h")).shows("fresh", "ab");
    const hash = source("i", { lasting: true });
    const text = get(hash);
    await calls[0].answer("text");
    await anHourLater(async () => assert.equal(await text, await get(hash)));
    assert.equal(calls.length, 1);
});

test("a hundred values are kept, and never one that is on screen", async () => {
    const { calls, source } = server();
    const s = screen(source("first"));
    await calls[0].answer("first");
    for (let i = 0; i < 300; i++) settle(source(`many:${i}`), "x");
    s.shows("fresh", "first");
    screen(source("first")).shows("fresh", "first");
    screen(source("many:299")).shows("fresh", "x");
    screen(source("many:0")).shows("waiting");
});
