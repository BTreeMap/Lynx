// Same file in Lynx, Serval and Eider. Random use: people press what is on their screens and type what they have at hand,
// all at once, while answers get lost, the database goes away and the server is killed. Nobody knows what they will do, so
// nothing here says what is right: the judge does.
//
//   SEED      number that decides what is tried (default: another one each time, printed)
//   SECONDS   of use (default 40)
import { LATE, delay } from "./world.mjs";

/** Same seed, same choices. Mulberry32. */
export const chooser = (seed) => {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
  const upTo = (n) => Math.floor(next() * n);
  return { next, upTo, one: (list) => list[upTo(list.length)], may: (share) => next() < share };
};

const PRESSABLE = "button:visible, a[href]:visible, [role=menuitem]:visible, summary:visible";
const TYPEABLE = "input:visible, textarea:visible";
/** ms. Whatever is gone by now was not to be pressed. */
const SOON = { timeout: 400 };

/** Presses, types, goes back or reloads, once. `words`: what people type into field of this name. */
async function act(tab, choose, words) {
  const { page } = tab;
  const pick = async (selector) => {
    const all = page.locator(selector);
    const count = await all.count();
    return count ? all.nth(choose.upTo(count)) : undefined;
  };
  const what = choose.next();
  if (what < 0.62) {
    const thing = await pick(PRESSABLE);
    if (!thing) return "sees nothing to press";
    const name = await thing.evaluate((e) => `${e.role ?? e.tagName} ${e.ariaLabel ?? e.innerText.slice(0, 40)}`, undefined, SOON);
    await thing.click(SOON);
    return `presses ${name}`;
  }
  if (what < 0.92) {
    const field = await pick(TYPEABLE);
    if (!field) return "sees nothing to fill in";
    const word = choose.one(words(await field.evaluate((e) => e.ariaLabel ?? e.name, undefined, SOON)));
    await field.fill(word, SOON);
    if (choose.may(0.5)) await field.press(choose.one(["Enter", "Enter", "Enter", "Escape", "Tab"]), SOON);
    return `types ${word.slice(0, 40)}`;
  }
  if (what < 0.96) {
    await page.reload();
    return "reloads";
  }
  await (choose.may(0.8) ? page.goBack({ timeout: 2000 }) : page.goForward({ timeout: 2000 }));
  return "goes back or forward";
}

/** `tabs`: open pages, each acts for itself. `deeds`: what people come for, by name; half of what they do is that. `beside`: what
 * else goes on, each over and over. Ends once all are done. */
export async function wander(w, { tabs, words, deeds, beside = [], home, incidents = [] }) {
  const seed = Number(process.env.SEED ?? Math.floor(Math.random() * 2 ** 32)), seconds = Number(process.env.SECONDS ?? 40);
  console.error(`SEED=${seed} SECONDS=${seconds}`);
  // Before each step, Playwright waits for a document that is on its way. In Firefox it waits for ever once somebody has gone back just
  // as a download began. App is one document: no step needs that wait.
  process.env.PLAYWRIGHT_SKIP_NAVIGATION_CHECK = "1";
  const end = Date.now() + seconds * 1000;
  let acts = 0;
  /** On another site, or on browser's own page because server did not answer. */
  const isAway = async ({ page }) => !page.url().startsWith(w.origin) || !(await page.locator("#root").count());
  const lives = tabs.map(async (tab, i) => {
    const choose = chooser(seed + i);
    tab.page.setDefaultTimeout(1500);
    while (Date.now() < end) {
      const name = choose.one(Object.keys(deeds));
      const doing = choose.may(0.5) ? deeds[name](tab, choose).then(() => name) : act(tab, choose, words);
      const did = await doing.catch((e) => `finds that gone: ${String(e.message).split("\n")[0].slice(0, 80)}`);
      w.note(`tab ${i + 1} (${tab.name}) ${did}`);
      acts++;
      // link of page opens beside it, and other sites are not of interest
      for (const other of tab.page.context().pages()) if (!tabs.some(({ page }) => page === other)) await other.close().catch(() => {});
      if (await isAway(tab).catch(() => false)) await home(tab).catch(() => {});
      await delay(choose.upTo(120));
    }
  });
  const others = beside.map(async (work, i) => {
    const choose = chooser(seed + 1000 + i);
    while (Date.now() < end) await work(choose);
  });
  const trouble = (async () => {
    const choose = chooser(seed + 2000);
    while (incidents.length) {
      await delay(500 + choose.upTo(4000));
      if (Date.now() > end - 1000) return;
      const { name, happen } = choose.one(incidents);
      w.note(`now: ${name}`);
      await happen(choose);
    }
  })();
  await Promise.all([...lives, ...others, trouble]);
  w.loseNothing();
  for (const tab of tabs) {
    tab.page.setDefaultTimeout(LATE);
    if (await isAway(tab)) await home(tab);
  }
  console.error(`${acts} actions`);
}

/** What can break in all of them. Whatever it breaks is mended when it ends. */
export const INCIDENTS = (w, { loses }) => [
  { name: "an answer gets lost", happen: async (choose) => w.lose(loses, { isSilent: choose.may(0.5) }) },
  { name: "everything is slow", happen: async (choose) => ((w.lag = 300 + choose.upTo(900)), await delay(3000), (w.lag = 0)) },
  { name: "the database is away", happen: async (choose) => (w.cutDatabase(), await delay(choose.upTo(2500)), w.mendDatabase()) },
  { name: "the server restarts", happen: async () => (await w.kill("SIGTERM"), await w.boot()) },
  { name: "the server is killed", happen: async () => (await w.kill(), await w.boot(), await w.judge.startsAgain()) },
];
