// Same file in Lynx, Serval and Eider. What every judge does, whatever the app is for: it hears what browsers ask and are
// told, keeps the changes that are under way, and looks for itself what became of them. Whoever made a change is no witness
// of it. The rules are in `judge.mjs`.
import assert from "node:assert/strict";
import http from "node:http";
import { delay, json, until } from "./world.mjs";

const claimsIn = (token) => json(Buffer.from(token?.split(".")[1] ?? "", "base64url"));

/** App adds:
 *    rule(request)              what docs say to it: { statuses, check(got, start), change }
 *    see()                      all that server has, asked as an admin whom nobody else knows
 *    compare(seen, ops, when)   holds that against what was asked and told
 *    made(op, got)              what answer to a change says of it, if anything
 *    settles()                  waits for what trails behind changes, if anything */
export class Hearing {
  /** what must not happen */
  odd = [];
  /** begins of refusals that a test named */
  #expected = [];
  /** People change same things at once: refusal is right if rules say so, though no test named it. */
  isRandom = false;
  /** Database is or was away. */
  mayFail = false;
  /** Server was killed, and nobody has looked yet what it still has. */
  isKilled = false;
  /** Changes since last look. `ok`: undefined if nobody was told, or not yet. `end`: Infinity as long as it may still be made. */
  ops = [];
  /** changes under way, and how many began or ended */
  #open = 0;
  #version = 0;
  #looks = new Set();

  constructor(w, { isOpen = false, mayLackKeys = false } = {}) {
    Object.assign(this, { w, isOpen, mayLackKeys, agent: new http.Agent({ keepAlive: true, maxSockets: 8 }) });
  }

  /** From now on refusals that begin so are right, and lines that server logs with it. */
  expect(...lines) {
    this.#expected.push(...lines);
  }

  says(line) {
    // about machine
    if (/slow statement|exceeded slow threshold/.test(line)) return;
    if (!this.#expected.some((begin) => line.includes(begin))) this.odd.push(`server says: ${line}`);
  }

  /** What token of a request says, if it is good. */
  claims({ headers }) {
    const claims = claimsIn(headers["cf-access-jwt-assertion"] ?? headers.authorization?.replace(/^bearer /i, ""));
    return claims?.exp * 1000 > Date.now() ? claims : undefined;
  }

  /** Server was killed, and runs again: nothing that anyone was told of is lost. */
  async startsAgain() {
    this.isKilled = false;
  }

  asks(request) {
    request.start = performance.now();
    request.isChange = request.path.startsWith("/api/") && request.method !== "GET";
    if (request.isChange) {
      this.#open++;
      this.#version++;
      // others may see it before anyone is told
      const { change } = this.rule(request);
      if (change) this.ops.push((request.op = { ...change, start: request.start, end: Infinity }));
    }
    request.version = this.#version;
  }

  hears(request, status, got) {
    const { method, path, start, isChange, version, sent, op } = request;
    const end = performance.now();
    const isAlone = version === this.#version && this.#open === (isChange ? 1 : 0);
    const line = `${method} ${path}`;
    const { statuses, check } = this.rule(request);
    const isClear = isAlone && !request.isUnsure;
    if (isChange) {
      this.#open--;
      this.#version++;
    }
    // refused, or creation that found its thing there
    if (op && ((status >= 300 && status < 500) || (op.kind === "new" && status === 200))) this.ops.splice(this.ops.indexOf(op), 1);
    if (op && !(status < 300)) op.end = end;
    if (status === undefined) return;
    // page asks for all it needs before it knows that nobody is signed in
    const isNobody = status === 401 && !isChange && !request.headers.authorization && !this.w.isBehindAccess;
    if (status >= 400 && !this.isRandom && !isNobody && !this.#expected.some((begin) => `${status} ${line}`.startsWith(begin))) this.odd.push(`refused: ${status} ${line} ${JSON.stringify(got)}`);
    // what others change meanwhile may decide
    const isRight = statuses.includes(status) || (status === 401 && this.mayLackKeys) || (status === 500 && this.mayFail);
    if (isClear && !isRight) this.odd.push(`${status} instead of ${statuses.join(" or ")}: ${line} ${JSON.stringify(sent ?? "").slice(0, 300)}`);
    if (status >= 400 && path.startsWith("/api/") && typeof got?.error !== "string") this.odd.push(`no reason: ${status} ${line}`);
    if (status >= 300) return;
    // against what was true before it
    if (check && isClear) this.tells(line, () => check(got, start));
    if (op) {
      Object.assign(op, { end, ok: true }, this.made?.(op, got));
      // one that is under way sees this change itself
      if (!this.#open && !this.#looks.size) this.#starts(() => this.#look());
    }
  }

  tells(line, work) {
    try {
      work();
    } catch (e) {
      this.odd.push(`${line}: ${e.message}`);
    }
  }

  #starts(work) {
    const { boots } = this.w;
    const look = work().catch((e) => this.w.isUp && this.w.boots === boots && this.odd.push(String(e.stack ?? e))).finally(() => this.#looks.delete(look));
    this.#looks.add(look);
  }

  /** Holds all that server has against what was asked and told. Later, if something is under way. */
  async #look() {
    for (;;) {
      const version = this.#version;
      // no answer from a server that is not there: whoever starts it sees to a next look
      if (this.#open || !this.w.isUp) return;
      const when = performance.now();
      const seen = await this.see();
      if (version !== this.#version) continue;
      const ops = this.ops;
      // database may still make one that nobody was told of
      this.ops = ops.filter((op) => !op.ok && op.end > when - 5000);
      return this.compare(seen, ops, when);
    }
  }

  /** Asks server itself, not through anyone's page. */
  async get(path) {
    const r = await fetch(`http://127.0.0.1:${this.w.ports.api}/api/${path}`, { headers: this.isOpen ? {} : { authorization: `Bearer ${this.w.provider.token("judge")}`, "cf-access-jwt-assertion": this.w.provider.token("judge") } });
    if ((r.status === 500 && this.mayFail) || (r.status === 401 && this.mayLackKeys)) {
      await delay(100);
      return this.get(path);
    }
    assert.equal(r.status, 200, `judge asked for ${path}`);
    return r.json();
  }

  /** Asks public port as anybody can. Without `status`: no answer. */
  async reads(path, { method = "GET", headers = {} } = {}) {
    const start = performance.now();
    const told = await new Promise((done) => {
      const ask = http.request({ port: this.w.ports.public, host: "127.0.0.1", path, method, headers, agent: this.agent }, async (answer) => {
        const parts = [];
        try {
          for await (const part of answer) parts.push(part);
          done({ status: answer.statusCode, headers: answer.headers, body: Buffer.concat(parts).toString() });
        } catch {
          done();
        }
      });
      ask.on("error", () => done());
      ask.end();
    });
    return { ...told, start, end: performance.now() };
  }

  /** Ends once no change is under way and all were looked at. */
  async rest() {
    await until(() => !this.#open, "an end of all changes");
    while (this.#looks.size) await Promise.all(this.#looks);
    this.#starts(() => this.#look());
    while (this.#looks.size) await Promise.all(this.#looks);
  }

  /** Last word of every test: all is as it was asked for, and still is after a restart. */
  async judge() {
    await this.rest();
    await this.settles?.();
    this.agent.destroy();
    const { code, signal } = await this.w.kill("SIGTERM");
    if (code !== 0) this.odd.push(`the server ended with ${code ?? signal}`);
    await this.w.boot();
    await this.rest();
    await this.settles?.();
    assert.deepEqual(this.odd, []);
    assert.deepEqual(this.w.provider.refused, []);
  }
}
