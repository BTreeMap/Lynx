import type { ShortenedUrl, UrlHistoryEntry } from '../../types';

/** One place a link has led to, and who chose it when. */
export interface Destination {
    readonly key: number | 'now';
    readonly url: string;
    readonly by: string | null;
    /** Unix seconds. */
    readonly at: number;
}

/**
 * Every destination of a link, newest first.
 *
 * A history entry holds a destination with who *replaced* it. Who chose it is in the
 * entry before, and the link itself knows who chose the first one.
 */
export const destinationsOf = (
    link: ShortenedUrl,
    history: readonly UrlHistoryEntry[],
): readonly Destination[] =>
    [{ key: 'now' as const, url: link.original_url }, ...history.map((h) => ({ key: h.id, url: h.historic_url }))].map(
        ({ key, url }, i) => {
            const chosen = history.at(i);
            return chosen
                ? { key, url, by: chosen.changed_by, at: chosen.changed_at }
                : { key, url, by: link.created_by, at: link.created_at };
        },
    );
