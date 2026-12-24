/** As axios throws it, body = server's `ErrorResponse`. */
interface ApiErrorShape {
    response?: { status?: number; data?: { error?: string } };
}

export const statusOf = (err: unknown): number | undefined => (err as ApiErrorShape).response?.status;

/** Server's reason, if it gave one. `failure`: what did not happen, when it has none. */
export const extractErrorMessage = (err: unknown, failure: string): string => {
    const { response } = err as ApiErrorShape;
    if (!response) return 'No response';
    return (statusOf(err)! < 500 && response.data?.error) || failure;
};
