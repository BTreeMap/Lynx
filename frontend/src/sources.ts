import { answers, pages, SIZE, tooLong, type Pages, type Source } from 'noiseless';
import { apiClient } from './api';
import { daysSince } from './components/analytics/days';
import { toGroups, toHours, type Dimension, type Group } from './components/analytics/dimensions';
import { isFiltered, readFilters, toSearchParams, writeFilters, type Filters } from './components/urls/filters';
import type { AnalyticsAggregateResponse, ShortenedUrl, UrlHistoryEntry, UserInfo } from './types';
import { isUnsure, statusOf, wordsOf } from './utils/errorHandling';
import { decodeShortCodeFromApi } from './utils/url';

// Server's words, else `failure`.
const readable = (failure: string) => (error: unknown): never => {
    throw new Error(wordsOf(error, failure), { cause: error });
};

/** For every change. It may be saved though no answer came: then page reads again what it changes. */
export const changing = <T>(request: Promise<T>, failure: string): Promise<T> =>
    request.catch((error: unknown) => {
        if (isUnsure(error)) ['links', 'link', 'history'].forEach(answers.changed);
        return readable(failure)(error);
    });
const unread = readable('Could not load');

// Error passes as it is: refused token means sign in again.
export const ME: Source<UserInfo> = {
    key: 'me',
    read: (signal) => apiClient.getUserInfo({ signal }),
};

const PAGE_SIZE = 50;
const byId = (url: ShortenedUrl) => String(url.id);

export const linksPage = async (filters: Filters, cursor: string | null, signal?: AbortSignal): Promise<Pages<ShortenedUrl>> => {
    const page = { limit: PAGE_SIZE, cursor: cursor ?? undefined };
    const { items, has_more, next_cursor } = isFiltered(filters)
        ? await apiClient.searchUrls({ ...toSearchParams(filters), ...page }, { signal })
        : await apiClient.listUrls({ ...page, signal }).then(({ urls, ...rest }) => ({ items: urls, ...rest }));
    return { items, next: has_more ? (next_cursor ?? null) : null };
};

export const links = (filters: Filters): Source<Pages<ShortenedUrl>> => ({
    key: isFiltered(filters) ? `links:${writeFilters(filters)}` : 'links',
    read: async (signal) => {
        const problem = tooLong(filters.q, SIZE.line);
        if (problem) throw new Error(problem);
        return linksPage(filters, null, signal).catch(unread);
    },
    join: (before, now) => pages.renew(before, now, byId),
});

export const moreLinks = async (filters: Filters, next: string): Promise<void> => {
    const page = await linksPage(filters, next).catch(unread);
    answers.extend(links(filters), (list) => pages.append(list, next, page, byId));
};

/** `null`: there is no such link. */
export const link = (code: string): Source<ShortenedUrl | null> => ({
    key: `link:${code}`,
    read: (signal) =>
        apiClient
            .getUrl(code, { signal })
            .catch((error: unknown) => (statusOf(error) === 404 ? null : unread(error))),
});

/** All that server said of link, or part of it: rest may have changed since page read it. On its page and in every list. */
export const showChange = (code: string, change: Partial<ShortenedUrl>): void => {
    const changed = (url: ShortenedUrl) => (url.short_code === code ? { ...url, ...change } : url);
    answers.amend<ShortenedUrl | null>(`link:${code}`, (url) => url && changed(url));
    answers.amend<Pages<ShortenedUrl>>('links', (list) => ({ ...list, items: list.items.map(changed) }));
};

export const historyOf = (code: string): Source<readonly UrlHistoryEntry[]> => ({
    key: `history:${code}`,
    read: (signal) =>
        apiClient
            .getUrlHistory(code, { signal })
            .catch(unread),
});

// With its history, together.
export const showMoved = async (url: ShortenedUrl): Promise<void> => {
    await answers.again(historyOf(url.short_code)).catch(() => {});
    answers.settle(link(url.short_code), url);
    showChange(url.short_code, url);
};

const GROUPS = 20;

export const clicks = ({ short_code: code, created_at: created }: ShortenedUrl): Source<AnalyticsAggregateResponse> => ({
    key: `clicks:${code}:hour`,
    read: (signal) =>
        apiClient
            .getAnalyticsAggregate(code, {
                groupBy: 'hour',
                startTime: daysSince(created * 1000, Date.now())[0] / 1000,
                limit: 1000,
                signal,
            })
            .catch(unread),
});

export const groups = (code: string, by: Dimension | 'latest'): Source<readonly Group[]> => ({
    key: `clicks:${code}:${by}`,
    read: (signal) =>
        by === 'latest'
            ? apiClient.getAnalytics(code, { limit: GROUPS, signal }).then(({ entries }) => toHours(entries), unread)
            : apiClient
                  .getAnalyticsAggregate(code, { groupBy: by, limit: GROUPS, signal })
                  .then(({ aggregates, clicks }) => toGroups(aggregates, clicks, by), unread),
});

export const sourcesOf = ({ pathname, search }: { pathname: string; search: string }): readonly Source<unknown>[] => {
    const [, page, encoded] = pathname.split('/');
    if (!page) return [links(readFilters(new URLSearchParams(search)))];
    const code = page === 'url' && encoded ? decodeShortCodeFromApi(encoded) : null;
    return code === null ? [] : [link(code), groups(code, 'country'), historyOf(code)];
};
