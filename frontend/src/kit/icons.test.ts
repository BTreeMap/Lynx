import { assert, test } from "vitest";
import { existsSync, readFileSync } from "node:fs";

const at = (path: string) => new URL(`../../${path}`, import.meta.url);
const read = (path: string) => readFileSync(at(path), "utf8");

// Phone draws a letter in place of a missing icon, and nothing else fails.
test("the page offers an icon to every phone and browser", () => {
    const page = read("index.html");
    for (const link of [
        `<link rel="icon" href="/favicon.ico" sizes="32x32" />`,
        `<link rel="icon" href="/favicon.svg" type="image/svg+xml" />`,
        `<link rel="apple-touch-icon" href="/apple-touch-icon.png" />`,
        `<link rel="manifest" href="/manifest.webmanifest" />`,
    ]) assert.ok(page.includes(link), link);

    const { name, icons } = JSON.parse(read("public/manifest.webmanifest")) as { name: string; icons: { src: string; purpose?: string }[] };
    assert.ok(page.includes(`<title>${name}</title>`), name);
    assert.ok(icons.some(({ purpose }) => purpose === "maskable"));
    for (const file of ["/favicon.ico", "/apple-touch-icon.png", ...icons.map(({ src }) => src)]) assert.ok(existsSync(at(`public${file}`)), file);
});

test("the icons are drawn from the mark", () => {
    assert.ok(read("public/favicon.svg").includes(read("icon/mark.svg").trim()), "run src/kit/icons.sh");
});
