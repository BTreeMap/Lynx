import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

/** Vite copies `public/` unread: broken file passes typecheck, lint and build. */

const publicDir = fileURLToPath(new URL('../public', import.meta.url));

const svgFiles = readdirSync(publicDir).filter((name) => name.endsWith('.svg'));

const read = (name: string) => readFileSync(`${publicDir}/${name}`, 'utf8');

const commentBodies = (markup: string): readonly string[] =>
    [...markup.matchAll(/<!--([\s\S]*?)-->/g)].map((match) => match[1]);

describe('public/*.svg', () => {
    it('has at least the favicon to check', () => {
        // No files would pass all below.
        expect(svgFiles).toContain('favicon.svg');
    });

    it.each(svgFiles)('%s has no "--" inside a comment', (name) => {
        for (const body of commentBodies(read(name))) {
            expect(body).not.toContain('--');
        }
    });

    it.each(svgFiles)('%s escapes every ampersand', (name) => {
        // Bare `&` breaks XML too.
        const bare = /&(?!(?:[a-zA-Z][a-zA-Z0-9]*|#\d+|#x[0-9a-fA-F]+);)/;
        expect(read(name)).not.toMatch(bare);
    });

    it.each(svgFiles)('%s opens and closes its tags in balance', (name) => {
        const markup = read(name).replace(/<!--[\s\S]*?-->/g, '');
        const opened = [...markup.matchAll(/<([a-zA-Z][\w:-]*)(?:\s[^>]*?)?(\/?)>/g)];
        const closed = [...markup.matchAll(/<\/([a-zA-Z][\w:-]*)\s*>/g)];
        const nonSelfClosing = opened.filter(([, , slash]) => slash !== '/').length;
        expect(nonSelfClosing).toBe(closed.length);
    });
});

const indexHtml = () =>
    readFileSync(fileURLToPath(new URL('../index.html', import.meta.url)), 'utf8');

describe('index.html', () => {
    it('has no "--" inside a comment', () => {
        // HTML allows `--` in comments, spec does not.
        for (const body of commentBodies(indexHtml())) {
            expect(body).not.toContain('--');
        }
    });

    /* Safari before 26 shows no SVG icon. */
    it.each([
        ['ICO fallback', /rel="icon"[^>]*href="\/favicon\.ico"/],
        ['SVG icon', /rel="icon"[^>]*href="\/favicon\.svg"[^>]*type="image\/svg\+xml"/],
        ['Apple touch icon', /rel="apple-touch-icon"[^>]*href="\/apple-touch-icon\.png"/],
        ['web manifest', /rel="manifest"[^>]*href="\/manifest\.webmanifest"/],
    ])('declares the %s', (_label, pattern) => {
        expect(indexHtml()).toMatch(pattern);
    });

    it('ships every icon it declares', () => {
        const declared = [...indexHtml().matchAll(/href="\/([^"]+\.(?:ico|svg|png|json))"/g)].map(
            (match) => match[1],
        );
        expect(declared.length).toBeGreaterThan(0);
        for (const file of declared) {
            expect(readdirSync(publicDir)).toContain(file);
        }
    });
});

it('the drawn face is the icon', () => {
    const face = readFileSync(fileURLToPath(new URL('../src/face.tsx', import.meta.url)), 'utf8');
    const icon = read('favicon.svg');
    const paths = [...face.matchAll(/ d="([^"]+)"/g)].map(([, d]) => d);
    const eyes = [...face.matchAll(/\[([\d.]+), ([\d.]+)\]/g)];
    expect(paths.length).toBeGreaterThan(0);
    expect(eyes).toHaveLength(2);
    for (const d of paths) expect(icon).toContain(`d="${d}"`);
    for (const [, x, y] of eyes) expect(icon).toContain(`cx="${x}" cy="${y}"`);
});
