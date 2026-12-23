import { assertNever } from '../lib/assertNever';
import type { AuthModeResponse, OAuthFrontendConfig, UserInfo } from '../types';

/** `oauth: null`: server says OAuth but names no client. Sign-in reports it. */
export type AuthConfig =
    | { readonly mode: 'none' }
    | { readonly mode: 'cloudflare' }
    | { readonly mode: 'oauth'; readonly oauth: OAuthFrontendConfig | null }
    /** `/auth/mode` failed. Nobody gets in: server may be protected. */
    | { readonly mode: 'unknown' };

export interface ServerConfig {
    readonly auth: AuthConfig;
    readonly shortCodeMaxLength: number;
}

export const DEFAULT_SHORT_CODE_MAX_LENGTH = 50;

export const UNREACHABLE_SERVER: ServerConfig = {
    auth: { mode: 'unknown' },
    shortCodeMaxLength: DEFAULT_SHORT_CODE_MAX_LENGTH,
};

const parseAuthConfig = (raw: AuthModeResponse): AuthConfig => {
    switch (raw.mode) {
        case 'none':
            return { mode: 'none' };
        case 'cloudflare':
            return { mode: 'cloudflare' };
        case 'oauth':
            return { mode: 'oauth', oauth: raw.oauth ?? null };
        default:
            // Unknown mode: strictest one, else every `mode === …` says no.
            return { mode: 'oauth', oauth: raw.oauth ?? null };
    }
};

/** Only place where `/auth/mode` becomes a type we trust. */
export const parseServerConfig = (raw: AuthModeResponse): ServerConfig => ({
    auth: parseAuthConfig(raw),
    shortCodeMaxLength:
        Number.isInteger(raw.short_code_max_length) && raw.short_code_max_length > 0
            ? raw.short_code_max_length
            : DEFAULT_SHORT_CODE_MAX_LENGTH,
});

/** `ambient`: proxy or nothing says who user is, client holds no secret. */
export type Credential =
    | { readonly tag: 'bearer'; readonly token: string }
    | { readonly tag: 'ambient' };

export type Session =
    /** Sign-in is offered. */
    | { readonly tag: 'anonymous' }
    /** Who it names is still being read. */
    | { readonly tag: 'identifying'; readonly credential: Credential }
    /** `user` is `null`: probe failed, but API decides what token may do. */
    | { readonly tag: 'authorized'; readonly credential: Credential; readonly user: UserInfo | null };

export type AuthState =
    | { readonly tag: 'initializing' }
    | { readonly tag: 'ready'; readonly config: ServerConfig; readonly session: Session };

export const INITIALIZING: AuthState = { tag: 'initializing' };

export type AuthEvent =
    | { readonly type: 'configured'; readonly config: ServerConfig; readonly token: string | null }
    | { readonly type: 'identified'; readonly user: UserInfo | null }
    | { readonly type: 'signedIn'; readonly token: string }
    | { readonly type: 'signedOut' };

const openSession = (config: AuthConfig, token: string | null): Session => {
    switch (config.mode) {
        case 'none':
        case 'cloudflare':
            return { tag: 'identifying', credential: { tag: 'ambient' } };
        case 'oauth':
            return token === null
                ? { tag: 'anonymous' }
                : { tag: 'identifying', credential: { tag: 'bearer', token } };
        case 'unknown':
            return { tag: 'anonymous' };
        default:
            return assertNever(config);
    }
};

/** Event that does not fit state changes nothing: late identity must not reopen closed session. */
export const authReducer = (state: AuthState, event: AuthEvent): AuthState => {
    switch (event.type) {
        case 'configured':
            return state.tag === 'initializing'
                ? {
                      tag: 'ready',
                      config: event.config,
                      session: openSession(event.config.auth, event.token),
                  }
                : state;
        case 'identified':
            return state.tag === 'ready' && state.session.tag === 'identifying'
                ? {
                      ...state,
                      session: {
                          tag: 'authorized',
                          credential: state.session.credential,
                          user: event.user,
                      },
                  }
                : state;
        case 'signedIn':
            return state.tag === 'ready'
                ? {
                      ...state,
                      session: {
                          tag: 'identifying',
                          credential: { tag: 'bearer', token: event.token },
                      },
                  }
                : state;
        case 'signedOut':
            // Else user ends at sign-in screen that server has no flow for.
            return state.tag === 'ready' && state.config.auth.mode === 'oauth'
                ? { ...state, session: { tag: 'anonymous' } }
                : state;
        default:
            return assertNever(event);
    }
};

export const isBooting = (state: AuthState): boolean =>
    state.tag === 'initializing' || state.session.tag === 'identifying';

export const isAuthorized = (state: AuthState): boolean =>
    state.tag === 'ready' && state.session.tag === 'authorized';

export const currentUser = (state: AuthState): UserInfo | null =>
    state.tag === 'ready' && state.session.tag === 'authorized' ? state.session.user : null;

export const isAdmin = (state: AuthState): boolean => currentUser(state)?.is_admin ?? false;

export const authMode = (state: AuthState): AuthConfig['mode'] | null =>
    state.tag === 'ready' ? state.config.auth.mode : null;

export const shortCodeMaxLength = (state: AuthState): number =>
    state.tag === 'ready' ? state.config.shortCodeMaxLength : DEFAULT_SHORT_CODE_MAX_LENGTH;

export const oauthClient = (state: AuthState): OAuthFrontendConfig | null =>
    state.tag === 'ready' && state.config.auth.mode === 'oauth' ? state.config.auth.oauth : null;

/** Effect depends on it. */
export const pendingCredential = (state: AuthState): Credential | null =>
    state.tag === 'ready' && state.session.tag === 'identifying' ? state.session.credential : null;
