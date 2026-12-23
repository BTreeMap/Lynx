import { expect, it } from 'vitest';
import { withoutHttps } from './url';

it('leaves out only what two different links have in common', () => {
    expect(withoutHttps('https://example.com/')).toBe('example.com');
    expect(withoutHttps('https://example.com/a')).toBe('example.com/a');
    expect(withoutHttps('https://example.com/a/')).toBe('example.com/a/');
    expect(withoutHttps('http://example.com/a')).toBe('http://example.com/a');
});
