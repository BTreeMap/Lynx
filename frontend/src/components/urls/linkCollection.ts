import { assertNever } from '../../lib/assertNever';
import type { PaginatedUrlsResponse, SearchResponse, ShortenedUrl } from '../../types';

/**
 * The list of links, as a state machine: one question at a time, answered page by page.
 *
 * Everything here is pure. The interpreter lives in `./useLinkCollection.ts`.
 */

/**
 * The wire carries `has_more` *and* `next_cursor`, which together admit "more pages
 * exist but there is no cursor for them". One nullable cursor cannot express it: a
 * cursor is exactly the permission to ask for another page.
 */
export interface LinkPage {
    readonly items: readonly ShortenedUrl[];
    readonly nextCursor: string | null;
}

const pageCursor = (response: {
    readonly next_cursor?: string | null;
    readonly has_more: boolean;
}): string | null => (response.has_more ? (response.next_cursor ?? null) : null);

export const listPage = (response: PaginatedUrlsResponse): LinkPage => ({
    items: response.urls,
    nextCursor: pageCursor(response),
});

export const searchPage = (response: SearchResponse): LinkPage => ({
    items: response.items,
    nextCursor: pageCursor(response),
});

/**
 * Exactly one load can be in flight, and this says which: the first page of a new
 * question, the first page of the same question again, or one more page.
 */
export type LoadPhase = 'asking' | 'refreshing' | 'appending' | 'ready';

export interface CollectionState {
    /**
     * Every settlement carries the id it was issued under, so a response that outlived
     * its question is discarded instead of racing the one that replaced it.
     */
    readonly requestId: number;
    readonly items: readonly ShortenedUrl[];
    /** Cursor for the next page; `null` means the collection is complete. */
    readonly cursor: string | null;
    readonly phase: LoadPhase;
    readonly error: string | null;
}

export const initialCollection: CollectionState = {
    requestId: 0,
    items: [],
    cursor: null,
    phase: 'asking',
    error: null,
};

export type CollectionEvent =
    | { readonly type: 'started'; readonly requestId: number; readonly phase: 'asking' | 'refreshing' }
    | { readonly type: 'appendRequested' }
    | { readonly type: 'loaded'; readonly requestId: number; readonly page: LinkPage }
    | { readonly type: 'failed'; readonly requestId: number; readonly message: string }
    /** A link on screen changed. It stays, even if the filters would now leave it out. */
    | { readonly type: 'changed'; readonly url: ShortenedUrl };

export const collectionReducer = (
    state: CollectionState,
    event: CollectionEvent,
): CollectionState => {
    switch (event.type) {
        case 'started':
            // The rows stay until the answer arrives, so typing in the search field does
            // not make the list blink.
            return { ...state, requestId: event.requestId, phase: event.phase, error: null };

        case 'appendRequested':
            return state.phase === 'ready' && state.cursor !== null
                ? { ...state, phase: 'appending', error: null }
                : state;

        case 'loaded': {
            if (state.requestId !== event.requestId || state.phase === 'ready') return state;
            const { items, nextCursor } = event.page;
            return {
                ...state,
                items: state.phase === 'appending' ? [...state.items, ...items] : items,
                cursor: nextCursor,
                phase: 'ready',
            };
        }

        case 'failed': {
            if (state.requestId !== event.requestId) return state;
            const settled = { ...state, phase: 'ready', error: event.message } as const;
            // These rows answer the question before, so they must not pass for an answer.
            return state.phase === 'asking' ? { ...settled, items: [], cursor: null } : settled;
        }

        case 'changed':
            return {
                ...state,
                items: state.items.map((item) => (item.id === event.url.id ? event.url : item)),
            };

        default:
            return assertNever(event);
    }
};
