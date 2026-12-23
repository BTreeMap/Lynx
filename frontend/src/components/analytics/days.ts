import type { AnalyticsAggregate } from '../../types';

/**
 * The days a chart shows, as the millisecond each one starts for the user: since the
 * link was made, but at least a week and at most 30 days.
 */
export const daysSince = (created: number, now: number): readonly number[] => {
    const today = new Date(now);
    // The calendar counts, not 24 hours, since a day can have 23 or 25.
    const day = (back: number) =>
        new Date(today.getFullYear(), today.getMonth(), today.getDate() - back).getTime();
    const days: number[] = [];
    while (days.length < 7 || (days.length < 30 && days[0] > created)) days.unshift(day(days.length));
    return days;
};

/**
 * Clicks on each of the days, from clicks per hour. Lynx groups a click under "Unknown"
 * for the moment before it has looked up where it came from, so those are from today.
 */
export const clicksPerDay = (
    days: readonly number[],
    hours: readonly AnalyticsAggregate[],
): readonly number[] => {
    const clicks = days.map(() => 0);
    for (const { dimension, visit_count } of hours) {
        const start = /^\d+$/.test(dimension) ? Number(dimension) * 1000 : days[days.length - 1];
        const next = days.findIndex((day) => day > start);
        const i = (next < 0 ? days.length : next) - 1;
        if (i >= 0) clicks[i] += visit_count;
    }
    return clicks;
};
