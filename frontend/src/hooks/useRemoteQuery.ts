import { useCallback, useEffect, useState } from 'react';
import { failure, IDLE, LOADING, success, type RemoteData } from '../lib/remoteData';
import { extractErrorMessage } from '../utils/errorHandling';

/**
 * A read, expressed as a function of a cancellation signal. Callers stabilise it with
 * `useMemo`/`useCallback` so its identity *is* the query's key: a new fetcher means a
 * new query, and an unchanged one means no work.
 */
export type Fetcher<T> = (signal: AbortSignal) => Promise<T>;

export interface RemoteQuery<T> {
    readonly state: RemoteData<T>;
    /**
     * Adopt a value obtained elsewhere — a mutation response that *is* the new state of
     * the resource. Skips the round trip that re-reading what the server just returned
     * would take.
     */
    readonly replace: (value: T) => void;
}

/** A settlement, tagged with the query it answers. */
interface Settled<T> {
    readonly fetcher: Fetcher<T> | null;
    readonly data: RemoteData<T>;
}

/**
 * The app's single effect boundary for reading. Two properties keep a slow answer from
 * landing on a screen that has moved on:
 *
 *  - the request is aborted when its key changes or the component unmounts, and a
 *    settlement is admitted only while its own signal is live;
 *  - `idle` and `loading` are *derived* during render from the key, never written. Only
 *    settlements are stored, tagged with the query that produced them, so a result whose
 *    key has moved on is simply not the current state.
 *
 * A `null` fetcher means "no query to run", such as for a route parameter that failed to
 * parse, and yields `idle`.
 */
export const useRemoteQuery = <T>(
    fetcher: Fetcher<T> | null,
    fallbackMessage: string,
): RemoteQuery<T> => {
    const [settled, setSettled] = useState<Settled<T> | null>(null);

    useEffect(() => {
        if (fetcher === null) return;

        const controller = new AbortController();
        // An abort rejects too; it is this component's own cleanup, not a failure worth
        // showing anyone.
        const settle = (data: RemoteData<T>) => {
            if (!controller.signal.aborted) setSettled({ fetcher, data });
        };
        fetcher(controller.signal).then(
            (value) => settle(success(value)),
            (error: unknown) => settle(failure(extractErrorMessage(error, fallbackMessage))),
        );
        return () => controller.abort();
    }, [fetcher, fallbackMessage]);

    const waiting = fetcher === null ? IDLE : LOADING;
    const state: RemoteData<T> = settled?.fetcher === fetcher ? settled.data : waiting;
    const replace = useCallback(
        (value: T) => setSettled({ fetcher, data: success(value) }),
        [fetcher],
    );

    return { state, replace };
};
