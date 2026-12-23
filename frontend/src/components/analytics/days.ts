import type { AnalyticsAggregate } from '../../types';

/** In user's own days, as ms each starts. Since link was made, 7 to 30. */
export const daysSince = (created: number, now: number): readonly number[] => {
    const today = new Date(now);
    // Calendar counts, not 24 hours: day can have 23 or 25.
    const day = (back: number) =>
        new Date(today.getFullYear(), today.getMonth(), today.getDate() - back).getTime();
    const days: number[] = [];
    while (days.length < 7 || (days.length < 30 && days[0] > created)) days.unshift(day(days.length));
    return days;
};

/** "Unknown" = place not looked up yet, so from today. */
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
