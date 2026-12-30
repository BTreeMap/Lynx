// Random use of Lynx. What people type: codes that others want too, addresses, and rubbish.
import assert from "node:assert/strict";
import { test } from "node:test";
import { PLACES, SITE, WITH_PLACES, lynx, saves } from "./app.mjs";
import { INCIDENTS, wander } from "./random.mjs";
import { path } from "./world.mjs";

const CODES = ["talk", "slides", "a/b", "caf\u00e9", "x?y#z", "100%"];
const PLACES_TO_GO = ["", "/1", "/2", "/3?q=\u00e4", "#top"].map((end) => SITE + end);
const RUBBISH = ["example.com", "mailto:ann@example.org", "nonsense", " ", "..", "x".repeat(300), "'; DROP TABLE urls; --"];
const words = (field) => [...(field === "Destination" ? PLACES_TO_GO : CODES), ...(field === "Destination" ? PLACES_TO_GO : CODES), ...RUBBISH];

const DEEDS = {
  async "makes a link"(tab, choose) {
    await tab.link("Lynx").click();
    await tab.create(choose.one(PLACES_TO_GO), choose.may(0.7) ? choose.one(CODES) : undefined);
    if (choose.may(0.5)) await tab.press("Copy");
  },
  async "opens a link"(tab, choose) {
    await tab.link("Lynx").click();
    const rows = tab.page.locator("li.row a.what");
    await rows.nth(choose.upTo(Math.min(8, await rows.count()))).click();
  },
  async "changes a link"(tab, choose) {
    await DEEDS["opens a link"](tab, choose);
    await tab.press("Edit");
    await tab.edits(choose.one(PLACES_TO_GO));
  },
  async "brings a destination back"(tab, choose) {
    await DEEDS["opens a link"](tab, choose);
    await tab.button(/^Restore/).last().click();
  },
  async "switches a link"(tab, choose) {
    await tab.link("Lynx").click();
    const menus = tab.button(/^More for/);
    await menus.nth(choose.upTo(Math.min(8, await menus.count()))).click();
    await tab.page.getByRole("menuitem", { name: /ctivate$/ }).click();
    if (await tab.button("Cancel").isVisible()) await tab.press("Deactivate");
  },
  async "searches"(tab, choose) {
    await tab.link("Lynx").click();
    if (!(await tab.page.getByRole("searchbox").isVisible())) await tab.press("Search");
    await tab.page.getByRole("searchbox").fill(choose.one([...CODES, "example", "/2"]));
  },
};

// Saves less often than judge forgives: else it could not tell an answer without the counts in memory.
test("random use", (t) => path(t, lynx({ env: { ...WITH_PLACES, ...saves(3) } }), async (w) => {
  w.judge.isRandom = true;
  w.judge.mayFail = true;
  w.judge.expect("Failed to", "Search failed", "failed to record a sign-in", "could not save counts", "redirect lookup failed", "error occurred while testing the connection");
  // each in a window of its own: tab in background is drawn once a second
  const tabs = [];
  for (const name of ["ann", "ann", "joe", "root", "root"]) tabs.push(await w.person(name));
  for (const tab of tabs) await tab.open();
  const visitors = async (choose) => {
    const code = choose.may(0.9) ? choose.one([...CODES, ...w.judge.links.keys()]) : `nobody-${choose.upTo(1000)}`;
    await w.judge.visit(code, { from: { "cf-connecting-ip": choose.one(Object.keys(PLACES)) }, method: choose.may(0.1) ? "HEAD" : "GET" });
  };
  const incidents = INCIDENTS(w, { loses: /^(POST|PATCH|PUT) / });
  await wander(w, { tabs, words, deeds: DEEDS, home: (tab) => tab.open(), beside: [visitors, visitors, visitors, visitors], incidents });
  // no page is opened anew: each still does what it is for
  for (const [i, tab] of tabs.entries()) {
    await tab.page.keyboard.press("Escape");
    // what was under way ends, and what failed is there once it is asked again, but for a search that is too long
    await tab.rests();
    const again = tab.button("Try again");
    if ((await again.count()) && !(await tab.page.getByText(/too long$/).count())) {
      await again.first().click();
      await tab.rests();
      assert.equal(await again.count(), 0);
    }
    await tab.goesHome();
    await tab.creates(`${SITE}/last`, `last-${i}`);
  }
  await w.judge.rest();
  for (const tab of tabs) await tab.agrees();
}, 15));
