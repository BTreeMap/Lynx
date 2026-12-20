import { useCallback, useReducer } from 'react';
import { apiClient } from '../../api';
import { assertNever } from '../../lib/assertNever';
import type { ShortenedUrl, UrlHistoryEntry } from '../../types';
import { extractErrorMessage } from '../../utils/errorHandling';

/**
 * Changing where a link points, by typing a new destination or by restoring a previous
 * one. Both send the same update and differ only in where the new value comes from, so
 * one machine covers both dialogs: they cannot both be open, and neither can save while
 * shut.
 */

/** Whether a submission is in flight, and the failure left by the last one. */
export type SubmitStatus =
    | { readonly tag: 'idle'; readonly error: string | null }
    | { readonly tag: 'submitting' };

const READY: SubmitStatus = { tag: 'idle', error: null };

export type EditorState =
    | { readonly tag: 'closed' }
    | { readonly tag: 'editing'; readonly draft: string; readonly status: SubmitStatus }
    | {
          readonly tag: 'restoring';
          readonly entry: UrlHistoryEntry;
          readonly status: SubmitStatus;
      };

export const CLOSED: EditorState = { tag: 'closed' };

export type EditorEvent =
    | { readonly type: 'editOpened'; readonly current: string }
    | { readonly type: 'draftChanged'; readonly draft: string }
    | { readonly type: 'restoreOpened'; readonly entry: UrlHistoryEntry }
    | { readonly type: 'dismissed' }
    | { readonly type: 'submitted' }
    | { readonly type: 'succeeded' }
    | { readonly type: 'failed'; readonly message: string };

/** A submission is under way, so the dialog must not be dismissed from under it. */
const isSubmitting = (state: EditorState): boolean =>
    state.tag !== 'closed' && state.status.tag === 'submitting';

export const editorReducer = (state: EditorState, event: EditorEvent): EditorState => {
    switch (event.type) {
        case 'editOpened':
            return isSubmitting(state)
                ? state
                : { tag: 'editing', draft: event.current, status: READY };

        case 'draftChanged':
            return state.tag === 'editing' && state.status.tag === 'idle'
                ? { ...state, draft: event.draft }
                : state;

        case 'restoreOpened':
            return isSubmitting(state)
                ? state
                : { tag: 'restoring', entry: event.entry, status: READY };

        case 'dismissed':
            // Closing mid-flight would strand a request whose result has nowhere to land.
            return isSubmitting(state) ? state : CLOSED;

        case 'submitted':
            return state.tag === 'closed' || state.status.tag === 'submitting'
                ? state
                : { ...state, status: { tag: 'submitting' } };

        case 'succeeded':
            return isSubmitting(state) ? CLOSED : state;

        case 'failed':
            // Reachable from `idle` too: rejecting an empty destination is a failure the
            // client produces without ever leaving the dialog. A settlement arriving
            // after the dialog closed still finds `closed` and changes nothing.
            return state.tag === 'closed'
                ? state
                : { ...state, status: { tag: 'idle', error: event.message } };

        default:
            return assertNever(event);
    }
};

/* ---------------------------------------------------------------------------
   Selectors
--------------------------------------------------------------------------- */

export const editorError = (state: EditorState): string | null =>
    state.tag !== 'closed' && state.status.tag === 'idle' ? state.status.error : null;

export const editorBusy = isSubmitting;

/** What the open dialog would save; `null` when it is closed or the draft is blank. */
export const destinationToSave = (state: EditorState): string | null => {
    switch (state.tag) {
        case 'closed':
            return null;
        case 'editing': {
            const draft = state.draft.trim();
            return draft.length === 0 ? null : draft;
        }
        case 'restoring':
            return state.entry.historic_url;
        default:
            return assertNever(state);
    }
};

/* ---------------------------------------------------------------------------
   The effect boundary
--------------------------------------------------------------------------- */

export interface DestinationEditor {
    readonly state: EditorState;
    readonly openEdit: (current: string) => void;
    readonly changeDraft: (draft: string) => void;
    readonly openRestore: (entry: UrlHistoryEntry) => void;
    readonly dismiss: () => void;
    /** Commit whichever change the current state describes. */
    readonly submit: () => void;
}

const EMPTY_DESTINATION = 'Destination cannot be empty';

/**
 * Interprets the machine against the API.
 *
 * The request is fired from `submit` — a user event — rather than from an effect keyed
 * on the state, so it happens once per click by construction and not once per render
 * that happens to observe `submitting`. `onUpdated` receives the server's new record,
 * which *is* the link's next state: the caller adopts it instead of re-reading it.
 */
export const useDestinationEditor = (
    code: string | null,
    onUpdated: (url: ShortenedUrl) => void,
): DestinationEditor => {
    const [state, dispatch] = useReducer(editorReducer, CLOSED);

    const openEdit = useCallback(
        (current: string) => dispatch({ type: 'editOpened', current }),
        [],
    );
    const changeDraft = useCallback(
        (draft: string) => dispatch({ type: 'draftChanged', draft }),
        [],
    );
    const openRestore = useCallback(
        (entry: UrlHistoryEntry) => dispatch({ type: 'restoreOpened', entry }),
        [],
    );
    const dismiss = useCallback(() => dispatch({ type: 'dismissed' }), []);

    const submit = useCallback(() => {
        if (code === null || state.tag === 'closed' || state.status.tag === 'submitting') {
            return;
        }

        const destination = destinationToSave(state);
        if (destination === null) {
            dispatch({ type: 'failed', message: EMPTY_DESTINATION });
            return;
        }
        const failure =
            state.tag === 'editing' ? 'Failed to update destination' : 'Failed to restore destination';

        dispatch({ type: 'submitted' });
        void apiClient.updateUrl(code, destination).then(
            (updated) => {
                dispatch({ type: 'succeeded' });
                onUpdated(updated);
            },
            (error: unknown) => {
                dispatch({ type: 'failed', message: extractErrorMessage(error, failure) });
            },
        );
    }, [code, state, onUpdated]);

    return { state, openEdit, changeDraft, openRestore, dismiss, submit };
};
