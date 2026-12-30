// Clicks, from visitor to chart.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, WITH_PLACES, lynx } from "./app.mjs";
import { path, until } from "./world.mjs";

const VISITS = { "81.2.69.142": 5, "89.160.20.112": 3, "2001:218::1": 2, "1.128.0.1": 1 };

test("where clicks come from", (t) => path(t, lynx({ env: WITH_PLACES }), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.creates(`${SITE}/talk`, "talk");
  await w.judge.rest();
  for (const [ip, times] of Object.entries(VISITS)) for (let i = 0; i < times; i++) await w.judge.visit("talk", { from: { "cf-connecting-ip": ip } });
  const browser = await w.person();
  await browser.page.goto("http://go.example.com/talk");
  await w.judge.clicksAreIn();
  // judge's own look after creation, and browser: from an address that nobody knows
  const all = w.judge.clicks("talk"), unknown = all - 11;

  const look = async () => {
    await ann.open("/url/dGFsaw");
    await ann.page.getByRole("img", { name: new RegExp(`Clicks per day.*: ${all}$`) }).waitFor();
    assert.equal(await ann.page.locator(".number").innerText(), String(all));
    await ann.counts("Country", { "United Kingdom": 5, Sweden: 3, Japan: 2, Unknown: unknown + 1 });
    await ann.counts("City", { "London, England, United Kingdom": 5, "Link\u00f6ping, \u00d6sterg\u00f6tland County, Sweden": 3, "Unknown, Japan": 2, Unknown: unknown + 1 });
    await ann.counts("Network", { AS29518: 3, AS1221: 1, Unknown: unknown + 7 });
    await until(async () => assert.equal((await ann.bars("Recent")).reduce((sum, [, count]) => sum + count, 0), all) ?? true);
  };
  await look();
  await w.kill("SIGTERM");
  await w.boot();
  await look();
  // number of list stands there until chart is read, and nothing counts down
  await ann.open();
  w.lag = 1000;
  await ann.link(/^talk/).click();
  assert.equal(await ann.page.locator(".number").innerText(), String(all));
  assert.equal(await ann.page.locator("[aria-busy=true] .chart").count(), 1);
  w.lag = 0;
  await ann.rests();
}));

test("a chart in the days of whoever looks", (t) => path(t, lynx({ env: WITH_PLACES }), async (w) => {
  const ann = await w.person("ann"), joe = await w.person("ann", { timezoneId: "Asia/Tokyo" });
  await ann.open();
  await ann.creates(`${SITE}/talk`, "talk");
  await w.judge.rest();
  await w.kill("SIGTERM");
  // Three days ago at 03:00 UTC: day before in Toronto, same day in Tokyo.
  const noon = Math.floor(Date.now() / 86_400_000) * 86_400 - 3 * 86_400, at = noon + 3 * 3600;
  w.psql(`UPDATE urls SET created_at = ${at - 86_400}, clicks = clicks + 40; INSERT INTO visits VALUES ('talk', ${at}, 'CA', NULL, NULL, NULL, 4, 40)`);
  w.judge.learn();
  await w.boot();
  for (const [person, zone] of [[ann, "America/Toronto"], [joe, "Asia/Tokyo"]]) {
    await person.open("/url/dGFsaw");
    const day = new Intl.DateTimeFormat("en-CA", { month: "short", day: "numeric", timeZone: zone }).format(at * 1000);
    await person.page.getByRole("img", { name: `Clicks per day, most on ${day}: 40` }).waitFor();
  }
}));

test("clicks without a place", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.creates(`${SITE}/talk`, "talk");
  await w.judge.rest();
  await w.judge.clicksAreIn();
  await ann.open("/url/dGFsaw");
  await until(async () => assert.equal(await ann.page.locator(".number").innerText(), String(w.judge.clicks("talk"))) ?? true);
  await ann.sees("Not recorded");
}));

test("links of an earlier release", (t) => path(t, lynx({ env: WITH_PLACES, database: "tests/upgrade/before_migrations.sql" }), async (w) => {
  w.provider.knows("you", { sub: "53810659-6c0e-4b7d-9a52-1f83d6e0c4b7" });
  const you = await w.person("you");
  await you.open();
  await you.lists([
    ["off", "Inactive"], ["caf\u00e9 / 50%", "example.com/cafe"], ["Docs", "example.com/Docs/Upper"], ["docs", "example.com/docs/3"],
  ]);
  assert.equal((await w.judge.visit("caf\u00e9 / 50%")).location, "https://example.com/cafe");
  assert.equal((await w.judge.visit("off")).status, 410);
  await you.open("/url/ZG9jcw");
  await you.remembers([["example.com/docs/3", true], ["example.com/docs/2", false], ["example.com/docs", false]]);
  await you.counts("Region", { "Ontario, Canada": 10, Unknown: 2 });
  await you.press("Restore example.com/docs");
  await until(async () => assert.deepEqual((await you.history())[0], ["example.com/docs", true]) ?? true);
  await you.open();
  assert.equal(await you.creates(`${SITE}/new`, "new"), "new");
  // rows below it move down
  await you.row("new").waitFor();
  await you.choose("off", "Reactivate");
  await until(async () => assert.equal((await you.rows())[1][1], "example.com/off") ?? true);
  // made lately, or long ago
  await you.press("Filter");
  await you.page.getByLabel("Created", { exact: true }).selectOption("Past week");
  await you.lists(["new"]);
  await you.page.reload();
  await you.lists(["new"]);
}));
