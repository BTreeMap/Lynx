// The identity provider is somebody else's server. Takes a minute: Lynx asks for keys every half minute at most.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, lynx } from "./app.mjs";
import { path, until } from "./world.mjs";

test("a provider that is away, and later has a new key", (t) => path(t, lynx({ isProviderAway: true }), async (w) => {
  const ann = await w.person("ann");
  const isIn = () => until(async () => {
    await ann.open();
    return ann.button("ann@example.org").isVisible();
  }, "sign-in");
  await ann.open();
  await ann.sees("Reload to sign in");
  w.provider.isAway = false;
  await isIn();
  await ann.creates(`${SITE}/talk`, "talk");
  // whoever has a token of known key gets in while provider is away
  w.provider.isAway = true;
  await ann.open();
  await ann.lists(["talk"]);
  assert.equal((await w.judge.visit("talk")).location, `${SITE}/talk`);
  w.provider.isAway = false;
  w.provider.turn();
  await isIn();
  // key may have come between person and list of that page
  await ann.open();
  await ann.lists(["talk"]);
}));
