// Many at once: visitors while links change, and people who want the same thing.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, lynx, saves } from "./app.mjs";
import { path, until } from "./world.mjs";

test("visitors while links change", (t) => path(t, lynx({ env: saves(1) }), async (w) => {
  const codes = Array.from({ length: 6 }, (_, i) => `link-${i}`), at = (code) => `/api/urls/${Buffer.from(code).toString("base64url")}`;
  for (const code of codes) await w.asks("root", "POST", "/api/urls", { url: `${SITE}/0`, custom_code: code });
  const end = Date.now() + 8000;
  let visits = 0;
  const visitor = async () => {
    // every answer has to be true at some moment of visit
    while (Date.now() < end) for (const code of codes) visits += Boolean(await w.judge.visit(code));
  };
  const editor = async (code, i) => {
    for (let n = 1; Date.now() < end; n++) {
      if (n % 3) await w.asks("root", "PATCH", at(code), { url: `${SITE}/${n}` });
      else for (const verb of ["deactivate", "reactivate"]) await w.asks("root", "PUT", `${at(code)}/${verb}`);
      await new Promise((done) => setTimeout(done, 20 * i));
    }
  };
  await Promise.all([visitor(), visitor(), visitor(), visitor(), ...codes.map(editor)]);
  assert.ok(visits > 100, `${visits} visits`);
}));

test("one code that everyone wants", (t) => path(t, lynx(), async (w) => {
  w.judge.expect("409 POST /api/urls");
  for (let round = 0; round < 10; round++) {
    const asked = Array.from({ length: 12 }, (_, i) => w.asks(i % 2 ? "ann" : "joe", "POST", "/api/urls", { url: `${SITE}/${i}`, custom_code: `talk-${round}` }));
    const statuses = (await Promise.all(asked)).map(([status]) => status);
    assert.deepEqual(statuses.sort(), [201, ...Array(11).fill(409)]);
  }
  // no code of one's own: everyone gets another one, as short as can be
  const drawn = await Promise.all(Array.from({ length: 100 }, (_, i) => w.asks("ann", "POST", "/api/urls", { url: `${SITE}/${i}` })));
  const codes = drawn.map(([, got]) => got.short_code);
  assert.equal(new Set(codes).size, 100);
  for (const code of codes) assert.match(code, /^[A-Za-z\d]{3}$/);
}));

test("one link, changed at two devices", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann"), other = await w.person("ann");
  await ann.open();
  await ann.creates(`${SITE}/0`, "talk");
  await ann.choose("talk", "Edit");
  await other.open("/url/dGFsaw/edit");
  await ann.edits(`${SITE}/1`);
  await ann.button("Save").waitFor({ state: "detached" });
  // knows only first destination, and wins all the same: last one counts, and nothing is lost
  await other.edits(`${SITE}/2`);
  await other.button("Save").waitFor({ state: "detached" });
  await other.remembers([[`${SITE}/2`, true], [`${SITE}/1`, false], [`${SITE}/0`, false]]);
  // form starts with what is saved, not with what page has shown so far
  await ann.waits(4);
  await ann.press("Edit");
  await until(async () => (await ann.field("Destination").inputValue()) === `${SITE}/2`, "saved destination");
  await ann.press("Edit");
  // twice the same button, as impatient people press it: one link
  await ann.open();
  await ann.field("Destination").fill(`${SITE}/twice`);
  w.lag = 200;
  await ann.button("Create").dblclick();
  await ann.button("New link").waitFor();
  w.lag = 0;
  await w.judge.rest();
  await ann.open();
  assert.deepEqual((await ann.rows()).map(([, destination]) => destination), [`${SITE}/twice`, `${SITE}/2`]);
}));

test("somebody who goes on while it saves", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.creates(SITE, "talk");
  await ann.open();
  await ann.link(/^talk\s/).click();
  await ann.press("Edit");
  await ann.button("Save").waitFor();
  w.lag = 1000;
  const saved = ann.page.waitForResponse((r) => r.request().method() === "PATCH");
  await ann.edits(`${SITE}/new`);
  await ann.goesHome();
  await ann.field("Destination").fill(`${SITE}/next`);
  w.lag = 0;
  await saved;
  await ann.lists([["talk", `${SITE}/new`]]);
  assert.equal(new URL(ann.page.url()).pathname, "/");
  assert.equal(await ann.field("Destination").inputValue(), `${SITE}/next`);
}));
