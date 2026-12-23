import { describe, expect, it } from 'vitest';
import { clicksPerDay, daysSince } from './days';

const NOW = new Date(2026, 11, 22, 20, 30).getTime();

describe('daysSince', () => {
    const dates = (created: Date) => daysSince(created.getTime(), NOW).map((day) => new Date(day));

    it('starts on the day the link was made', () => {
        const days = dates(new Date(2026, 11, 8, 23, 59));
        expect(days).toHaveLength(15);
        expect(days[0]).toEqual(new Date(2026, 11, 8));
        expect(days.at(-1)).toEqual(new Date(2026, 11, 22));
    });

    it('shows at least a week and at most 30 days', () => {
        expect(dates(new Date(NOW))).toHaveLength(7);
        expect(dates(new Date(2020, 0, 1))).toHaveLength(30);
    });
});

it('clicksPerDay counts an hour on its day, and new clicks today', () => {
    const days = daysSince(NOW, NOW);
    const count = (at: Date, visit_count: number) => ({ dimension: String(at.getTime() / 1000), visit_count });
    const hours = [
        count(new Date(2026, 11, 18, 0), 5),
        count(new Date(2026, 11, 18, 23), 1),
        count(new Date(2026, 11, 22, 20), 1),
        count(new Date(2026, 11, 15, 23), 9),
        { dimension: 'Unknown', visit_count: 2 },
    ];
    expect(clicksPerDay(days, hours)).toEqual([0, 0, 6, 0, 0, 0, 3]);
});
