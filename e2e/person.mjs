// Same file in Lynx, Serval and Eider. Somebody at one tab of a browser. What they do in an app stands in its `app.mjs`.
import assert from "node:assert/strict";
import { ENGINE, LATE, until } from "./world.mjs";

export class Person {
  constructor(w, page, name) {
    Object.assign(this, { w, page, name });
    page.on("console", (line) => line.type() === "error" && page.url().startsWith(w.origin) && !/Failed to load resource|Failed to fetch|Cross-Origin Request Blocked/.test(line.text()) && w.judge.odd.push(`page of ${name} logs: ${line.text()}`));
  }

  async open(place = "/") {
    await this.page.goto(this.w.origin + place);
    await this.rests();
    return this;
  }

  /** Nothing is under way, and nothing waits. */
  async rests() {
    await this.page.waitForFunction(() => !window.isGoing && !document.querySelector("[aria-busy=true], .busy") && document.querySelector("main, .gate, form, h1"), undefined, { timeout: LATE });
    // two frames: what was just told is drawn
    await this.page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    return this;
  }

  /** Second tab of same browser. */
  tab = async () => new this.constructor(this.w, await this.page.context().newPage(), this.name);

  button = (name, within = this.page) => within.getByRole("button", { name, exact: typeof name === "string" });
  link = (name, within = this.page) => within.getByRole("link", { name, exact: typeof name === "string" });
  field = (name) => this.page.getByRole("textbox", { name, exact: true });
  press = (name) => this.button(name).click();
  /** Text that stands on screen. */
  sees = (text) => this.page.getByText(text, { exact: typeof text === "string" }).first().waitFor();

  /** Names of fields that are marked as wrong. */
  wrong = () => this.page.locator("[aria-invalid=true]").evaluateAll((all) => all.map((field) => field.ariaLabel));

  /** Of open menu. */
  items = () => this.page.getByRole("menuitem").allInnerTexts();
  pick = (item) => this.page.getByRole("menuitem", { name: item, exact: true }).or(this.link(item)).click();

  /** Seconds go by for page: it takes an answer of a moment ago for a new one. */
  waits = (seconds) => this.page.evaluate((ms) => {
    const now = Date.now;
    Date.now = () => now() + ms;
  }, seconds * 1000);

  /** What `press` puts there: it holds something else before. */
  async copies(press) {
    if (ENGINE === "chromium") await this.page.evaluate(() => navigator.clipboard.writeText("nothing yet"));
    await press();
    const copied = await until(async () => {
      const text = await this.page.evaluate(() => navigator.clipboard.readText());
      assert.notEqual(text, "nothing yet");
      return text;
    }, "something copied");
    // says so for a moment, then goes
    await this.page.getByRole("menu").waitFor({ state: "detached" });
    return copied;
  }

  /** Asks server as page does. */
  asks = (method, path, body) =>
    this.page.evaluate(async ([method, path, body]) => {
      const r = await fetch(path, { method, headers: { "content-type": "application/json" }, body });
      return [r.status, await r.json()];
    }, [method, path, body && JSON.stringify(body)]);
}
