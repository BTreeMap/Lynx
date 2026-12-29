// Same file in Lynx, Serval and Eider. Files of the page: what browsers and proxies may keep, and for how long. Old page asks
// for files that a new server lacks, and must not get another page in their place.
import assert from "node:assert/strict";
import http from "node:http";
import { buffer } from "node:stream/consumers";
import { test } from "node:test";
import { brotliDecompressSync } from "node:zlib";
import { app } from "./app.mjs";
import { path } from "./world.mjs";

const FOREVER = "public, max-age=31536000, immutable";

test("files of the page", (t) => path(t, app(), async (w) => {
  // as they are: `fetch` would unpack them
  const ask = (path, headers = {}) =>
    new Promise((done, fail) => http.get({ port: w.ports.api, host: "127.0.0.1", path, headers }, async (r) => done({ status: r.statusCode, ...r.headers, body: await buffer(r) })).on("error", fail));
  const page = await ask("/"), html = page.body.toString();
  assert.match(html, /<div id="root">/);
  for (const [name, value] of Object.entries({ "x-content-type-options": "nosniff", "referrer-policy": "no-referrer", "cross-origin-opener-policy": "same-origin" })) assert.equal(page[name], value);
  assert.match(page["content-security-policy"], /^default-src 'self';.* frame-ancestors 'none'$/);

  const named = [...html.matchAll(/(?:src|href)="(\/[^"]+)"/g)].map(([, file]) => file);
  assert.ok(named.some((file) => /^\/assets\/.+\.js$/.test(file)) && named.some((file) => /^\/assets\/.+\.css$/.test(file)));
  for (const file of ["/", ...named]) {
    const end = file.split(".").at(-1);
    const kind = { "/": "text/html; charset=utf-8", js: "text/javascript; charset=utf-8", css: "text/css; charset=utf-8", svg: "image/svg+xml", png: "image/png", ico: "image/x-icon", webmanifest: "application/manifest+json" }[end];
    const plain = await ask(file), short = await ask(file, { "accept-encoding": "gzip, br" });
    for (const got of [plain, short]) {
      assert.deepEqual([got.status, got["content-type"], got.vary], [200, kind, "accept-encoding"], file);
      assert.equal(got["cache-control"], file === "/" ? undefined : file.startsWith("/assets/") ? FOREVER : "public, max-age=604800", file);
    }
    assert.equal(plain["content-encoding"], undefined);
    // pictures are compressed already
    assert.equal(short["content-encoding"], end === "png" ? undefined : "br", file);
    if (short["content-encoding"]) assert.ok(short.body.length < plain.body.length && brotliDecompressSync(short.body).equals(plain.body), file);
    // who has it already, also from a proxy that marked it as weak
    for (const tag of [short.etag, `W/${short.etag}`]) {
      const again = await ask(file, { "accept-encoding": "br", "if-none-match": tag });
      assert.deepEqual([again.status, again.etag, again.body.length], [304, short.etag, 0], file);
    }
    assert.equal((await ask(file, { "accept-encoding": "br", "if-none-match": '"older"' })).status, 200);
  }

  // address of a screen, which page itself knows
  assert.ok((await ask("/some/screen")).body.equals(page.body));
  for (const gone of ["/assets/gone.js", "/gone.png", "/../Cargo.toml"]) assert.equal((await ask(gone)).status, 404, gone);
  const none = await ask("/api/none");
  assert.deepEqual([none.status, none["content-type"], typeof JSON.parse(none.body).error], [404, "application/json", "string"]);
}));
