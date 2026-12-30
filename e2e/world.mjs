// Same file in Lynx, Serval and Eider. What every end-to-end test of them starts from: a real server with a database of its
// own, a proxy that hears all that browsers ask and are told, an identity provider, and browsers of several people, all on
// this machine. `app.mjs` says what differs.
//
//   DATABASE_URL   PostgreSQL whose user may create databases, as for cargo test
//   ENGINE         of the browsers: chromium (default), webkit, which is Safari's, or firefox
//   CHROME         another Chromium than the one that playwright-core has installed
//   LAG            ms: each request and each answer comes up to so much late, each by its own amount (default 0)
//
// Needs psql.
import assert from "node:assert/strict";
import { execFile, execFileSync, spawn } from "node:child_process";
import { createHash, createHmac, createPublicKey, createSign, generateKeyPairSync, randomUUID } from "node:crypto";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { buffer } from "node:stream/consumers";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import * as engines from "playwright-core";

export { delay };
export const ENGINE = process.env.ENGINE ?? "chromium";
/** Where most people have WebKit: screen to touch, and small. */
const PHONE = ENGINE === "webkit" ? engines.devices["iPhone 17"] : {};
const LAG = Number(process.env.LAG ?? 0);
const failed = resolve("e2e/failed");
/** ms. Busy machine takes long, only something lost takes this long. */
export const LATE = 30_000;

/** For servers in tests: a line that nobody uses stays open. Closed just as somebody sends on it, it takes that request with it. */
export const PATIENT = { keepAliveTimeout: 0 };

/** Waits until `look` gives something. An assertion that fails there counts as not yet. */
export async function until(look, what = "it") {
  for (const end = Date.now() + LATE; ; await delay(30)) {
    let why = "no";
    try {
      const found = await look();
      if (found) return found;
    } catch (e) {
      if (!(e instanceof assert.AssertionError)) throw e;
      why = e.message;
    }
    assert.ok(Date.now() < end, `${what} did not come: ${why}`);
  }
}

/** All that comes back to these bytes before server closes. */
export async function tell(port, bytes) {
  const line = net.connect(port, "127.0.0.1");
  let got = "";
  // answer comes first, then a reset if server left bytes unread
  line.on("data", (part) => (got += part)).on("error", () => {});
  line.end(bytes);
  await new Promise((done) => line.on("close", done));
  return got;
}

/** `work` gets a world, and judge has last word. On failure prints every request and what each tab shows, and keeps pictures of them. */
export async function path(t, app, work, minutes = 5) {
  const w = await start(app);
  const hangs = delay(minutes * 60_000, undefined, { ref: false }).then(() => assert.fail(`${minutes} minutes are over`));
  try {
    await Promise.race([Promise.resolve(work(w)).then(() => w.judge.judge()), hangs]);
  } catch (e) {
    console.error(w.journal.join("\n"));
    for (const { method, path, person } of w.waits) console.error(`no answer yet: ${method} ${path} (${person})`);
    mkdirSync(failed, { recursive: true });
    for (const [i, page] of w.pages().entries()) {
      console.error(`tab ${i + 1}: ${page.url()} ${await Promise.race([page.evaluate(sight).catch(() => ""), delay(2000, "", { ref: false })])}`);
      await page.screenshot({ path: join(failed, `${t.name.replace(/\W+/g, "-")}-${i + 1}.png`), timeout: 5000 }).catch(() => {});
    }
    throw e;
  } finally {
    await w.stop();
  }
}

/** What a page shows, for a log. */
function sight() {
  const short = (text) => text.replace(/\s+/g, " ").slice(0, 1000);
  const fields = [...document.querySelectorAll("input, textarea, select")].map((field) => `${field.ariaLabel} ${JSON.stringify(short(field.value))}`);
  const busy = [...document.querySelectorAll("[aria-busy=true]")].map((part) => part.ariaLabel ?? (short(part.innerText).slice(0, 30) || part.className));
  return `shows: ${short(document.body.innerText)}; fields: ${fields.join(", ")}; busy: ${busy.join(", ")}`;
}

/** In every page: clipboard of its own, since only Chromium lets a test read the real one. It has Safari's rule: takes text only
 * while somebody presses something. Whoever reads it empties it. */
function clipboard() {
  let held;
  const takes = async (text) => {
    if (!navigator.userActivation.isActive) throw new DOMException("nobody presses anything", "NotAllowedError");
    held = await text;
  };
  const value = {
    writeText: takes,
    write: ([item]) => takes(item.getType("text/plain").then((blob) => blob.text())),
    readText: async () => {
      const text = held;
      held = undefined;
      return text ?? "nothing yet";
    },
  };
  Object.defineProperty(navigator, "clipboard", { value });
}

/** In every page: `isGoing` while page waits for browser to go back. That takes a few ms, and who goes on meanwhile is taken back.
 * Firefox drops it then instead, without a word. */
function steps() {
  for (const name of ["go", "back"]) {
    const way = history[name].bind(history);
    history[name] = (...n) => {
      const isOver = () => (window.isGoing = false);
      window.isGoing = true;
      addEventListener("popstate", isOver, { once: true, capture: true });
      setTimeout(isOver, 1000);
      way(...n);
    };
  }
}

/** Port that system chose. */
const listen = async (server) => {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server.address().port;
};

async function start(app) {
  const work = mkdtempSync(join(tmpdir(), "e2e-"));
  const journal = [], began = Date.now();
  const note = (what) => journal.push(`${((Date.now() - began) / 1000).toFixed(2)}s ${what}`);

  const url = (name) => process.env.DATABASE_URL.replace(/[^/]+$/, name);
  const psql = (name, text, ...more) => execFileSync("psql", [url(name), "-qAt", "-v", "ON_ERROR_STOP=1", ...more, "-c", text], { encoding: "utf8" });
  const databases = [];
  /** Empty, or as this file has it. */
  const database = (file) => {
    const name = `e2e_${process.pid}_${randomUUID().slice(0, 8)}`;
    psql("postgres", `CREATE DATABASE ${name}`);
    databases.push(name);
    if (file) execFileSync("psql", [url(name), "-q", "-v", "ON_ERROR_STOP=1", "-f", file], { stdio: ["ignore", "ignore", "inherit"] });
    return url(name);
  };

  /** Server's only way to database. */
  const lines = new Set();
  let isCut = false;
  const relay = net.createServer((near) => {
    if (isCut) return void near.destroy();
    const { hostname, port } = new URL(url("postgres"));
    const far = net.connect(Number(port || 5432), hostname);
    for (const [end, other] of [[near, far], [far, near]]) {
      lines.add(end);
      end.setNoDelay().pipe(other);
      end.on("error", () => {}).on("close", () => lines.delete(end) && other.destroy());
    }
  });
  const relayed = async (file) => {
    const { username, password, pathname } = new URL(database(file));
    return `postgres://${username}:${password}@127.0.0.1:${relay.address()?.port ?? (await listen(relay))}${pathname}?sslmode=disable`;
  };

  const provider = new Provider(note);
  await provider.start();
  /** Whose request, by cookie that proxy gave: what an access proxy such as Cloudflare's does. */
  const behind = { isAskedToSignIn: new Set() };
  const w = { note, journal, waits: new Set(), isBehindAccess: Boolean(app.isBehindAccess?.()), database, provider, file: (name) => join(work, name), origin: "", ports: {}, psql: (text) => psql(new URL(w.env.DATABASE_URL).pathname.slice(1), text).trim(), admin: (text) => psql("postgres", text) };
  /** Database is gone, every connection to it breaks. */
  w.cutDatabase = () => {
    note("database is gone");
    isCut = true;
    for (const line of lines) line.destroy();
  };
  w.mendDatabase = () => {
    note("database is back");
    isCut = false;
  };

  let child, ended;
  const ready = Object.entries(app.ready);
  /** `changes`: to its settings, from now on. */
  w.boots = 0;
  w.boot = async (changes) => {
    Object.assign(w.env, changes);
    child = spawn(app.binary, [], { env: w.env, cwd: work, stdio: ["ignore", "pipe", "pipe"] });
    const died = once(child, "close").then(([code, signal]) => ({ code, signal }));
    ended = died;
    const ports = {};
    let said = "";
    const isUp = new Promise((done, fail) => {
      const hear = (line) => {
        const plain = line.replace(/\x1b\[[\d;]*m/g, "");
        said += `${plain}\n`;
        for (const [name, pattern] of ready) if (pattern.test(plain)) ports[name] = Number(plain.match(pattern)[1]);
        if (/\b(WARN|ERROR)\b|panicked/.test(plain)) {
          note(plain);
          w.judge.says(plain);
        }
        if (Object.keys(ports).length === ready.length) done();
      };
      for (const stream of [child.stdout, child.stderr]) createInterface({ input: stream }).on("line", hear);
      died.then(() => fail(new Error(`the server ended: ${said}`)));
    });
    await isUp;
    Object.assign(w, { ports, isUp: true, boots: w.boots + 1 });
  };
  /** Returns how it ended. SIGTERM lets it save what it holds. */
  w.kill = async (signal = "SIGKILL") => {
    note(`server gets ${signal}`);
    w.isUp = false;
    if (signal === "SIGKILL") w.judge.isKilled = true;
    child.kill(signal);
    const how = await Promise.race([ended, delay(LATE, undefined, { ref: false }).then(() => assert.fail("the server does not end"))]);
    // what it had asked for may still be done
    const sessions = `SELECT count(*) FROM pg_stat_activity WHERE datname = '${new URL(w.env.DATABASE_URL).pathname.slice(1)}'`;
    await until(() => psql("postgres", sessions).trim() === "0", "an end of its sessions in the database");
    return how;
  };
  /** MiB. Most that server ever held since it began. */
  w.memory = () => Number(readFileSync(`/proc/${child.pid}/status`, "utf8").match(/VmHWM:\s+(\d+)/)[1]) / 1024;
  /** Same program from command line, beside server. */
  w.run = async (...words) => (await promisify(execFile)(app.binary, words, { env: { ...w.env, RUST_LOG: "off" }, cwd: work })).stdout;

  /** Asks through judge's ears as page of `name` would. */
  w.asks = async (name, method, path, body) => {
    const headers = { "content-type": "application/json", cookie: `person=${name}`, ...(!w.isBehindAccess && { authorization: `Bearer ${provider.token(name)}` }) };
    const r = await fetch(w.origin + path, { method, headers, body: body && JSON.stringify(body) });
    return [r.status, await r.json()];
  };

  /** Answers to these never arrive whole. */
  const lost = [];
  /** ms that each answer takes longer. */
  w.lag = 0;
  /** Answer to next request that fits is lost on its way: server has done it, page is not told. `always`: those after it, too.
   * `isSilent`: not one byte comes, and then Chrome and Firefox send some requests again by themselves, POST too. */
  w.lose = (pattern, { isSilent = false, always = false } = {}) => lost.push({ pattern, isSilent, always });
  /** From now on every answer comes through. */
  w.loseNothing = () => (lost.length = 0);
  const agent = new http.Agent({ keepAlive: true });
  const proxy = http.createServer(PATIENT, async (q, r) => {
    const person = q.headers.cookie?.match(/person=(\w+)/)?.[1];
    const { method, url: path } = q;
    const line = `${method} ${path}${person ? ` (${person})` : ""}`;
    const headers = { ...q.headers };
    delete headers["cf-access-jwt-assertion"];
    if (w.isBehindAccess && person) {
      if (behind.isAskedToSignIn.has(person)) {
        // as Cloudflare Access does: page's own requests get 401 if they say what they are, all else goes to its sign-in
        const status = headers["x-requested-with"] === "XMLHttpRequest" ? 401 : 302;
        note(`${status} ${line}: signed out of the access proxy`);
        r.writeHead(status, { location: `${provider.issuer}/access?back=${encodeURIComponent(w.origin + path)}` }).end("<html>");
        return;
      }
      headers["cf-access-jwt-assertion"] = provider.token(person);
    }
    const body = await buffer(q).catch(() => undefined);
    if (body === undefined) return;
    const request = { method, path, person, sent: json(body), size: body.length, headers };
    w.judge.asks(request);
    w.waits.add(request);
    if (LAG) await delay(Math.random() * LAG);
    const told = await new Promise((done) => {
      const inner = http.request({ port: w.ports.api, host: "127.0.0.1", method, path, headers: { ...headers, "content-length": body.length }, agent }, async (answer) => {
        const got = await buffer(answer).catch(() => undefined);
        done(got && { status: answer.statusCode, headers: answer.headers, got });
      });
      inner.on("error", () => done());
      inner.end(body);
    });
    w.waits.delete(request);
    note(`${told?.status ?? "no answer"} ${line}`);
    w.judge.hears(request, told?.status, told && json(told.got), told);
    if (w.lag || LAG) await delay(w.lag + Math.random() * LAG);
    const loss = lost.find(({ pattern }) => pattern.test(`${method} ${path}`));
    if (loss && !loss.always) lost.splice(lost.indexOf(loss), 1);
    if (loss) note("... and that answer is lost");
    if (!told || loss?.isSilent) return void r.destroy();
    delete told.headers["transfer-encoding"];
    // WebKit gives each page behind this header a new process, and its driver then loses one navigation in fifty.
    if (ENGINE === "webkit") delete told.headers["cross-origin-opener-policy"];
    if (!loss) return void r.writeHead(told.status, told.headers).end(told.got);
    // no body to cut short: something comes that is no answer
    if (!told.got.length) return void r.socket.end("nothing");
    r.writeHead(told.status, { ...told.headers, "content-length": told.got.length + 1 });
    r.write(told.got, () => r.destroy());
  });
  w.origin = `http://localhost:${await listen(proxy)}`;

  // way of browsers to names that app has here. Nothing else is there: nothing depends on internet
  const names = http.createServer(PATIENT, (q, r) => {
    const { hostname, pathname, search } = new URL(q.url), port = app.names?.(w)[hostname];
    if (!port) return void r.destroy();
    delete q.headers["proxy-connection"];
    const inner = http.request({ port, host: "127.0.0.1", method: q.method, path: pathname + search, headers: q.headers }, (told) => told.pipe(r.writeHead(told.statusCode, told.rawHeaders)));
    inner.on("error", () => r.destroy());
    q.pipe(inner);
  }).on("connect", (_, socket) => socket.destroy());
  const way = { server: `http://127.0.0.1:${await listen(names)}`, bypass: "localhost" };

  let browser;
  const contexts = [];
  w.pages = () => contexts.flatMap((context) => context.pages());
  /** Somebody's browser. `person`: name that access proxy knows, if there is one. */
  w.person = async (person, options) => {
    const isChromium = ENGINE === "chromium";
    // Firefox would ask which program opens a mail link, and no press reaches page until somebody has answered
    const quiet = ENGINE === "firefox" && { firefoxUserPrefs: { "network.protocol-handler.external.mailto": false } };
    browser ??= await engines[ENGINE].launch({ proxy: way, ...quiet, ...(isChromium && { executablePath: process.env.CHROME, args: ["--no-sandbox"] }) });
    const context = await browser.newContext({ ...PHONE, locale: "en-CA", timezoneId: "America/Toronto", reducedMotion: "reduce", ...(isChromium && { permissions: ["clipboard-read", "clipboard-write"] }), ...options });
    await context.addInitScript(steps);
    if (!isChromium) await context.addInitScript(clipboard);
    contexts.push(context);
    context.setDefaultTimeout(LATE);
    context.on("weberror", (e) => w.judge.odd.push(`page of ${person}: ${e.error()}`));
    if (person) await context.addCookies([{ name: "person", value: person, url: w.origin }]);
    return app.person(w, await context.newPage(), person);
  };
  /** Access proxy asks this person to sign in again before anything else. */
  w.signOutOfAccess = (person) => behind.isAskedToSignIn.add(person);
  provider.onAccess = (person) => behind.isAskedToSignIn.delete(person);

  w.stop = async () => {
    await browser?.close();
    child?.kill("SIGKILL");
    await ended;
    agent.destroy();
    for (const server of [proxy, names]) {
      server.closeAllConnections();
      server.close();
    }
    for (const line of lines) line.destroy();
    relay.close();
    provider.stop();
    await app.stop?.(w);
    for (const name of databases) psql("postgres", `DROP DATABASE IF EXISTS ${name} WITH (FORCE)`);
    rmSync(work, { recursive: true, force: true });
  };

  w.judge = app.judge(w);
  provider.isAway = Boolean(app.isProviderAway);
  w.env = { DATABASE_URL: await relayed(app.database), RUST_LOG: "info", ...(await app.env(w)) };
  try {
    if (app.database) w.judge.learn();
    await app.prepare?.(w);
    await w.boot();
  } catch (e) {
    await w.stop();
    throw e;
  }
  return w;
}

export const json = (bytes) => {
  try {
    return JSON.parse(bytes);
  } catch {
    return undefined;
  }
};

const b64 = (value) => Buffer.from(typeof value === "string" || Buffer.isBuffer(value) ? value : JSON.stringify(value)).toString("base64url");

/** OpenID Connect provider that takes nothing on trust, and key set of an access proxy. */
export class Provider {
  /** by name: claims that its tokens hold */
  people = new Map();
  /** seconds that tokens live */
  life = 3600;
  audience = "client-of-tests";
  /** what it was asked wrongly */
  refused = [];
  /** Nobody gets an answer. */
  isAway = false;
  /** Goes into ID tokens, in place of what page asked for. */
  nonce;
  /** Access tokens are for provider alone: nobody else can read them. */
  isOpaque = false;
  #codes = new Map();
  #keys = [];

  constructor(note) {
    this.note = note;
    this.turn();
  }

  /** Signs with another key from now on, and forgets old ones. */
  turn() {
    const { privateKey, publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
    this.#keys = [{ kid: randomUUID(), privateKey, jwk: publicKey.export({ format: "jwk" }) }];
  }

  async start() {
    this.server = http.createServer(PATIENT, (q, r) => (this.isAway ? void q.destroy() : void this.#answer(q, r).catch((e) => r.writeHead(500).end(String(e)))));
    this.issuer = `http://localhost:${await listen(this.server)}`;
  }

  stop() {
    this.server.closeAllConnections();
    this.server.close();
  }

  /** Adds or changes somebody. */
  knows(name, claims) {
    this.people.set(name, { sub: `${name}-0000-4000-8000-000000000000`, email: `${name}@example.org`, ...claims });
  }

  /** As PEM. */
  get publicKey() {
    return createPublicKey(this.#keys[0].privateKey).export({ type: "spki", format: "pem" });
  }

  token(name, claims, { kid = this.#keys[0].kid } = {}) {
    const now = Math.floor(Date.now() / 1000);
    const [{ privateKey }] = this.#keys;
    const all = { iss: this.issuer, aud: this.audience, iat: now, exp: now + this.life, ...this.people.get(name), ...claims };
    const signed = `${b64({ alg: "RS256", kid, typ: "JWT" })}.${b64(all)}`;
    return `${signed}.${createSign("RSA-SHA256").update(signed).sign(privateKey, "base64url")}`;
  }

  /** Tokens in the name of somebody that must open nothing. */
  bad(name) {
    const stranger = new Provider(() => {});
    Object.assign(stranger, { issuer: this.issuer, people: this.people });
    const [{ kid }] = this.#keys, now = Math.floor(Date.now() / 1000);
    const [head, claims, signature] = this.token(name).split(".");
    const byPublicKey = `${b64({ alg: "HS256", kid, typ: "JWT" })}.${claims}`;
    return {
      "nothing": undefined,
      "an empty one": "",
      "no token at all": name,
      "somebody else's key": stranger.token(name),
      "somebody else's key under a known name": stranger.token(name, {}, { kid }),
      "claims changed after signing": [head, b64({ ...JSON.parse(Buffer.from(claims, "base64url")), sub: "someone" }), signature].join("."),
      "no signature": [b64({ alg: "none", kid, typ: "JWT" }), claims, ""].join("."),
      "a signature with the public key": `${byPublicKey}.${createHmac("sha256", this.publicKey).update(byPublicKey).digest("base64url")}`,
      "another application": this.token(name, { aud: "another" }),
      "another issuer": this.token(name, { iss: "https://example.org" }),
      "an old one": this.token(name, { exp: now - 3600 }),
      "no end": this.token(name, { exp: undefined }),
      "no audience": this.token(name, { aud: undefined }),
      "no issuer": this.token(name, { iss: undefined }),
      "nobody": this.token(name, { sub: undefined }),
    };
  }

  async #answer(q, r) {
    const { pathname, searchParams: asked } = new URL(q.url, this.issuer);
    this.note(`provider: ${q.method} ${pathname}`);
    r.setHeader("access-control-allow-origin", "*");
    const say = (status, value) => r.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(value));
    const refuse = (why) => {
      this.refused.push(`${pathname}: ${why}`);
      say(400, { error: "invalid_request", error_description: why });
    };
    /** Page on which person presses own name. */
    const choice = (to) =>
      r.writeHead(200, { "content-type": "text/html" }).end([...this.people.keys()].map((name) => `<a href="${to(name).replaceAll("&", "&amp;")}">${name}</a>`).join("<br>") + `<br><a href="${to("").replaceAll("&", "&amp;")}">Cancel</a>`);
    switch (pathname) {
      case "/.well-known/openid-configuration":
        return say(200, { issuer: this.issuer, authorization_endpoint: `${this.issuer}/authorize`, token_endpoint: `${this.issuer}/token`, jwks_uri: `${this.issuer}/keys` });
      case "/keys": case "/cdn-cgi/access/certs":
        return say(200, { keys: this.#keys.map(({ kid, jwk }) => ({ ...jwk, kid, use: "sig", alg: "RS256" })) });
      case "/access":
        if (!asked.has("as")) return choice((name) => `/access?as=${name}&back=${encodeURIComponent(asked.get("back"))}`);
        this.onAccess(asked.get("as"));
        return r.writeHead(302, { location: asked.get("back"), "set-cookie": `person=${asked.get("as")}; Path=/` }).end();
      case "/authorize": {
        const { client_id, redirect_uri, response_type, code_challenge, code_challenge_method, state, nonce, scope } = Object.fromEntries(asked);
        if (client_id !== this.audience || response_type !== "code" || code_challenge_method !== "S256" || !code_challenge || !state || !scope?.split(" ").includes("openid")) return refuse("not a request that a provider accepts");
        if (redirect_uri !== this.redirect) return refuse(`${redirect_uri} is not registered`);
        if (!asked.has("as")) return choice((name) => `/authorize?${asked}&as=${name}`);
        const back = new URL(redirect_uri);
        back.searchParams.set("state", state);
        if (asked.get("as")) {
          const code = randomUUID();
          this.#codes.set(code, { name: asked.get("as"), code_challenge, nonce, redirect_uri });
          back.searchParams.set("code", code);
        } else {
          back.searchParams.set("error", "access_denied");
          back.searchParams.set("error_description", "The sign-in was cancelled");
        }
        return r.writeHead(302, { location: back.href }).end();
      }
      case "/token": {
        const sent = Object.fromEntries(new URLSearchParams((await buffer(q)).toString()));
        const grant = this.#codes.get(sent.code);
        this.#codes.delete(sent.code);
        if (!grant) return refuse("this code was used before, or never given");
        if (sent.grant_type !== "authorization_code" || sent.client_id !== this.audience || sent.redirect_uri !== grant.redirect_uri) return refuse("not for this client");
        if (createHash("sha256").update(sent.code_verifier ?? "").digest("base64url") !== grant.code_challenge) return refuse("wrong code verifier");
        return say(200, { access_token: this.isOpaque ? randomUUID() : this.token(grant.name), token_type: "Bearer", expires_in: this.life, id_token: this.token(grant.name, { nonce: this.nonce ?? grant.nonce }) });
      }
      default:
        return r.writeHead(404).end();
    }
  }
}
