// The command line, on a database that a server uses.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, WITH_PLACES, lynx } from "./app.mjs";
import { path } from "./world.mjs";

/** Cells of printed table, line by line. */
const table = (text) => text.split(/^-+$/m)[1].trim().split("\n\n")[0].split("\n").map((line) => line.trim().split(/\s{2,}/));

test("the command line", (t) => path(t, lynx({ env: WITH_PLACES }), async (w) => {
  const id = (name) => w.provider.people.get(name).sub;
  assert.match(await w.run("admin", "list"), /No manually promoted admins/);
  for (const name of ["ann", "joe", "root"]) await (await w.person(name)).open();
  const users = table(await w.run("user", "list"));
  assert.deepEqual(users.map(([user, method]) => [user, method]).sort(), ["ann", "joe", "root"].map((name) => [id(name), "cloudflare"]).sort());
  assert.match(users[0].at(-1), new RegExp(`${new Date().getUTCFullYear()} \\d\\d:\\d\\d:\\d\\d GMT$`));
  for (const limit of [1, 2]) assert.equal(table(await w.run("user", "list", "--limit", String(limit))).length, limit);
  assert.equal(table(await w.run("user", "list", "--limit", "2", "--page", "2")).length, 1);
  assert.match(await w.run("user", "list", "--page", "2"), /No more users/);
  for (const wrong of [["--limit", "0"], ["--page", "0"]]) await assert.rejects(w.run("user", "list", ...wrong), /must be >= 1/);

  await w.run("admin", "promote", id("joe"), "cloudflare");
  assert.deepEqual(table(await w.run("admin", "list")), [[id("joe"), "cloudflare"]]);
  assert.deepEqual(table(await w.run("user", "list-admins")), [[id("joe"), "cloudflare"]]);
  assert.match(await w.run("admin", "demote", id("joe"), "cloudflare"), /Demoted/);
  assert.match(await w.run("admin", "demote", id("joe"), "cloudflare"), /was not an admin/);
  await assert.rejects(w.run("admin", "promote", id("joe"), "password"), /invalid value/);

  const ann = await w.person("ann");
  await ann.open();
  for (const code of ["one", "two", "three"]) {
    await ann.create(`${SITE}/${code}${"x".repeat(60)}`, code);
    await ann.press("New link");
  }
  await w.judge.rest();
  assert.deepEqual(table(await w.run("user", "links", id("ann"))).map(([code]) => code), ["three", "two", "one"]);
  assert.deepEqual(table(await w.run("user", "links", id("ann"), "--limit", "1", "--page", "3")).map(([code]) => code), ["one"]);
  assert.match(await w.run("user", "links", id("joe")), /No links found/);
  assert.match(await w.run("user", "links", id("ann"), "--page", "2"), /No more links/);
  for (const wrong of [["--limit", "0"], ["--page", "0"]]) await assert.rejects(w.run("user", "links", id("ann"), ...wrong), /must be >= 1/);

  // second process: server knows of its changes once it starts again
  await w.kill("SIGTERM");
  assert.match(await w.run("user", "deactivate-links", id("ann")), /Deactivated 3 link/);
  assert.match(await w.run("user", "deactivate-links", id("ann")), /No active links/);
  assert.match(await w.run("patch", "link", id("joe"), "two"), /Updated created_by/);
  await assert.rejects(w.run("patch", "link", id("joe"), "none"), /not found/);
  assert.match(await w.run("user", "reactivate-links", id("joe")), /Reactivated 1 link/);
  assert.match(await w.run("user", "reactivate-links", id("joe")), /No inactive links/);
  w.psql("UPDATE urls SET created_by = NULL WHERE short_code = 'three'");
  assert.match(await w.run("patch", "fix-all", id("root")), /patched 1 malformed/);
  assert.match(await w.run("patch", "fix-all", id("root")), /No malformed/);
  const day = 86_400, now = Math.floor(Date.now() / 1000), old = Math.floor((now - 31 * day) / 3600) * 3600;
  w.psql(`INSERT INTO visits VALUES ('one', ${old}, 'GB', 'England', 'London', 1, 4, 5), ('one', ${old}, 'GB', 'England', 'Boxford', 1, 4, 2), ('one', ${old + 2 * day}, 'GB', 'England', 'London', 1, 4, 3); UPDATE urls SET clicks = clicks + 10 WHERE short_code = 'one'`);
  assert.match(await w.run("analytics", "prune", "--drop", "city,region"), /Merged 2 rows older than 30 days into 1/);
  assert.match(await w.run("analytics", "prune", "--drop", "city", "--retention-days", "28"), /Merged 1 rows older than 28 days into 1/);
  w.judge.learn();
  assert.deepEqual([...w.judge.links.values()].map(({ code, active, by }) => [code, active, by]).sort(), [["one", false, id("ann")], ["three", false, id("root")], ["two", true, id("joe")]]);
  await w.boot();
  const root = await w.person("root");
  await root.open("/url/b25l");
  await root.counts("City", { "Unknown, United Kingdom": 7, Unknown: 4, "Unknown, England, United Kingdom": 3 });
}));
