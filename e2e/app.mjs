// What `world.mjs` needs to know of Lynx, and what a person does on its page.
//
//   LYNX   server binary (default target/release/lynx)
import assert from "node:assert/strict";
import http from "node:http";
import { resolve } from "node:path";
import { Judge } from "./judge.mjs";
import { Person } from "./person.mjs";
import { until } from "./world.mjs";

/** Where short links live, and a site that they lead to. Only on this machine. */
export const SHORT = "http://go.example.com";
export const SITE = "http://www.example.com";

const geoip = (name) => resolve("tests/geoip", name);
/** Clicks by place. Places are those of MaxMind's test files, address comes as from Cloudflare. */
export const WITH_PLACES = {
  ANALYTICS_ENABLED: "true", ANALYTICS_TRUSTED_PROXY_MODE: "cloudflare",
  ANALYTICS_GEOIP_CITY_DB_PATH: geoip("GeoIP2-City-Test.mmdb"), ANALYTICS_GEOIP_ASN_DB_PATH: geoip("GeoLite2-ASN-Test.mmdb"),
};
/** Counts go to database this often, in seconds. */
export const saves = (every) => ({ CACHE_FLUSH_INTERVAL_SECS: `${every}`, ANALYTICS_FLUSH_INTERVAL_SECS: `${every}` });
/** Only when server stops, as it is unless a test says otherwise. Then no answer may take back a count that another one told. */
export const AT_END = 3600;
export const PLACES = {
  "81.2.69.142": { country: "GB", region: "England", city: "London" },
  "89.160.20.112": { country: "SE", region: "\u00d6sterg\u00f6tland County", city: "Link\u00f6ping", asn: 29518 },
  "2001:218::1": { country: "JP" },
  "1.128.0.1": { asn: 1221 },
  "192.0.2.1": {},
};

/** `mode`: how people sign in. `env`: other settings. `database`: file that fills it before server runs. `isProviderAway`: when server starts. */
export const lynx = ({ mode = "cloudflare", env = {}, database, isProviderAway } = {}) => ({
  database,
  isProviderAway,
  binary: resolve(process.env.LYNX ?? "target/release/lynx"),
  ready: { api: /API server listening on http:\/\/\S+:(\d+)/, public: /Redirect server listening on http:\/\/\S+:(\d+)/ },
  isBehindAccess: () => mode === "cloudflare",
  judge: (w) => new Judge(w, { isOpen: mode === "none", mayLackKeys: isProviderAway }),
  names: (w) => [`MAP go.example.com:80 127.0.0.1:${w.front.address().port}`, `MAP www.example.com:80 127.0.0.1:${w.site.address().port}`],
  person: (w, page, name) => new LynxPerson(w, page, name),
  async env(w) {
    const { provider } = w;
    provider.knows("ann", { sub: "a11ce000-1111-4111-8111-111111111111" });
    provider.knows("joe", { sub: "70e00000-2222-4222-8222-222222222222" });
    provider.knows("root", { sub: "70070000-3333-4333-8333-333333333333", is_admin: true });
    provider.knows("judge", { sub: "70d6e000-4444-4444-8444-444444444444", is_admin: true });
    provider.redirect = `${w.origin}/auth/callback`;
    // as a tunnel in front of public port does: same address after a restart
    w.front = http.createServer((q, r) => {
      const start = performance.now(), code = decodeURIComponent(q.url.slice(1).split("?")[0]);
      q.headers["cf-connecting-ip"] ??= "192.0.2.1";
      const ask = http.request({ port: w.ports.public, host: "127.0.0.1", method: q.method, path: q.url, headers: q.headers }, (answer) => {
        if (code && code !== "favicon.ico") w.judge.visited(code, { status: answer.statusCode, location: answer.headers.location, start, end: performance.now(), from: q.headers });
        r.writeHead(answer.statusCode, answer.headers);
        answer.pipe(r);
      });
      ask.on("error", () => r.destroy());
      q.pipe(ask);
    }).listen(0, "127.0.0.1");
    w.site = http.createServer((q, r) => r.writeHead(200, { "content-type": "text/html" }).end(`<title>site</title>${q.url.replaceAll("<", "&lt;")}`)).listen(0, "127.0.0.1");
    await until(() => w.front.address() && w.site.address());
    const signIn = {
      cloudflare: { CLOUDFLARE_TEAM_DOMAIN: provider.issuer, CLOUDFLARE_AUDIENCE: provider.audience },
      oauth: { OAUTH_ISSUER_URL: provider.issuer, OAUTH_CLIENT_ID: provider.audience, OAUTH_REDIRECT_URI: provider.redirect },
      none: {},
    };
    return {
      API_ADDR: "127.0.0.1:0", REDIRECT_ADDR: "127.0.0.1:0", REDIRECT_BASE_URL: SHORT, REDIRECT_STATUS_CODE: "307",
      LYNX_SERVER_SECRET: "a secret for tests only, 32 characters or more", AUTH_MODE: mode, ...signIn[mode], ...saves(AT_END), ...env,
    };
  },
  stop(w) {
    for (const server of [w.front, w.site]) server.closeAllConnections(), server.close();
  },
});

/** For tests that are same in every app. */
export const app = lynx;

/** One tab of somebody. */
class LynxPerson extends Person {
  /** From any page. */
  async goesHome() {
    await this.link("Lynx").click();
    await this.button(/^(Create|New link)$/).waitFor();
  }

  async create(destination, code) {
    if (await this.button("New link").isVisible()) await this.press("New link");
    await this.field("Destination").fill(destination);
    if (code !== undefined) await this.field("Short code").fill(code);
    await this.press("Create");
  }

  /** ... and it is there. Returns its code. */
  async creates(destination, code) {
    await this.create(destination, code);
    const made = this.page.locator(".made, .head").first();
    await this.button("New link").waitFor();
    return (await made.innerText()).match(/go\.example\.com\/(\S+)/)?.[1];
  }

  /** Link's form is open. */
  async edits(destination) {
    const form = this.page.locator("form").filter({ has: this.button("Save") });
    await form.getByRole("textbox", { name: "Destination" }).fill(destination);
    await this.press("Save");
  }

  row = (code) => this.page.locator("li.row").filter({ has: this.page.getByText(code, { exact: true }) });

  /** [code, destination or "Inactive", clicks] as they stand there, from top. */
  async rows() {
    await this.rests();
    return this.page.locator("li.row").evaluateAll((all) => all.map((row) => [...row.querySelectorAll(".what > :first-child, .what > :nth-child(2), .count")].map((e) => e.innerText)));
  }

  /** Page comes to list these, from top: codes, or [code, destination or "Inactive"]. */
  lists = (expected) =>
    until(async () => {
      const rows = await this.rows();
      assert.deepEqual(rows.map(([code, second]) => (Array.isArray(expected[0]) ? [code, second] : code)), expected);
      return true;
    }, "list");

  /** Link's page comes to remember these: [destination, whether link leads there now], newest first. */
  remembers = (expected) => until(async () => assert.deepEqual(await this.history(), expected) ?? true, "history");

  /** Link's page comes to show these clicks: { name: how many }. */
  counts = (by, expected) => until(async () => assert.deepEqual(Object.fromEntries(await this.bars(by)), expected) ?? true, `clicks by ${by}`);

  async history() {
    await this.rests();
    return this.page.locator("li.time").evaluateAll((all) => all.map((entry) => [entry.querySelector("p").innerText, !entry.querySelector("button[aria-label^=Restore]")]));
  }

  /** Who chose each of them: begin of id, or nothing for oneself. */
  choosers = () => this.page.locator("li.time").evaluateAll((all) => all.map((entry) => entry.innerText.match(/ by\s+(\w+)/)?.[1] ?? ""));

  /** [name, clicks] of clicks by country, region and so on, on link's page. */
  async bars(by) {
    await this.press(by);
    await this.rests();
    return this.page.locator("ul.bars li.bar").evaluateAll((all) => all.map((bar) => [bar.querySelector(".cut").innerText, Number(bar.querySelector(".count").innerText)]));
  }

  async choose(code, item) {
    await this.button(`More for ${code}`).click();
    await this.pick(item);
  }

  /** List has what judge knows, once page is opened anew. */
  async agrees() {
    await this.open();
    const { sub, is_admin } = this.w.provider.people.get(this.name);
    const mine = [...this.w.judge.links.values()].filter((link) => is_admin || this.w.judge.promoted.has(sub) || link.by === sub);
    const expected = mine.sort((a, b) => b.at - a.at || b.id - a.id).slice(0, 50).map((link) => [link.code, link.active ? link.url.replace(/^https:\/\/([^/]+)\/$/, "$1").replace(/^https:\/\//, "") : "Inactive"]);
    await this.lists(expected);
  }
}
