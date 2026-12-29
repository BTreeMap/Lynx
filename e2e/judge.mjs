// Rules of Lynx, written from docs/api.md and docs/operations.md, never from server's code. Judge hears what browsers ask and
// are told, and every visit to a link. Each answer must fit what was changed before.
import assert from "node:assert/strict";
import { AT_END, PLACES } from "./app.mjs";
import { Hearing } from "./hearing.mjs";
import { delay, json, until } from "./world.mjs";

export const NOBODY = "00000000-0000-0000-0000-000000000000";
const bytes = (text) => Buffer.byteLength(text ?? "");
const decode = (text) => Buffer.from(text, "base64url").toString();
export const encode = (code) => Buffer.from(code).toString("base64url");
const sameAs = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** Absolute URL, any scheme, visible ASCII. */
export const isDestination = (text) => {
  if (!text || bytes(text) > 65536 || !/^[\t -~]+$/.test(text)) return false;
  // `example.com:80` would parse
  return URL.canParse(text) && !/^[^:]*\.[^:]*:[^/]/.test(text);
};

const newestFirst = (a, b) => b.at - a.at || b.id - a.id;
/** Start of it, in seconds. */
const hourOf = (time) => Math.floor(time / 3600) * 3600;
const dayOf = (time) => Math.floor(time / 86_400) * 86_400;
/** Name of a group: as `Paris, Ile-de-France, FR`. */
const named = (...parts) => (parts.some(Boolean) ? parts.map((part) => part ?? "Unknown").join(", ") : "Unknown");
const NAMES = {
  country: (v) => named(v.country),
  region: (v) => named(v.region, v.country),
  city: (v) => named(v.city, v.region, v.country),
  asn: (v) => named(v.asn && String(v.asn)),
  hour: (v) => String(v.hour),
  day: (v) => String(dayOf(v.hour)),
};

/** ms. Visits are told ten times a second. Busy machine takes longer. */
const ARRIVES = 2000;
/** ms. Older ones are in database, though it was away for a while. */
const SAVED = 10_000;

export class Judge extends Hearing {
  /** by code: what server must have, as of last look */
  links = new Map();
  /** by code: visits that got a redirect, each with its time and place, and how many nobody was told about */
  #visits = new Map();
  /** From before judge came: [{ code, hour, country, region, city, asn, count }] */
  #older = [];
  /** by cursor: last link before it, and which start of server gave it */
  #cursors = new Map();
  /** promoted from command line, by user's id */
  promoted = new Set();
  constructor(w, options) {
    super(w, options);
    if (this.mayLackKeys) this.expect("Could not fetch keys of identity provider", "Authentication failed", "401 ");
  }

  /** What database holds before server runs. */
  learn() {
    const rows = (sql) => json(this.w.psql(`SELECT coalesce(json_agg(row_to_json(r)), '[]') FROM (${sql}) r`));
    const has = (table) => this.w.psql(`SELECT to_regclass('${table}') IS NOT NULL`) === "t";
    const history = rows("SELECT * FROM url_history ORDER BY changed_at DESC, id DESC");
    for (const u of rows("SELECT * FROM urls")) {
      const past = history.filter((e) => e.short_code === u.short_code).map((e) => ({ url: e.historic_url, by: e.changed_by, at: e.changed_at }));
      this.links.set(u.short_code, { code: u.short_code, id: u.id, at: u.created_at, url: u.original_url, by: u.created_by, active: u.is_active, history: past });
      this.#visits.set(u.short_code, { times: [], told: [], unsure: 0, before: u.clicks });
    }
    for (const { user_id } of rows(has("admin_users") ? "SELECT * FROM admin_users" : "SELECT * FROM users WHERE promoted_at IS NOT NULL")) this.promoted.add(user_id);
    this.#learnVisits(has("visits") ? "visits" : "analytics");
  }

  #learnVisits(table = "visits") {
    // earlier releases wrote this where `analytics prune` had dropped a detail
    const known = (name) => (name === "<dropped>" ? undefined : name ?? undefined);
    this.#older = json(this.w.psql(`SELECT coalesce(json_agg(row_to_json(v)), '[]') FROM ${table} v`)).map((v) =>
      ({ code: v.short_code, hour: v.time_bucket, country: known(v.country_code), region: known(v.region), city: known(v.city), asn: v.asn ?? undefined, count: v.visit_count }));
  }

  /** Who asks, as docs/operations.md has it. */
  #caller(request) {
    if (this.isOpen) return { id: NOBODY, isAdmin: true };
    const claims = this.claims(request);
    if (!claims) return undefined;
    const says = claims.is_admin ?? claims.roles ?? claims.role;
    return { id: claims.sub, email: claims.email, isAdmin: says === true || [says].flat().some((role) => /^admin$/i.test(role)) || this.promoted.has(claims.sub) };
  }

  made = (op, got) => op.kind === "new" && { code: got.short_code, id: got.id, at: got.created_at };

  /** Links as they must be now, but for `mine`, or undefined if order of changes is not known. */
  #now(mine) {
    const now = new Map(this.links);
    let last;
    for (const op of this.ops.filter((op) => op !== mine).sort((a, b) => a.start - b.start)) {
      if (!op.ok || (last && last.end > op.start)) return undefined;
      last = op;
      const link = now.get(op.code);
      if (op.kind === "new") now.set(op.code, { code: op.code, id: op.id, at: op.at, url: op.value, by: op.by, active: true, history: [] });
      else if (op.kind === "active") now.set(op.code, { ...link, active: op.value });
      else if (op.value !== link.url) now.set(op.code, { ...link, url: op.value, history: [{ url: link.url, by: op.by }, ...link.history] });
    }
    return now;
  }

  /** What docs say to a request: which statuses, what is in answer, what changes. */
  rule(request) {
    const { method, path, sent } = request;
    const now = this.#now(request.op);
    if (!now) request.isUnsure = true;
    const links = now ?? this.links;
    const { pathname, searchParams: asked } = new URL(path, "http://x");
    const ok = (check, change) => ({ statuses: [200], check, change });
    const no = (...statuses) => ({ statuses });
    if (!pathname.startsWith("/api/")) return { statuses: [200, 304] };
    if (/^\/api\/(health|auth\/mode)$/.test(pathname)) return ok();
    const me = this.#caller(request);
    if (!me) return no(401);
    const [kind, second, verb] = pathname.slice(5).split("/");
    if (kind === "user") return ok((got) => assert.deepEqual(got, { user_id: me.id, ...(me.email && { email: me.email }), is_admin: me.isAdmin }));

    if (kind === "urls" && (!second || second === "search")) {
      if (method === "GET") {
        const filter = this.#filter(asked, second);
        if (!filter || this.#isStale(asked.get("cursor"))) return no(400);
        return ok((got, when) => this.#isPage(got, when, asked, [...links.values()].filter((link) => (me.isAdmin || link.by === me.id) && filter(link))));
      }
      const url = sent?.url?.trim(), wanted = sent?.custom_code?.trim() || undefined;
      const bad = !isDestination(url) || bytes(wanted) > 256 || wanted?.includes("\0") || wanted?.split("/").some((part) => /^\.\.?$/.test(part));
      const there = links.get(wanted);
      // same request again finds what first one made
      const isAgain = there?.by === me.id && there.url === url && there.active;
      const change = bad ? undefined : { kind: "new", code: wanted, value: url, by: me.id };
      const check = (got) => {
        if (wanted) assert.equal(got.short_code, wanted);
        else assert.match(got.short_code, /^[A-Za-z\d]{3,}$/);
        assert.deepEqual([got.original_url, got.created_by, got.clicks, got.is_active], [url, me.id, 0, true]);
      };
      if (isAgain) return ok((got, when) => this.#isLink(got, when, there), change);
      return { statuses: bad ? [400] : there ? [409] : [201], check, change };
    }

    const code = decode(second);
    const link = links.get(code);
    if (kind === "analytics") {
      if (!link) return no(404);
      if (link.by !== me.id && !me.isAdmin) return no(403);
      return ok((got, when) => {
        this.#clicksFit(link.code, got.clicks, when);
        if (this.w.env.ANALYTICS_ENABLED === "true") this.#visitsFit(link.code, got, when, asked, second && verb ? asked.get("group_by") ?? "country" : undefined);
      });
    }
    const isBad = method === "PATCH" && !isDestination(sent?.url?.trim());
    const change = isBad ? undefined : method === "PATCH" ? { kind: "url", code, value: sent.url.trim(), by: me.id } : /activate$/.test(verb) ? { kind: "active", code, value: verb === "reactivate" } : undefined;
    const refusals = [];
    if (isBad) refusals.push(400);
    if (!link) refusals.push(404);
    if (/activate$/.test(verb) ? !me.isAdmin : link && link.by !== me.id && !me.isAdmin) refusals.push(403);
    if (refusals.length) return { statuses: refusals, change };
    if (method === "PATCH") return ok((got, when) => this.#isLink(got, when, { ...link, url: sent.url.trim() }), change);
    if (verb === "history") return ok((got) => assert.deepEqual(got.map((e) => [e.historic_url, e.changed_by]), link.history.map((e) => [e.url, e.by])));
    return ok(verb ? undefined : (got, when) => this.#isLink(got, when, link), change);
  }

  /** Undefined: server must refuse to search. */
  #filter(asked, isSearch) {
    if (!isSearch) return () => true;
    const at = (name) => (asked.get(name) ? Number(asked.get(name)) : undefined);
    const q = asked.get("q")?.trim() || undefined, by = asked.get("created_by") || undefined, active = asked.get("is_active") || undefined;
    const [from, to] = [at("created_from"), at("created_to")];
    if ([q, by, active, from, to].every((each) => each === undefined) || bytes(q) > 1024 || q?.includes("\0")) return undefined;
    return (link) =>
      (!q || link.code.includes(q) || link.url.toLowerCase().includes(q.toLowerCase())) && (!by || link.by === by) &&
      (!active || String(link.active) === active) && (from === undefined || link.at >= from) && (to === undefined || link.at < to);
  }

  /** Without a fixed secret, places in lists are lost with the server that gave them. */
  #isStale(cursor) {
    return cursor && !this.w.env.LYNX_SERVER_SECRET && this.#cursors.get(cursor)?.boots !== this.w.boots;
  }

  #isPage(got, when, asked, links) {
    const limit = Math.min(1000, Math.max(1, Number(asked.get("limit") ?? 50))), after = this.#cursors.get(asked.get("cursor"))?.last;
    // cursor of another server that judge knows nothing about
    if (asked.get("cursor") && !after) return;
    const all = links.sort(newestFirst).filter((link) => !after || newestFirst(after, link) < 0);
    const items = got.urls ?? got.items;
    assert.deepEqual(items.map((item) => item.short_code), all.slice(0, limit).map((link) => link.code));
    assert.equal(got.has_more, all.length > limit);
    assert.equal(Boolean(got.next_cursor), got.has_more);
    items.forEach((item, i) => this.#isLink(item, when, all[i]));
    if (got.next_cursor) this.#cursors.set(got.next_cursor, { last: all[limit - 1], boots: this.w.boots });
  }

  #isLink(got, when, { id, code, url, by, at, active }) {
    assert.deepEqual([got.short_code, got.original_url, got.created_by, got.is_active], [code, url, by, active]);
    if (id !== undefined) assert.deepEqual([got.id, got.created_at], [id, at]);
    this.#clicksFit(code, got.clicks, when);
  }

  /** As told to somebody who asked at `when`. Dashboard trails visits by a moment. For a blink it has those that are being saved
   * twice, from database and as waiting. `clicksAreIn` forgives neither. */
  #clicksFit(code, clicks, when) {
    const { times = [], unsure = 0, before = 0, told = [] } = this.#visits.get(code) ?? {};
    const old = times.filter(({ end }) => end < when - ARRIVES).length, all = times.length;
    const twice = this.#saves ? times.filter(({ end }) => end >= when - SAVED).length : 0;
    assert.ok(clicks >= before + (this.isKilled ? 0 : old) && clicks <= before + all + twice + unsure, `${code} has ${clicks} clicks, not ${before} + ${old} to ${all} + ${twice} + ${unsure}`);
    if (this.#saves) return;
    const most = Math.max(0, ...told.filter(({ end }) => end < when).map((each) => each.clicks));
    assert.ok(clicks >= most, `${code} has ${clicks} clicks, and had ${most} before`);
    told.push({ clicks, end: performance.now() });
  }

  /** Whether counts go to database while server runs. */
  get #saves() {
    return Number(this.w.env.CACHE_FLUSH_INTERVAL_SECS) < AT_END;
  }

  /** Visits of a link by group, at least and at most, as told to somebody who asked at `when`. */
  #groups(code, name, when, from = -Infinity, to = Infinity) {
    const least = {}, most = {};
    const add = (sums, visit, count) => (sums[name(visit)] = (sums[name(visit)] ?? 0) + count);
    for (const visit of this.#older) if (visit.code === code && visit.hour >= from && visit.hour <= to) for (const sums of [least, most]) add(sums, visit, visit.count);
    for (const { start, end, at, from: headers } of this.#visits.get(code)?.times ?? []) {
      const isNew = end >= when - ARRIVES;
      // began in one hour and ended in next: may count in either
      const hours = new Set([hourOf(at), hourOf(at - (end - start) / 1000)]);
      for (const hour of hours) {
        const visit = { ...PLACES[headers["cf-connecting-ip"]], hour };
        if (hour < from || hour > to) continue;
        add(most, visit, end >= when - SAVED && this.#saves ? 2 : 1);
        if (hours.size === 1 && !isNew && !this.isKilled) add(least, visit, 1);
      }
    }
    return [least, most];
  }

  #visitsFit(code, got, when, asked, by) {
    const number = (name) => (asked.has(name) ? Number(asked.get(name)) : undefined);
    const name = by ? NAMES[by] : (v) => [v.hour, NAMES.city(v), v.asn].join();
    const [least, most] = this.#groups(code, name, when, number("start_time"), number("end_time"));
    const { unsure = 0 } = this.#visits.get(code) ?? {};
    const told = {};
    const all = got.aggregates?.map((sum) => [sum.dimension, sum.visit_count]) ??
      got.entries.map((e) => [name({ hour: e.time_bucket, country: e.country_code ?? undefined, region: e.region ?? undefined, city: e.city ?? undefined, asn: e.asn ?? undefined }), e.visit_count]);
    for (const [group, count] of all) {
      told[group] = (told[group] ?? 0) + count;
      assert.ok(count <= (most[group] ?? 0) + unsure, `${code} has ${count} visits of ${group}, not ${most[group] ?? 0}`);
    }
    if (all.length === (number("limit") ?? 100)) return;
    for (const [group, count] of Object.entries(least)) assert.ok((told[group] ?? 0) >= count, `${code} has ${told[group] ?? 0} visits of ${group}, not ${count}`);
  }

  /** Follows a link as a visitor. `from`: headers. */
  async visit(code, { from = { "cf-connecting-ip": "192.0.2.1" }, method = "GET", raw } = {}) {
    while (this.isKilled) await delay(5);
    const answer = await this.reads(raw ?? `/${encodeURIComponent(code)}`, { method, headers: from });
    const told = { ...answer, location: answer.headers?.location };
    this.visited(code, { ...told, from });
    return told;
  }

  /** What a visitor was told must have been true at some moment of the visit. */
  visited(code, { status, location, start, end, from }) {
    const seen = this.#visits.get(code) ?? { times: [], told: [], unsure: 0, before: 0 };
    this.#visits.set(code, seen);
    if (status === undefined) return void seen.unsure++;
    const base = this.links.get(code), ops = this.ops.filter((op) => op.code === code && op.start <= end);
    const possible = (kind, first) => {
      const all = [...(first === undefined ? [] : [{ value: first, start: -1, end: -1 }]), ...ops.filter((op) => op.kind === kind || op.kind === "new")];
      return all.filter((a) => !all.some((b) => b.ok && b.start > a.end && b.end < start)).map((op) => (kind === "active" && op.kind === "new" ? true : op.value));
    };
    const urls = possible("url", base?.url), actives = possible("active", base?.active);
    const isNew = !base && !ops.some((op) => op.kind === "new" && op.ok && op.end < start);
    const isRight = status >= 301 && status <= 308 ? urls.includes(location) && actives.includes(true) : status === 410 ? actives.includes(false) : status === 404 ? isNew : status === 500 && this.mayFail;
    if (!isRight) this.odd.push(`visit to ${code}: ${status} ${location ?? ""}, which was not true then. True: ${urls.join(" or ") || "no link"}, active ${actives.join(" or ")}`);
    if (status >= 301 && status <= 308) seen.times.push({ start, end, at: Date.now() / 1000, from });
  }

  async #all() {
    const all = [];
    for (let cursor = ""; ; ) {
      const { urls, next_cursor } = await this.get(`urls?limit=1000${cursor}`);
      all.push(...urls);
      if (!next_cursor) return all;
      cursor = `&cursor=${encodeURIComponent(next_cursor)}`;
    }
  }

  async see() {
    const links = await this.#all(), changed = new Set(this.ops.map((op) => op.code)), histories = new Map();
    for (const { short_code: code } of links) if (changed.has(code) || !this.links.has(code)) histories.set(code, await this.get(`urls/${encode(code)}/history`));
    return { links, histories };
  }

  async compare({ links, histories }, ops, when) {
    const known = new Set(links.map((link) => link.short_code));
    for (const code of this.links.keys()) if (!known.has(code)) this.odd.push(`${code} is gone`);
    for (const op of ops) if (op.kind === "new" && op.ok && !known.has(op.code)) this.odd.push(`${op.code} was created and is not there`);
    const now = new Map();
    for (const link of links) now.set(link.short_code, this.#explain(link, when, histories.get(link.short_code), ops));
    this.links = now;
    // each core of public port has copies of its own
    for (const code of new Set(ops.map((op) => op.code))) if (code !== undefined && known.has(code)) for (let i = 0; i < 4; i++) await this.visit(code);
  }

  /** Every step from what link was to what it is needs a request, in an order that could have been. */
  #explain(got, when, history, ops) {
    const code = got.short_code;
    const odd = (what) => this.odd.push(`${code} ${what}`);
    let base = this.links.get(code);
    const mine = ops.filter((op) => op.code === code || (op.code === undefined && !op.ok && op.value === got.original_url));
    if (!base) {
      // several may have asked, one got it
      const first = history?.at(-1)?.historic_url ?? got.original_url;
      const made = mine.find((op) => op.kind === "new" && op.value === first && op.by === got.created_by);
      if (!made) odd(`is there, and nobody asked for it: ${JSON.stringify(got)}`);
      base = { code, id: got.id, at: got.created_at, url: made?.value, by: made?.by, active: true, history: [] };
      if (Math.abs(got.created_at - Date.now() / 1000) > 120) odd(`says it was created at ${got.created_at}`);
    }
    const link = { ...base, url: got.original_url, active: got.is_active };
    if (!sameAs([base.id, base.at, base.by], [got.id, got.created_at, got.created_by])) odd(`is another link now: ${JSON.stringify([base.id, base.at, base.by])}, ${JSON.stringify(got)}`);
    const edits = mine.filter((op) => op.kind === "url");
    if (history) {
      link.history = history.map((e) => ({ url: e.historic_url, by: e.changed_by, at: e.changed_at }));
      const added = link.history.slice(0, link.history.length - base.history.length).reverse();
      if (!sameAs(link.history.slice(added.length), base.history)) odd(`has another past: ${JSON.stringify(link.history)}, not ${JSON.stringify(base.history)}`);
      let now = base.url, last;
      const left = new Set(edits);
      for (const [i, step] of added.entries()) {
        const next = added[i + 1]?.url ?? link.url;
        if (step.url !== now) odd(`led to ${now}, and its history says ${step.url}`);
        const op = [...left].find((each) => each.value === next && each.by === step.by && !(last && each.end < last.start));
        if (!op) odd(`leads to ${next} by ${step.by}, and nobody asked for it then`);
        left.delete(op);
        [now, last] = [next, op];
      }
      if (now !== link.url) odd(`leads to ${link.url}, and nobody asked for it`);
      // to where it led already = no change
      const steps = new Set([base.url, ...added.map((step) => step.url), link.url]);
      for (const op of left) if (op.ok && !(steps.has(op.value) && edits.length > added.length)) odd(`never led to ${op.value}, though someone was told so`);
    } else if (!sameAs(link.url, base.url)) odd(`leads to ${link.url}, not ${base.url}`);
    const switches = [{ value: base.active, start: -1, end: -1 }, ...mine.filter((op) => op.kind === "active")];
    if (!switches.filter((a) => !switches.some((b) => b.ok && b.start > a.end)).some(({ value }) => value === got.is_active)) odd(`is ${got.is_active ? "" : "not "}active`);
    this.tells(code, () => this.#clicksFit(code, got.clicks, when));
    return link;
  }

  /** After that, all clicks must be there, each once. */
  async clicksAreIn() {
    await until(async () => {
      for (const { short_code: code, clicks } of await this.#all()) {
        const { times = [], unsure = 0, before = 0 } = this.#visits.get(code) ?? {};
        assert.ok(clicks >= before + (this.isKilled ? 0 : times.length) && clicks <= before + times.length + unsure, `${code} has ${clicks} clicks, not ${before} + ${times.length}`);
      }
      return true;
    }, "all clicks");
  }

  /** Server was killed, and runs again: clicks that it had not saved are lost, others not. Counts from here on are exact again. */
  async startsAgain() {
    const now = performance.now();
    for (const { short_code: code, clicks } of await this.#all()) {
      const seen = this.#visits.get(code);
      if (!seen) continue;
      const saved = seen.times.filter(({ end }) => end < now - SAVED).length;
      if (clicks < seen.before + saved || clicks > seen.before + seen.times.length + seen.unsure) this.odd.push(`${code} has ${clicks} clicks after a kill, not ${seen.before} + ${saved} to ${seen.times.length} + ${seen.unsure}`);
      Object.assign(seen, { times: [], told: [], unsure: 0, before: clicks });
    }
    if (this.w.env.ANALYTICS_ENABLED === "true") this.#learnVisits();
    this.isKilled = false;
  }

  settles = () => this.clicksAreIn();

  clicks = (code) => this.#visits.get(code).before + this.#visits.get(code).times.length;
}

export { delay };
