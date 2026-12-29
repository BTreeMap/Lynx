// Who gets in, what each of them sees, and what happens when a sign-in ends in the middle of work.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, lynx } from "./app.mjs";
import { encode } from "./judge.mjs";
import { path, until } from "./world.mjs";

test("signing in with a provider", (t) => path(t, lynx({ mode: "oauth" }), async (w) => {
  const ann = await w.person();
  await ann.open();
  w.provider.isAway = true;
  await ann.press("Sign in");
  await ann.sees("No response");
  w.provider.isAway = false;
  await ann.press("Sign in");
  await ann.link("Cancel").click();
  await ann.sees("The sign-in was cancelled");
  // while a sign-in is under way, answer to another one is worth nothing
  await ann.press("Try again");
  await ann.press("Sign in");
  await ann.link("ann").waitFor();
  await ann.open("/auth/callback?code=stolen&state=guessed");
  await ann.sees("The OAuth state does not match");
  w.provider.nonce = "of another sign-in";
  await ann.press("Try again");
  await ann.press("Sign in");
  await ann.link("ann").click();
  await ann.sees("The OAuth nonce does not match");
  w.provider.nonce = undefined;
  await ann.press("Try again");
  await ann.press("Sign in");
  await ann.link("ann").click();
  await ann.sees("No links yet");
  await ann.creates(`${SITE}/talk`, "talk");
  // reload and second tab need no sign-in
  await ann.page.reload();
  await ann.lists(["talk"]);
  const tab = await ann.tab();
  await tab.open();
  await tab.lists(["talk"]);

  // answer that provider gave once is worth nothing now
  await ann.page.goBack().catch(() => {});
  await ann.open("/auth/callback?code=stolen&state=guessed");
  await ann.sees(/OAuth state/);

  // next person at same computer sees nothing of Ann's
  await ann.open();
  await ann.press("ann@example.org");
  await ann.pick("Sign out");
  await ann.button("Sign in").waitFor();
  await ann.page.reload();
  w.provider.isOpaque = true;
  await ann.press("Sign in");
  await ann.link("joe").click();
  await ann.sees("No links yet");
  assert.doesNotMatch(await ann.page.content(), /talk|ann@/);
}));

test("a sign-in that ends during work", (t) => path(t, lynx({ mode: "oauth" }), async (w) => {
  const ann = await w.person();
  await ann.open();
  await ann.press("Sign in");
  await ann.link("ann").click();
  await ann.creates(`${SITE}/plan`, "plan");
  await ann.creates(`${SITE}/talk`, "talk");
  const isOver = () => ann.page.evaluate((token) => localStorage.setItem("auth_token", token), w.provider.token("ann", { exp: 1 }));
  w.judge.expect("401 ", "Authentication failed");

  // page that cannot be read leads to sign-in, and back to itself
  await isOver();
  await ann.choose("talk", "Edit");
  await ann.sees("Reload to sign in");
  await ann.press("Try again");
  await ann.press("Sign in");
  await ann.link("ann").click();
  await ann.button("Save").waitFor();

  // typed, and then token is over
  await isOver();
  await ann.edits(`${SITE}/slides`);
  await ann.sees("Reload to sign in");
  assert.equal(await ann.field("Destination").inputValue(), `${SITE}/slides`);
  // form of another link knows nothing of it
  await ann.open(`/url/${encode("plan")}/edit`);
  await ann.press("Sign in");
  await ann.link("ann").click();
  await ann.button("Save").waitFor();
  assert.equal(await ann.field("Destination").inputValue(), `${SITE}/plan`);
  // this one still has it
  await ann.open(`/url/${encode("talk")}/edit`);
  await ann.button("Save").waitFor();
  assert.equal(await ann.field("Destination").inputValue(), `${SITE}/slides`);
  await ann.press("Save");
  await ann.remembers([[`${SITE}/slides`, true], [`${SITE}/talk`, false]]);
  // saved: form that opens next time is as fresh as ever
  await ann.press("Edit");
  assert.equal((await w.asks("root", "PATCH", `/api/urls/${encode("talk")}`, { url: `${SITE}/notes` }))[0], 200);
  await ann.page.reload();
  await ann.button("Save").waitFor();
  assert.equal(await ann.field("Destination").inputValue(), `${SITE}/notes`);
}));

test("a sign-in at the proxy that ends during work", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.creates(`${SITE}/talk`, "talk");
  await ann.press("New link");
  w.signOutOfAccess("ann");
  await ann.create(`${SITE}/next`, "next");
  await ann.sees("Reload to sign in");
  assert.deepEqual([await ann.field("Destination").inputValue(), await ann.field("Short code").inputValue()], [`${SITE}/next`, "next"]);
  // whoever signs in instead does not see it
  await ann.page.reload();
  await ann.link("joe").click();
  await ann.button("Create").waitFor();
  assert.equal(await ann.field("Destination").inputValue(), "");
  w.signOutOfAccess("joe");
  await ann.page.reload();
  await ann.link("ann").click();
  await ann.button("Create").waitFor();
  assert.deepEqual([await ann.field("Destination").inputValue(), await ann.field("Short code").inputValue()], [`${SITE}/next`, "next"]);
  await ann.press("Create");
  await ann.press("New link");
  await ann.lists(["next", "talk"]);
  assert.equal(await ann.field("Destination").inputValue(), "");
}));

test("members and admins", (t) => path(t, lynx(), async (w) => {
  const people = {};
  for (const name of ["ann", "joe", "root"]) {
    people[name] = await w.person(name);
    await people[name].open();
    await people[name].creates(`${SITE}/${name}`, `${name}-1`);
  }
  const { ann, joe, root } = people;
  await ann.open();
  await ann.lists(["ann-1"]);
  await root.open();
  await root.lists(["root-1", "joe-1", "ann-1"]);
  await root.choose("joe-1", "All by this user");
  await root.lists(["joe-1"]);
  // other filters come and go beside it
  await root.press("Filter");
  await root.page.getByLabel("Status").selectOption("Inactive");
  await root.sees("Nothing found");
  await root.press("Filter");
  await root.lists(["joe-1"]);
  // whose and what: each stays when other changes
  await root.press("Search");
  await root.page.getByRole("searchbox").fill("joe");
  await until(() => root.page.url().includes("q=joe"));
  await root.page.getByLabel("Created by").selectOption("You");
  await root.sees("Nothing found");
  await root.page.getByRole("searchbox").fill("-1");
  await root.lists(["root-1"]);
  assert.equal(await ann.page.getByLabel("Created by").count(), 0);
  // whoever is not oneself is named: in menu of account, and beside what they changed
  for (const [person, isAdmin] of [[root, true], [ann, false]]) {
    await person.press(`${person.name}@example.org`);
    assert.equal(/\bAdmin\b/.test(await person.page.getByRole("menu").innerText()), isAdmin);
    assert.equal(await person.copies(() => person.pick("Copy user ID")), w.provider.people.get(person.name).sub);
  }
  await root.open();
  await root.choose("ann-1", "Edit");
  await root.edits(`${SITE}/moved`);
  await root.button("Save").waitFor({ state: "detached" });
  await ann.link(/^ann-1/).click();
  await ann.remembers([[`${SITE}/moved`, true], [`${SITE}/ann`, false]]);
  assert.deepEqual(await ann.choosers(), ["70070000", ""]);
  await ann.open();

  // address of somebody else's link opens nothing
  w.judge.expect("403 ");
  await joe.open("/url/YW5uLTE");
  await joe.sees(/Only an admin or the user who created this link/);
  w.judge.expect("404 ");
  for (const nobodys of ["/url/bm9uZQ", "/url/no*code"]) {
    await joe.open(nobodys);
    await joe.sees("This link does not exist");
    // and asking again would not help
    assert.equal(await joe.button("Try again").count(), 0);
  }

  // from command line, for someone who has signed in or never did
  const id = w.provider.people.get("joe").sub;
  assert.match(await w.run("admin", "promote", id, "cloudflare"), /promoted/i);
  w.judge.promoted.add(id);
  await joe.open();
  await joe.lists(["root-1", "joe-1", "ann-1"]);
  await joe.choose("ann-1", "Deactivate");
  await joe.press("Deactivate");
  await until(async () => assert.equal((await joe.rows())[2][1], "Inactive") ?? true);
  await w.run("admin", "demote", id, "cloudflare");
  w.judge.promoted.delete(id);
  await joe.open();
  await joe.lists(["joe-1"]);
}));

test("no sign-in at all", (t) => path(t, lynx({ mode: "none" }), async (w) => {
  const someone = await w.person();
  await someone.open();
  await someone.creates(`${SITE}/talk`, "talk");
  await someone.choose("talk", "Deactivate");
  await someone.press("Deactivate");
  await until(async () => assert.equal((await someone.rows())[0][1], "Inactive") ?? true);
}));
