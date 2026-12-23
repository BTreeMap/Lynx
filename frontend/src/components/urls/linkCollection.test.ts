import { describe, expect, it } from 'vitest';
import type { ShortenedUrl } from '../../types';
import {
    collectionReducer,
    initialCollection,
    listPage,
    searchPage,
    type CollectionEvent,
    type CollectionState,
    type LinkPage,
} from './linkCollection';

const link = (id: number): ShortenedUrl => ({
    id,
    short_code: `c${id}`,
    original_url: `https://example.com/${id}`,
    created_at: 1_700_000_000 + id,
    created_by: null,
    clicks: id,
    is_active: true,
});

const pageOf = (ids: readonly number[], nextCursor: string | null): LinkPage => ({
    items: ids.map(link),
    nextCursor,
});

const run = (state: CollectionState, ...events: readonly CollectionEvent[]) =>
    events.reduce(collectionReducer, state);

const ids = (state: CollectionState) => state.items.map((item) => item.id);

const loaded = (page: LinkPage) =>
    run(
        initialCollection,
        { type: 'started', requestId: 1, phase: 'asking' },
        { type: 'loaded', requestId: 1, page },
    );

describe('page normalisation', () => {
    it('treats "more pages" without a cursor as the end', () => {
        expect(listPage({ urls: [], has_more: true, next_cursor: null }).nextCursor).toBeNull();
        expect(searchPage({ items: [], has_more: true }).nextCursor).toBeNull();
    });

    it('ignores a cursor the server did not authorise', () => {
        expect(listPage({ urls: [], has_more: false, next_cursor: 'c' }).nextCursor).toBeNull();
    });

    it('keeps a cursor that comes with permission to use it', () => {
        expect(listPage({ urls: [], has_more: true, next_cursor: 'c' }).nextCursor).toBe('c');
        expect(searchPage({ items: [], has_more: true, next_cursor: 'c' }).nextCursor).toBe('c');
    });
});

describe('a new question', () => {
    const asked = run(loaded(pageOf([1, 2], 'k')), { type: 'started', requestId: 2, phase: 'asking' });

    it('keeps the rows until its answer replaces them', () => {
        expect(ids(asked)).toEqual([1, 2]);
        expect(ids(run(asked, { type: 'loaded', requestId: 2, page: pageOf([9], null) }))).toEqual([9]);
    });

    it('does not let the old rows pass for an answer when it fails', () => {
        const failed = run(asked, { type: 'failed', requestId: 2, message: 'boom' });
        expect(failed).toMatchObject({ items: [], cursor: null, phase: 'ready', error: 'boom' });
    });

    it('discards what still arrives for the one before', () => {
        expect(run(asked, { type: 'loaded', requestId: 1, page: pageOf([7], 'k') })).toBe(asked);
        expect(run(asked, { type: 'failed', requestId: 1, message: 'old' })).toBe(asked);
    });

    it('cannot be paged before it is answered', () => {
        expect(run(asked, { type: 'appendRequested' })).toBe(asked);
    });
});

it('a failed refresh keeps the rows, which still answer the same question', () => {
    const failed = run(
        loaded(pageOf([1, 2], 'k')),
        { type: 'started', requestId: 2, phase: 'refreshing' },
        { type: 'failed', requestId: 2, message: 'boom' },
    );
    expect(ids(failed)).toEqual([1, 2]);
    expect(failed.error).toBe('boom');
});

describe('paging', () => {
    it('appends until the cursor runs out', () => {
        const state = run(
            loaded(pageOf([1, 2], 'a')),
            { type: 'appendRequested' },
            { type: 'loaded', requestId: 1, page: pageOf([3], null) },
        );
        expect(ids(state)).toEqual([1, 2, 3]);
        expect(state.phase).toBe('ready');
        expect(run(state, { type: 'appendRequested' })).toBe(state);
    });

    it('asks for one page at a time', () => {
        const appending = run(loaded(pageOf([1], 'a')), { type: 'appendRequested' });
        expect(run(appending, { type: 'appendRequested' })).toBe(appending);
    });

    it('can be tried again after a failure', () => {
        const failed = run(
            loaded(pageOf([1], 'a')),
            { type: 'appendRequested' },
            { type: 'failed', requestId: 1, message: 'boom' },
        );
        expect(ids(failed)).toEqual([1]);
        expect(run(failed, { type: 'appendRequested' })).toMatchObject({ phase: 'appending', error: null });
    });
});

it('a changed link keeps its place', () => {
    const state = run(loaded(pageOf([1, 2, 3], null)), {
        type: 'changed',
        url: { ...link(2), is_active: false },
    });
    expect(state.items.map((item) => item.is_active)).toEqual([true, false, true]);
});
