/** Request interceptor and sign-in share this key. */
const TOKEN_KEY = 'auth_token';

/** `null`: signed out, no error. */
export const readToken = (): string | null => localStorage.getItem(TOKEN_KEY);

export const writeToken = (token: string): void => localStorage.setItem(TOKEN_KEY, token);

export const clearToken = (): void => localStorage.removeItem(TOKEN_KEY);
