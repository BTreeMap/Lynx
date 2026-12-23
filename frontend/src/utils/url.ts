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
        return new URL(code, ensureTrailingSlash(base)).toString();
    } catch (error) {
        console.warn('Failed to construct short link', { base, code, error });
        return null;
    }
};

/** Unparseable: server refuses it. */
export const normalizeOriginalUrl = (value: string): string => {
    const trimmed = value.trim();
    if (!trimmed) {
        return trimmed;
    }

    try {
        return new URL(trimmed).toString();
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
