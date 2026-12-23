import { useCallback, useEffect, useReducer, useRef } from 'react';
import { apiClient } from '../../api';
import type { ShortenedUrl } from '../../types';
import { extractErrorMessage } from '../../utils/errorHandling';
import { isFiltered, toSearchParams, type Filters } from './filters';
import {
    collectionReducer,
    initialCollection,
    listPage,
    searchPage,
    type CollectionState,
    type LinkPage,
} from './linkCollection';

const PAGE_SIZE = 50;

export const fetchLinkPage = (
    filters: Filters,
    cursor: string | null,
    signal: AbortSignal,
): Promise<LinkPage> => {
    const page = { limit: PAGE_SIZE, cursor: cursor ?? undefined };
    return isFiltered(filters)
        ? apiClient.searchUrls({ ...toSearchParams(filters), ...page }, { signal }).then(searchPage)
        : apiClient.listUrls({ ...page, signal }).then(listPage);
};

export interface LinkCollection {
    readonly state: CollectionState;
    /** Read the first page again, after a new link. */
    readonly refresh: () => void;
    readonly loadMore: () => void;
    /** Show a link as it is now, without another read. */
    readonly change: (url: ShortenedUrl) => void;
}

/**
 * Interprets the collection machine against the API. Other `filters` are another
 * question, so callers keep their identity stable.
 *
 * One `AbortController` per question cancels a page in flight. The request id carried
 * through every event rejects a page that was already here when the abort landed.
 */
export const useLinkCollection = (filters: Filters): LinkCollection => {
    const [state, dispatch] = useReducer(collectionReducer, initialCollection);
    const lastRequest = useRef(initialCollection.requestId);
    const controller = useRef<AbortController | null>(null);

    const read = useCallback(
        (requestId: number, cursor: string | null, signal: AbortSignal) => {
            const failure = cursor
                ? 'Lynx could not load more links. Try again.'
                : 'Lynx could not load your links. Reload the page to try again.';
            fetchLinkPage(filters, cursor, signal).then(
                (page) => dispatch({ type: 'loaded', requestId, page }),
                (error: unknown) => {
                    if (signal.aborted) return;
                    dispatch({ type: 'failed', requestId, message: extractErrorMessage(error, failure) });
                },
            );
        },
        [filters],
    );

    const start = useCallback(
        (phase: 'asking' | 'refreshing') => {
            controller.current?.abort();
            controller.current = new AbortController();
            const requestId = ++lastRequest.current;
            dispatch({ type: 'started', requestId, phase });
            read(requestId, null, controller.current.signal);
        },
        [read],
    );

    useEffect(() => {
        start('asking');
        return () => controller.current?.abort();
    }, [start]);

    const { requestId, cursor, phase } = state;
    const loadMore = useCallback(() => {
        if (phase !== 'ready' || cursor === null || controller.current === null) return;
        dispatch({ type: 'appendRequested' });
        read(requestId, cursor, controller.current.signal);
    }, [phase, cursor, requestId, read]);

    const refresh = useCallback(() => start('refreshing'), [start]);
    const change = useCallback((url: ShortenedUrl) => dispatch({ type: 'changed', url }), []);

    return { state, refresh, loadMore, change };
};
