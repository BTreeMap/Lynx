import { again, amend, extend, settle, type Source } from '#kit/answers.ts';
import { append, renew, type Pages } from '#kit/pages.ts';
import { apiClient } from './api';
import { daysSince } from './components/analytics/days';
import { toGroups, toHours, type Dimension, type Group } from './components/analytics/dimensions';
import { isFiltered, readFilters, toSearchParams, writeFilters, type Filters } from './components/urls/filters';
import type { AnalyticsAggregateResponse, ShortenedUrl, UrlHistoryEntry, UserInfo } from './types';
import { extractErrorMessage } from './utils/errorHandling';
import { decodeShortCodeFromApi } from './utils/url';

// All that screens read. Failure: what server said, else `failure`.
const readable = (failure: string) => (error: unknown): never => {
    throw new Error(extractErrorMessage(error, failure), { cause: error });
};

// Who is here. Failure passes as is: refused token means sign in again.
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
    read: (signal) =>
        linksPage(filters, null, signal).catch(readable('Lynx could not load your links. Reload the page to try again.')),
    join: (before, now) => renew(before, now, byId),
});

export const moreLinks = async (filters: Filters, next: string): Promise<void> => {
    const page = await linksPage(filters, next).catch(readable('Lynx could not load more links. Try again.'));
    extend(links(filters), (list) => append(list, next, page, byId));
};

export const link = (code: string): Source<ShortenedUrl> => ({
    key: `link:${code}`,
    read: (signal) =>
        apiClient.getUrl(code, { signal }).catch(readable('Lynx could not load this link. Reload the page to try again.')),
});

// Link is now this, on its page and in every list.
export const showLink = (url: ShortenedUrl): void => {
    settle(link(url.short_code), url);
    amend<Pages<ShortenedUrl>>('links', (list) => ({
        ...list,
        items: list.items.map((item) => (item.id === url.id ? url : item)),
    }));
};

export const historyOf = (code: string): Source<readonly UrlHistoryEntry[]> => ({
    key: `history:${code}`,
    read: (signal) =>
        apiClient
            .getUrlHistory(code, { signal })
            .catch(readable('Lynx could not load the history. Reload the page to try again.')),
});

// Link leads elsewhere now: show it together with its history. If it fails, page says so.
export const showMoved = async (url: ShortenedUrl): Promise<void> => {
    await again(historyOf(url.short_code)).catch(() => {});
    showLink(url);
};

const noClicks = readable('Lynx could not load the clicks. Reload the page to try again.');
const GROUPS = 20;

// Clicks per hour, for chart's days.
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
            .catch(noClicks),
});

// Clicks by origin, or latest ones.
export const groups = (code: string, by: Dimension | 'latest'): Source<readonly Group[]> => ({
    key: `clicks:${code}:${by}`,
    read: (signal) =>
        by === 'latest'
            ? apiClient.getAnalytics(code, { limit: GROUPS, signal }).then(({ entries }) => toHours(entries), noClicks)
            : apiClient
                  .getAnalyticsAggregate(code, { groupBy: by, limit: GROUPS, signal })
                  .then(({ aggregates, clicks }) => toGroups(aggregates, clicks, by), noClicks),
});

// What page at this address needs.
export const sourcesOf = ({ pathname, search }: { pathname: string; search: string }): readonly Source<unknown>[] => {
    const [, page, encoded] = pathname.split('/');
    if (!page) return [links(readFilters(new URLSearchParams(search)))];
    const code = page === 'url' && encoded ? decodeShortCodeFromApi(encoded) : null;
    return code === null ? [] : [link(code), groups(code, 'country'), historyOf(code)];
};
