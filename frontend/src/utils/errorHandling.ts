/** As axios throws it, body = server's `ErrorResponse`. */
interface ApiErrorShape {
    response?: { data?: { error?: string } };
}

export const extractErrorMessage = (err: unknown, fallback: string): string =>
    (err as ApiErrorShape).response?.data?.error || fallback;
