import { decodeBase64UrlToUtf8, encodeUtf8Base64Url } from '../lib/base64';

const ensureTrailingSlash = (value: string) => (value.endsWith('/') ? value : `${value}/`);

const envRedirectBase = ((raw: string | undefined): string | undefined => {
    const trimmed = raw?.trim();
    return trimmed ? trimmed : undefined;
})(import.meta.env.VITE_REDIRECT_URL);

/** `null`: no base known. Callers show something else. */
export const buildShortLink = (code: string, candidateBase?: string | null): string | null => {
    const base = (candidateBase ?? '').trim() || envRedirectBase;
    if (!base) {
        return null;
    }

    try {
        // Not `new URL(code, base)`: `a?b` would lose its end, `//host` would leave site.
        const path = encodeURI(code).replace(/[?#]/g, encodeURIComponent);
        return ensureTrailingSlash(new URL(base).toString()) + path;
    } catch (error) {
        console.warn('Failed to construct short link', { base, code, error });
        return null;
    }
};

/** Host alone, `example.com/x`, gets `https://`. What does not parse goes as it is: server says why. */
export const normalizeOriginalUrl = (value: string): string => {
    const trimmed = value.trim();
    const host = /^[^/:@\s]*\.[^/:@\s]*(\/|:\d|$)/.test(trimmed);
    try {
        return new URL(host ? `https://${trimmed}` : trimmed).toString();
    } catch {
        return trimmed;
    }
};

/** Code may hold `/`, `?`, `#`, which proxies treat in their own ways. */
export const encodeShortCodeForApi = (value: string): string => encodeUtf8Base64Url(value);

export const linkPath = (code: string): string => `/url/${encodeShortCodeForApi(code)}`;

/** `null`: address bar holds no code. */
export const decodeShortCodeFromApi = (value: string): string | null =>
    decodeBase64UrlToUtf8(value);

/** `https://example.org/` → "example.org". `http` and slash after path stay: they can lead elsewhere. */
export const withoutHttps = (url: string): string =>
    url.replace(/^https:\/\//i, '').replace(/^([^/]+)\/$/, '$1');
