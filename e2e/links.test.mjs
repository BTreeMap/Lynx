// What people do with links: make one, hand it out, change where it leads, switch it off, find it again.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { SHORT, SITE, lynx } from "./app.mjs";
import { path, until } from "./world.mjs";

test("a link on a poster", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.sees("No links yet");
  assert.equal(await ann.creates(`${SITE}/talk?year=2026`, "talk"), "talk");
  assert.equal(await ann.copies(() => ann.press("Copy")), `${SHORT}/talk`);
  await ann.lists([["talk", `${SITE}/talk?year=2026`]]);
  assert.equal(await ann.copies(() => ann.press("Copy talk")), `${SHORT}/talk`);

  // visitor with a browser ends where link leads
  const visitor = await w.person();
  const follows = async () => {
    await visitor.page.goto(`${SHORT}/talk`);
    return visitor.page.url();
  };
  assert.equal(await follows(), `${SITE}/talk?year=2026`);

  // name is there at once, before server has said a word
  const pressed = performance.now();
  w.lag = 3000;
  await ann.link(/^talk\s/).click();
  await ann.page.getByRole("heading", { name: "talk", level: 1 }).waitFor();
  assert.ok(performance.now() - pressed < w.lag);
  w.lag = 0;
  await ann.link("Back").click();
  // talk moves, poster stays
  await ann.choose("talk", "Edit");
  await until(async () => assert.equal(await ann.field("Destination").inputValue(), `${SITE}/talk?year=2026`) ?? true);
  await ann.edits(`${SITE}/slides`);
  await ann.button("Save").waitFor({ state: "detached" });
  assert.equal(await follows(), `${SITE}/slides`);
  await ann.remembers([[`${SITE}/slides`, true], [`${SITE}/talk?year=2026`, false]]);
  await ann.press(`Restore ${SITE}/talk?year=2026`);
  // same destination: nothing to restore
  await ann.remembers([[`${SITE}/talk?year=2026`, true], [`${SITE}/slides`, false], [`${SITE}/talk?year=2026`, true]]);
  assert.equal(await follows(), `${SITE}/talk?year=2026`);

  // only an admin switches it off
  await ann.button("More").click();
  assert.deepEqual(await ann.items(), ["Open destination"]);
  await ann.page.keyboard.press("Escape");
  const root = await w.person("root");
  await root.open();
  await root.choose("talk", "Deactivate");
  await root.sees("The link stops working.");
  await root.press("Cancel");
  assert.equal(await follows(), `${SITE}/talk?year=2026`);
  await root.choose("talk", "Deactivate");
  await root.press("Deactivate");
  await root.lists([["talk", "Inactive"]]);
  await visitor.page.goto(`${SHORT}/talk`);
  await visitor.sees("This link is no longer active.");
  await ann.open();
  await ann.lists([["talk", "Inactive"]]);
  await root.choose("talk", "Reactivate");
  await root.lists([["talk", `${SITE}/talk?year=2026`]]);
  assert.equal(await follows(), `${SITE}/talk?year=2026`);

  // clicks: each visitor above, and judge's own visits
  await w.judge.clicksAreIn();
  await ann.open();
  await until(async () => assert.equal(Number((await ann.rows())[0][2]), w.judge.clicks("talk")) ?? true);
}));

/** What someone may type as a code. Each has to lead a browser to its own destination once it was copied from page. */
const CODES = [
  "Talk", "talk", "a b", "a/b", "a?b=c", "a#b", "100%", "%2F", "a+b", "...", "a/..b", "//example.com", "\u00e9t\u00e9", "\u65e5\u672c\u8a9e", "\ud83e\udd8a", "'\"<b>&amp;", "a\\b", "@", ".a", "~", "-", "x".repeat(64), "\u5b57".repeat(64),
];

test("codes and destinations of all kinds", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann"), visitor = await w.person();
  await ann.open();
  for (const [i, code] of CODES.entries()) {
    await ann.create(`${SITE}/${i}`, code);
    await ann.button("New link").waitFor();
    const short = await ann.copies(() => ann.press("Copy"));
    await visitor.page.goto(short);
    assert.equal(visitor.page.url(), `${SITE}/${i}`, `${code} as ${short}`);
  }
  await ann.lists(CODES.toReversed());
  // each has a page of its own, also after a reload
  for (const [i, code] of CODES.entries()) {
    await ann.page.locator("li.row a.what").nth(CODES.length - 1 - i).click();
    await ann.page.reload();
    await ann.rests();
    assert.equal(await ann.page.getByRole("heading", { level: 1 }).innerText(), code);
    await ann.link("Back").click();
  }

  for (const [typed, sent] of [
    ["www.example.com", "https://www.example.com/"], ["example.com:8080/a?b#c", "https://example.com:8080/a?b#c"], [" https://example.com/caf\u00e9 \n", "https://example.com/caf%C3%A9"],
    ["https://b\u00fccher.example/", "https://xn--bcher-kva.example/"], ["mailto:ann@example.org", "mailto:ann@example.org"], ["HTTP://EXAMPLE.com", "http://example.com/"],
    [`https://example.com/${"x".repeat(16_000)}`, `https://example.com/${"x".repeat(16_000)}`],
  ]) {
    const code = await ann.creates(typed);
    assert.match(code, /^[A-Za-z\d]{3}$/);
    assert.equal((await w.judge.visit(code)).location, sent);
  }
}));

test("what a person gets wrong", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann"), joe = await w.person("joe");
  await joe.open();
  await joe.creates(`${SITE}/joe`, "taken");
  await ann.open();
  w.judge.expect("409 POST /api/urls", "400 POST /api/urls", "400 PATCH /api/urls/");
  // cause stands over field that has it, whatever was typed stays, and next key takes cause away
  const refuses = async (destination, code, why, name = "Destination") => {
    await ann.create(destination, code);
    await ann.sees(why);
    assert.deepEqual(await ann.wrong(), [name]);
    assert.deepEqual([await ann.field("Destination").inputValue(), await ann.field("Short code").inputValue()], [destination, code]);
    await ann.field(name).press("End");
    await ann.field(name).press("x");
    await ann.page.getByText(why).waitFor({ state: "detached" });
    assert.deepEqual(await ann.wrong(), []);
  };
  await refuses(`${SITE}/ann`, "taken", "Already taken", "Short code");
  await refuses("hello", "mine", "Not a valid URL");
  await refuses("https://", "mine", "Not a valid URL");
  await refuses(`${SITE}/ann`, "x".repeat(65), "1 character too long", "Short code");
  await refuses(`https://example.com/${"x".repeat(17_000)}`, "mine", "636 characters too long");
  // browser would ask for another address
  for (const code of ["..", "a/../b"]) await refuses(`${SITE}/ann`, code, "Not a usable short code", "Short code");
  await ann.create(`${SITE}/ann`, "mine");
  await ann.button("New link").waitFor();
  await ann.lists(["mine"]);

  // nothing to send
  await ann.press("New link");
  await ann.press("Create");
  assert.equal(await ann.page.evaluate(() => document.activeElement.ariaLabel), "Destination");

  await ann.choose("mine", "Edit");
  await ann.edits("nowhere");
  await ann.sees("Not a valid URL");
  await ann.field("Destination").press("Escape");
  await ann.button("Save").waitFor({ state: "detached" });
  // saved as it was: no change, no history
  await ann.press("Edit");
  await ann.press("Save");
  await ann.button("Save").waitFor({ state: "detached" });
  await ann.remembers([[`${SITE}/ann`, true]]);
}));

test("a long list", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  const codes = Array.from({ length: 130 }, (_, i) => `link-${i}`);
  for (const code of codes) await ann.asks("POST", "/api/urls", { url: `${SITE}/${code}`, custom_code: code });
  await ann.open();
  const showsMore = async (rows) => {
    await ann.press("Show more");
    await until(async () => (await ann.rows()).length === rows);
  };
  await showsMore(100);
  // goes on where it was, though server was updated meanwhile
  await w.kill("SIGTERM");
  await w.boot();
  await showsMore(130);
  await ann.lists(codes.toReversed());

  // back to where one was in the list, by either Back. Page between is long, too, and starts at its top.
  for (let i = 0; i < 30; i++) await ann.asks("PATCH", `/api/urls/${Buffer.from("link-20").toString("base64url")}`, { url: `${SITE}/${i}` });
  await ann.open();
  await showsMore(100);
  await showsMore(130);
  const place = () => ann.page.evaluate(() => scrollY);
  for (const back of [() => ann.page.goBack(), () => ann.link("Back").click()]) {
    await ann.link(/^link-20\s/).scrollIntoViewIfNeeded();
    const before = await place();
    assert.ok(before > 1000);
    await ann.link(/^link-20\s/).click();
    await ann.page.getByRole("heading", { name: "link-20" }).waitFor();
    assert.equal(await place(), 0);
    await back();
    await ann.lists(codes.toReversed());
    await until(async () => assert.equal(await place(), before) ?? true);
  }
  // letters of a search are no steps, and with a key the arrow opens a tab, as links do
  await ann.link(/^link-20\s/).click();
  await ann.goesHome();
  await ann.press("Search");
  await ann.page.getByRole("searchbox").pressSequentially("link-1", { delay: 30 });
  await until(() => ann.page.url().endsWith("?q=link-1"));
  await ann.page.getByRole("searchbox").fill("x".repeat(300));
  await ann.sees("44 characters too long");
  await ann.page.goBack();
  await ann.page.getByRole("heading", { name: "link-20" }).waitFor();
  const [beside] = await Promise.all([ann.page.context().waitForEvent("page"), ann.link("Back").click({ modifiers: ["Control"] })]);
  await beside.close();
  await ann.page.getByRole("heading", { name: "link-20" }).waitFor();
  await ann.open();
  // another list starts at its top, though it is as long
  const root = await w.person("root");
  await root.open();
  await root.choose("link-85", "All by this user");
  await until(() => root.page.url().includes("by="));
  await until(async () => (await root.page.evaluate(() => scrollY)) === 0, "top of list");

  await ann.press("Search");
  await ann.page.getByRole("searchbox").fill("LINK-12");
  await ann.lists(["link-129", "link-128", "link-127", "link-126", "link-125", "link-124", "link-123", "link-122", "link-121", "link-120", "link-12"]);
  await ann.page.reload();
  await until(async () => (await ann.rows()).length === 11);
  assert.equal(await ann.page.getByRole("searchbox").inputValue(), "LINK-12");
  await ann.page.getByRole("searchbox").fill("nothing like it");
  await ann.sees("Nothing found");
  // closed is not hidden: all are back
  await ann.press("Search");
  await until(async () => (await ann.rows()).length === 50);

  const file = ann.page.waitForEvent("download");
  await ann.press("Export all links");
  const saved = JSON.parse(readFileSync(await (await file).path()));
  assert.deepEqual(saved.map((link) => [link.short_code, link.original_url]), codes.toReversed().map((code) => [code, `${SITE}/${code === "link-20" ? 29 : code}`]));

  // without a fixed secret, places in lists end with the server
  w.judge.expect("LYNX_SERVER_SECRET is not set", "400 GET /api/urls?");
  await ann.open();
  await w.kill("SIGTERM");
  await w.boot({ LYNX_SERVER_SECRET: undefined });
  await ann.press("Show more");
  await ann.sees("Could not load. Try again");
  await ann.page.reload();
  await showsMore(100);
}));
