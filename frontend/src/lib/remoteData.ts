/**
 * The state of one remote read, as a closed union.
 *
 * A request that has not been made, one in flight, one that produced a value, and one
 * that failed are four mutually exclusive states. Spread across independent
 * `isLoading` / `data` / `error` fields they form eight combinations, of which four
 * are unreachable — including "loading with a stale value and an error", which is what
 * a component ends up rendering when a second request settles out of order.
 *
 * The union is erased at runtime; only the tag string survives.
 */
export type RemoteData<T> =
    | { readonly tag: 'idle' }
    | { readonly tag: 'loading' }
    | { readonly tag: 'success'; readonly value: T }
    | { readonly tag: 'failure'; readonly message: string };

/** Shared singletons: the payload-free variants carry no identity worth allocating. */
export const IDLE: RemoteData<never> = { tag: 'idle' };
export const LOADING: RemoteData<never> = { tag: 'loading' };

export const success = <T>(value: T): RemoteData<T> => ({ tag: 'success', value });

export const failure = <T>(message: string): RemoteData<T> => ({ tag: 'failure', message });

export const valueOf = <T>(state: RemoteData<T>): T | undefined =>
    state.tag === 'success' ? state.value : undefined;

export const messageOf = (state: RemoteData<unknown>): string | undefined =>
    state.tag === 'failure' ? state.message : undefined;
