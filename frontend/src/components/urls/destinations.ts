import type { ShortenedUrl, UrlHistoryEntry } from '../../types';

export interface Destination {
    readonly key: number | 'now';
    readonly url: string;
    readonly by: string | null;
    /** Unix seconds. */
    readonly at: number;
}

/** History entry says who replaced destination. Who chose it is in entry before. */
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
