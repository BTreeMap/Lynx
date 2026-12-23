/**
 * `Uint8Array.toBase64` is not yet Baseline widely available. Replace all this once it is.
 * Decoding reads address bar and tokens: `null`, never throws.
 */

/** Loop: `String.fromCharCode(...bytes)` overflows stack on large input. */
const toBinaryString = (bytes: Uint8Array): string => {
    let binary = '';
    for (const byte of bytes) {
        binary += String.fromCharCode(byte);
    }
    return binary;
};

const toUrlAlphabet = (base64: string): string =>
    base64.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

/** `atob` needs padding. */
const toStandardAlphabet = (base64Url: string): string => {
    const standard = base64Url.replace(/-/g, '+').replace(/_/g, '/');
    return standard + '='.repeat((4 - (standard.length % 4)) % 4);
};

export const encodeBytesBase64Url = (bytes: Uint8Array): string =>
    toUrlAlphabet(btoa(toBinaryString(bytes)));

export const encodeUtf8Base64Url = (text: string): string =>
    encodeBytesBase64Url(new TextEncoder().encode(text));

/** `null`: not base64url. Padding may be missing. */
export const decodeBase64UrlToBytes = (text: string): Uint8Array | null => {
    try {
        const binary = atob(toStandardAlphabet(text));
        return Uint8Array.from(binary, (char) => char.charCodeAt(0));
    } catch {
        return null;
    }
};

/** `null`: not base64url or not UTF-8. */
export const decodeBase64UrlToUtf8 = (text: string): string | null => {
    const bytes = decodeBase64UrlToBytes(text);
    if (bytes === null) {
        return null;
    }
    try {
        // `fatal`: else broken bytes become U+FFFD and pass.
        return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    } catch {
        return null;
    }
};
