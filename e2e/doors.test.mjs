// Who gets through, asked at the server's own ports: no page and no proxy in between to be polite.
import assert from "node:assert/strict";
import { test } from "node:test";
import { SITE, lynx } from "./app.mjs";
import { path, tell } from "./world.mjs";

const ask = async (w, path, { headers, method = "GET", body } = {}) => {
  const r = await fetch(`http://127.0.0.1:${w.ports.api}${path}`, { method, headers, body, redirect: "manual" });
  return { status: r.status, headers: r.headers, text: await r.text() };
};

for (const mode of ["cloudflare", "oauth"]) {
  test(`tokens that nobody may use (${mode})`, (t) => path(t, lynx({ mode }), async (w) => {
    const send = (token) => (mode === "oauth" ? { authorization: `Bearer ${token}` } : { "cf-access-jwt-assertion": token });
    const { provider } = w;
    const good = provider.token("root");
    w.judge.expect("Authentication failed");
    for (const [name, token] of Object.entries(provider.bad("root"))) {
      const headers = token === undefined ? {} : send(token);
      for (const [method, path] of [["GET", "/api/urls"], ["GET", "/api/user/info"], ["GET", "/api/urls/search?q=a"], ["POST", "/api/urls"], ["GET", "/api/analytics/dGFsaw"]]) {
        const { status, text } = await ask(w, path, { method, headers: { ...headers, "content-type": "application/json" }, body: method === "POST" ? `{"url":"${SITE}"}` : undefined });
        assert.equal(status, 401, `${name}: ${method} ${path} ${text}`);
      }
    }
    // unknown keys are no way to keep server or provider busy
    assert.ok(w.journal.filter((line) => /provider: GET .*(certs|keys)$/.test(line)).length <= 2);
    // other kind of sign-in opens nothing here
    const wrong = mode === "oauth" ? { "cf-access-jwt-assertion": good } : { authorization: `Bearer ${good}` };
    assert.equal((await ask(w, "/api/urls", { headers: wrong })).status, 401);
    for (const headers of [send(good), ...(mode === "oauth" ? [{ authorization: `bearer ${good}` }] : [])]) {
      const { status, text } = await ask(w, "/api/user/info", { headers });
      assert.equal(status, 200);
      assert.deepEqual(JSON.parse(text), { user_id: provider.people.get("root").sub, email: "root@example.org", is_admin: true });
    }
    // several audiences, and roles in each form that a provider has
    for (const [claims, isAdmin] of [[{ roles: ["user", "Admin"] }, true], [{ role: "admin" }, true], [{ roles: ["user"] }, false], [{ is_admin: false, roles: ["admin"] }, false], [{ aud: ["another", provider.audience] }, false]]) {
      const { status, text } = await ask(w, "/api/user/info", { headers: send(provider.token("ann", claims)) });
      assert.deepEqual([status, JSON.parse(text).is_admin], [200, isAdmin], JSON.stringify(claims));
    }
  }));
}

test("what anyone may ask of the management port", (t) => path(t, lynx(), async (w) => {
  const health = await ask(w, "/api/health");
  assert.deepEqual([health.status, JSON.parse(health.text)], [200, { message: "OK" }]);
  assert.deepEqual(JSON.parse((await ask(w, "/api/auth/mode")).text), { mode: "cloudflare" });
  const headers = { "cf-access-jwt-assertion": w.provider.token("ann") };
  assert.equal((await ask(w, "/api/urls/dGFsaw/none", { headers })).status, 404);
}));

test("bytes that are no request", (t) => path(t, lynx(), async (w) => {
  const ann = await w.person("ann");
  await ann.open();
  await ann.creates(`${SITE}/talk`, "talk");
  await w.judge.rest();
  for (const bytes of ["\0\x01\x02", "GET", "GET /talk", "GET /talk HTTP/9.9\r\n\r\n", "\r\n\r\n\r\n", "\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03", "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"])
    for (const port of Object.values(w.ports)) assert.doesNotMatch(await tell(port, bytes), /^HTTP\/1.1 (2|3|5)/, JSON.stringify(bytes.slice(0, 30)));
  assert.match(await tell(w.ports.public, `GET /talk HTTP/1.1\r\nx: ${"x".repeat(40_000)}\r\n\r\n`), /^HTTP\/1.1 431/);
  // two requests that a proxy in front may take for one: second must not be answered as if somebody had asked for it
  const smuggled = await tell(w.ports.public, "GET /talk HTTP/1.1\r\nHost: x\r\nContent-Length: 40\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\nGET /talk HTTP/1.1\r\nHost: y\r\n\r\n");
  assert.equal(smuggled.match(/^HTTP\/1.1 /gm).length, 1);
  assert.match(smuggled, /^HTTP\/1.1 400/);
  assert.equal((await w.judge.visit("talk")).status, 307);
  await ann.open();
}));

test("a client that asks for much at once", (t) => path(t, lynx(), async (w) => {
  const location = `${SITE}/${"x".repeat(60_000)}`, many = 4000;
  await w.asks("ann", "POST", "/api/urls", { url: location, custom_code: "long" });
  // judge follows new link once, and must not count meanwhile
  await w.judge.rest();
  const before = w.memory(), start = performance.now();
  // long head first: after it one read takes hundreds of short requests
  const answers = await tell(w.ports.public, `GET /none HTTP/1.1\r\nx: ${"x".repeat(15_000)}\r\n\r\n${"GET /long HTTP/1.1\r\n\r\n".repeat(many)}`);
  assert.equal(answers.split(`\r\nlocation: ${location}\r\n`).length - 1, many);
  assert.ok(w.memory() - before < 16, `${w.memory() - before} MiB more`);
  for (let i = 0; i < many; i++) w.judge.visited("long", { status: 307, location, start, end: performance.now(), from: {} });
}));
