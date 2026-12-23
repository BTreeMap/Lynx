import { describe, expect, it } from 'vitest';
import { isFiltered, NO_FILTERS, readFilters, toSearchParams, writeFilters, type Filters } from './filters';

const ALL: Filters = { q: 'slides & notes', by: '9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b68', days: 30, active: false };

describe('filters in the address', () => {
    it('come back as they were written', () => {
        for (const filters of [ALL, NO_FILTERS, { ...NO_FILTERS, active: true }]) {
            expect(readFilters(new URLSearchParams(writeFilters(filters).toString()))).toEqual({
                by: undefined,
                days: undefined,
                active: undefined,
                ...filters,
            });
        }
        expect(writeFilters(NO_FILTERS).toString()).toBe('');
    });

    it('leave out what Lynx does not know', () => {
        const read = readFilters(new URLSearchParams('q=+&by=&days=31&status=constructor&page=2'));
        expect(isFiltered(read)).toBe(false);
    });
});

it('a period counts back from now', () => {
    expect(toSearchParams(ALL, 1_800_000_000_000)).toEqual({
        q: 'slides & notes',
        created_by: ALL.by,
        created_from: 1_800_000_000 - 30 * 86_400,
        is_active: false,
    });
    expect(toSearchParams(NO_FILTERS).created_from).toBeUndefined();
});
