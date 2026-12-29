import type {
    AnalyticsAggregateResponse,
    AnalyticsResponse,
    AuthModeResponse,
    CreateUrlRequest,
    OidcDiscoveryResponse,
    OidcTokenResponse,
    PaginatedUrlsResponse,
    SearchParams,
    SearchResponse,
    ShortenedUrl,
    SuccessResponse,
    UrlHistoryEntry,
    UserInfo,
} from './types';
import { readToken } from './auth/tokenStore';
import { ApiError } from './utils/errorHandling';
import { encodeShortCodeForApi, normalizeOriginalUrl } from './utils/url';

/** Only place that does HTTP. */

const API_BASE_URL = import.meta.env.VITE_API_URL || '/api';

const jsonOf = async <T>(url: string, init: RequestInit): Promise<T> => {
    // Offline, blocked, gone: browsers word it differently.
    const response = await fetch(url, init).catch((): never => {
        throw new ApiError();
    });
    // Not JSON: something in between answered.
    const body = (await response.json().catch(() => undefined)) as unknown;
    if (response.ok && body !== undefined) return body as T;
    throw new ApiError(response.ok ? undefined : response.status, (body as { error?: string } | undefined)?.error);
};

interface Asked {
    readonly query?: Readonly<Record<string, string | number | boolean | undefined>>;
    readonly body?: unknown;
    readonly signal?: AbortSignal;
}

const request = <T>(method: string, path: string, { query = {}, body, signal }: Asked = {}): Promise<T> => {
    const given = Object.entries(query).filter(([, value]) => value !== undefined);
    const search = new URLSearchParams(given.map(([name, value]) => [name, String(value)])).toString();
    const headers = new Headers({
        // Cloudflare Access then says 401 when its session is over. Without this it sends to its own page, which `fetch` cannot follow.
        'X-Requested-With': 'XMLHttpRequest',
    });
    const token = readToken();
    if (token) headers.set('Authorization', `Bearer ${token}`);
    if (body !== undefined) headers.set('Content-Type', 'application/json');
    return jsonOf<T>(`${API_BASE_URL}${path}${search && `?${search}`}`, {
        method,
        headers,
        signal,
        body: body === undefined ? undefined : JSON.stringify(body),
    });
};

const linkAt = (code: string) => `/urls/${encodeShortCodeForApi(code)}`;

/** Answer that comes after key changed must not reach screen. */
export interface RequestOptions {
    readonly signal?: AbortSignal;
}

export interface ListOptions extends RequestOptions {
    readonly limit?: number;
    readonly cursor?: string;
}

export interface AnalyticsOptions extends RequestOptions {
    readonly startTime?: number;
    readonly endTime?: number;
    readonly limit?: number;
}

export interface AggregateOptions extends AnalyticsOptions {
    readonly groupBy?: string;
}

export const apiClient = {
    getAuthMode: ({ signal }: RequestOptions = {}) => request<AuthModeResponse>('GET', '/auth/mode', { signal }),

    /** Identity provider must not get our token. */
    getOidcDiscovery: (issuerUrl: string) =>
        jsonOf<OidcDiscoveryResponse>(`${issuerUrl.replace(/\/$/, '')}/.well-known/openid-configuration`, {}),

    exchangeOidcCode: (params: {
        readonly tokenEndpoint: string;
        readonly code: string;
        readonly clientId: string;
        readonly redirectUri: string;
        readonly codeVerifier: string;
    }) =>
        jsonOf<OidcTokenResponse>(params.tokenEndpoint, {
            method: 'POST',
            // Form, as its content type says by itself.
            body: new URLSearchParams({
                grant_type: 'authorization_code',
                code: params.code,
                client_id: params.clientId,
                redirect_uri: params.redirectUri,
                code_verifier: params.codeVerifier,
            }),
        }),

    getUserInfo: ({ signal }: RequestOptions = {}) => request<UserInfo>('GET', '/user/info', { signal }),

    createUrl: ({ url, custom_code }: CreateUrlRequest) =>
        request<ShortenedUrl>('POST', '/urls', { body: { url: normalizeOriginalUrl(url), custom_code } }),

    getUrl: (code: string, { signal }: RequestOptions = {}) => request<ShortenedUrl>('GET', linkAt(code), { signal }),

    updateUrl: (code: string, url: string) =>
        request<ShortenedUrl>('PATCH', linkAt(code), { body: { url: normalizeOriginalUrl(url) } }),

    getUrlHistory: (code: string, { signal }: RequestOptions = {}) =>
        request<readonly UrlHistoryEntry[]>('GET', `${linkAt(code)}/history`, { signal }),

    listUrls: ({ limit = 50, cursor, signal }: ListOptions = {}) =>
        request<PaginatedUrlsResponse>('GET', '/urls', { query: { limit, cursor }, signal }),

    searchUrls: (params: SearchParams, { signal }: RequestOptions = {}) =>
        request<SearchResponse>('GET', '/urls/search', { query: { ...params }, signal }),

    deactivateUrl: (code: string) => request<SuccessResponse>('PUT', `${linkAt(code)}/deactivate`),

    reactivateUrl: (code: string) => request<SuccessResponse>('PUT', `${linkAt(code)}/reactivate`),

    getAnalytics: (code: string, { startTime, endTime, limit = 100, signal }: AnalyticsOptions = {}) =>
        request<AnalyticsResponse>('GET', `/analytics/${encodeShortCodeForApi(code)}`, {
            query: { start_time: startTime, end_time: endTime, limit },
            signal,
        }),

    getAnalyticsAggregate: (
        code: string,
        { groupBy = 'country', startTime, endTime, limit = 100, signal }: AggregateOptions = {},
    ) =>
        request<AnalyticsAggregateResponse>('GET', `/analytics/${encodeShortCodeForApi(code)}/aggregate`, {
            query: { group_by: groupBy, start_time: startTime, end_time: endTime, limit },
            signal,
        }),
};
