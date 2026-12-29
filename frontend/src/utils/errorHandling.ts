/** Answer that is no success, or none at all. */
export class ApiError extends Error {
    /** `undefined`: nobody answered. */
    readonly status: number | undefined;
    /** Server's own words, written for user. */
    readonly reason: string | undefined;

    constructor(status?: number, reason?: string) {
        super(reason ?? 'No response');
        this.name = 'ApiError';
        this.status = status;
        this.reason = reason;
    }
}

export const statusOf = (error: unknown): number | undefined =>
    error instanceof ApiError ? error.status : undefined;

/** Here or at proxy. Page comes back with sign-in, and until then nothing typed is lost. */
export const SIGNED_OUT = 'Reload to sign in';

/** Nobody said whether it was done. */
export const isUnsure = (error: unknown): boolean => (statusOf(error) ?? 500) >= 500;

/** Server's reason, if it gave one. `failure`: what did not happen, when it has none. */
export const wordsOf = (error: unknown, failure: string): string => {
    if (!(error instanceof ApiError)) return failure;
    const { status, reason } = error;
    if (status === undefined) return 'No response';
    if (status === 401) return SIGNED_OUT;
    return (status < 500 && reason) || failure;
};
