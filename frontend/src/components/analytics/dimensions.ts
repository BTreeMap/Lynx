import type { AnalyticsAggregate, AnalyticsEntry } from '../../types';

/** What the clicks of a link can be grouped by, as the server names it. */
export type Dimension = 'country' | 'region' | 'city' | 'asn';

const UNKNOWN = 'Unknown';

const countries = new Intl.DisplayNames(undefined, { type: 'region' });

const countryName = (code: string): string =>
    /^[A-Z]{2}$/.test(code) ? (countries.of(code) ?? code) : code;

/** "Berlin, Berlin, DE" is "Berlin, Germany", and "Unknown, Unknown, CA" is "Unknown, Canada". */
const placeName = (value: string): string =>
    value
        .split(', ')
        .filter((part, i, parts) => i === 0 || (part !== UNKNOWN && part !== parts[i - 1]))
        .map((part, i, parts) => (i === parts.length - 1 ? countryName(part) : part))
        .join(', ');

export const nameOf = (value: string, dimension: Dimension): string => {
    if (!value || value === UNKNOWN) return UNKNOWN;
    return dimension === 'asn' ? `AS${value}` : placeName(value);
};

/** Where the clicks of one hour came from. */
export const placeOf = ({ city, region, country_code }: AnalyticsEntry): string => {
    const parts = [city || region, country_code && countryName(country_code)].filter(Boolean);
    return parts.join(', ') || UNKNOWN;
};

// Clicks with something in common.
export interface Group {
    readonly key: string;
    readonly name: string;
    readonly clicks: number;
    /** Length against the largest group, from 0 to 1. */
    readonly length: number;
    // Unix seconds, for clicks of one hour.
    readonly at?: number;
}

/**
 * Groups fit to draw. The server sends the largest ones, while `total` counts every
 * click, so what is missing becomes a group of its own. A negative difference would mean
 * that the two were counted at different moments, and adds nothing.
 */
export const toGroups = (
    aggregates: readonly AnalyticsAggregate[],
    total: number,
    dimension: Dimension,
): readonly Group[] => {
    if (aggregates.length === 0) return [];
    const counted = aggregates.reduce((sum, { visit_count }) => sum + visit_count, 0);
    const missing = Math.max(0, total - counted);
    const longest = Math.max(missing, ...aggregates.map(({ visit_count }) => visit_count));
    const groups = aggregates.map(({ dimension: value, visit_count: clicks }) => ({
        key: `=${value}`,
        name: nameOf(value, dimension),
        clicks,
        length: clicks / longest,
    }));
    return missing > 0
        ? [...groups, { key: 'other', name: 'Other', clicks: missing, length: missing / longest }]
        : groups;
};

// Latest hours with clicks, newest first. Ordered by time, so no bars.
export const toHours = (entries: readonly AnalyticsEntry[]): readonly Group[] =>
    entries.map((entry, i) => ({
        key: String(i),
        name: placeOf(entry),
        clicks: entry.visit_count,
        length: 0,
        at: entry.time_bucket,
    }));
