import { expect, it } from 'vitest';
import { buildShortLink, normalizeOriginalUrl, withoutHttps } from './url';

it('leaves out only what two different links have in common', () => {
    expect(withoutHttps('https://example.com/')).toBe('example.com');
    expect(withoutHttps('https://example.com/a')).toBe('example.com/a');
    expect(withoutHttps('https://example.com/a/')).toBe('example.com/a/');
    expect(withoutHttps('http://example.com/a')).toBe('http://example.com/a');
});

it('copies a link that leads back to its code', () => {
    const codes = ['gh', 'a/b', 'a+b@c', 'a?b', 'a#b', '100%', '//evil.example/x', 'caf\u00e9 \ud83e\udd8a'];
    for (const base of ['https://s.example.com', 'https://s.example.com/']) {
        for (const code of codes) {
            const link = new URL(buildShortLink(code, base)!);
            expect(link.origin).toBe('https://s.example.com');
            expect(link.search + link.hash).toBe('');
            // As redirect server reads it: after first slash, percent-decoded.
            expect(decodeURIComponent(link.pathname.slice(1))).toBe(code);
        }
    }
    expect(buildShortLink('gh', 'https://s.example.com')).toBe('https://s.example.com/gh');
    expect(buildShortLink('gh', 'not a url')).toBeNull();
});

it('completes a destination only when it begins with a host', () => {
    const cases = {
        ' example.com ': 'https://example.com/',
        'example.com/a?b=c.d': 'https://example.com/a?b=c.d',
        'example.com:8080/a': 'https://example.com:8080/a',
        'http://example.com/a': 'http://example.com/a',
        'mailto:ann@example.com': 'mailto:ann@example.com',
        'com.example.app:/open': 'com.example.app:/open',
        'ann@example.com': 'ann@example.com',
        hello: 'hello',
        '': '',
    };
    for (const [typed, sent] of Object.entries(cases)) {
        expect(normalizeOriginalUrl(typed)).toBe(sent);
    }
});
