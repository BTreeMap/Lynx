// What a person has when something between them and their links breaks: an answer, the database, the server.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, lynx, saves } from "./app.mjs";
import { ENGINE, path, until } from "./world.mjs";

test("answers that get lost", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann"), root = await w.person("root");
  // page that does not know how one signs in asks again
  w.lose(/^GET \/api\/auth\/mode/);
  await ann.open();
  await ann.sees("No response");
  await ann.press("Try again");
  await ann.sees("No links yet");
  w.lose(/^POST \/api\/urls/);
  await ann.create(`${SITE}/talk`, "talk");
  await ann.sees("No response");
  // it was made all the same, and page finds that out
  await ann.lists(["talk"]);
  assert.deepEqual([await ann.field("Destination").inputValue(), await ann.field("Short code").inputValue()], [`${SITE}/talk`, "talk"]);
  await ann.press("Create");
  assert.match(await ann.copies(() => ann.press("Copy")), /\/talk$/);
  await ann.press("New link");
  if (ENGINE !== "webkit") {
    // these browsers ask again by themselves, and nobody notices
    w.lose(/^POST \/api\/urls/, { isSilent: true });
    assert.equal(await ann.creates(`${SITE}/silent`, "silent"), "silent");
    await ann.press("New link");
  }
  w.lose(/^POST \/api\/urls/);
  await ann.create(`${SITE}/drawn`);
  await ann.sees("No response");
  await until(async () => assert.equal((await ann.rows())[0][1], `${SITE}/drawn`) ?? true);

  await ann.choose("talk", "Edit");
  await ann.button("Save").waitFor();
  w.lose(/^PATCH /);
  await ann.edits(`${SITE}/slides`);
  await ann.sees("No response");
  await ann.remembers([[`${SITE}/slides`, true], [`${SITE}/talk`, false]]);
  assert.equal(await ann.page.locator("form input").inputValue(), `${SITE}/slides`);
  await ann.press("Save");
  await ann.button("Save").waitFor({ state: "detached" });
  assert.equal((await ann.history()).length, 2);
  w.lose(/^PATCH /);
  await ann.press(`Restore ${SITE}/talk`);
  await ann.sees("No response");
  await until(async () => assert.equal((await ann.history()).length, 3) ?? true);

  await root.open();
  w.lose(/^PUT /);
  await root.choose("talk", "Deactivate");
  await root.press("Deactivate");
  await root.sees("No response");
  await until(async () => assert.equal((await root.rows()).find(([code]) => code === "talk")[1], "Inactive") ?? true);

  // what was read before stands there, and page says that it is old
  await ann.goesHome();
  await ann.waits(4);
  w.lose(/^GET \/api\/urls\/\w+$/, { always: true });
  await ann.link(/^talk\s/).click();
  await ann.sees("No response");
  await ann.page.getByRole("heading", { name: "talk", level: 1 }).waitFor();
  // form does not start from it. A failure of a moment ago would show there until page has asked again by itself
  await ann.waits(4);
  await ann.press("Edit");
  await ann.button("Try again").waitFor();
  w.loseNothing();
  await ann.press("Try again");
  await ann.button("Save").waitFor();
}));

test("a database that goes away and comes back", (t) => path(t, lynx({ env: saves(1) }), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  for (const code of ["talk", "rare"]) await ann.creates(`${SITE}/${code}`, code);
  await ann.lists(["rare", "talk"]);
  await w.judge.rest();
  w.judge.mayFail = true;
  w.judge.expect("500 ", "could not save counts", "redirect lookup failed", "Failed to", "Search failed", "failed to record a sign-in", "error occurred while testing the connection");
  w.cutDatabase();
  // printed links go on
  for (let i = 0; i < 20; i++) assert.equal((await w.judge.visit("talk")).location, `${SITE}/talk`);
  assert.equal((await w.judge.visit("nobody knows")).status, 500);
  await ann.press("New link");
  await ann.create(`${SITE}/next`, "next");
  await ann.sees("Could not create");
  assert.deepEqual([await ann.field("Destination").inputValue(), await ann.field("Short code").inputValue()], [`${SITE}/next`, "next"]);
  // list from before stays, and says that it could not be read again
  await ann.sees("Could not load");
  await ann.press("Export all links");
  await ann.sees("Could not export");
  await ann.lists(["rare", "talk"]);
  await ann.open();
  await ann.sees("Could not load");
  await ann.rests();
  w.mendDatabase();
  await ann.press("Try again");
  await ann.lists(["rare", "talk"]);
  await ann.creates(`${SITE}/next`, "next");
  await w.judge.clicksAreIn();
}));

test("a server that is killed", (t) => path(t, lynx({ env: saves(1) }), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.creates(`${SITE}/talk`, "talk");
  await w.judge.rest();
  for (let i = 0; i < 20; i++) await w.judge.visit("talk");
  const saved = () => Number(w.psql("SELECT clicks FROM urls WHERE short_code = 'talk'")), all = w.judge.clicks("talk");
  await until(() => saved() === all, "clicks in database");
  await w.kill();
  await ann.press("New link");
  await ann.create(`${SITE}/next`, "next");
  await ann.sees("No response");
  await w.boot();
  assert.equal(saved(), all);
  await w.judge.startsAgain();
  // page that stood there all the time goes on
  await ann.press("Create");
  await ann.button("New link").waitFor();
  await ann.lists(["next", "talk"]);
  assert.equal((await w.judge.visit("talk")).location, `${SITE}/talk`);
}));
