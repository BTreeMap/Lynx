import { describe, expect, it } from 'vitest';
import type { AnalyticsEntry } from '../../types';
import { nameOf, placeOf, toGroups } from './dimensions';

const country = (code: string) => new Intl.DisplayNames(undefined, { type: 'region' }).of(code);

describe('nameOf', () => {
    it('names the country of a place', () => {
        expect(nameOf('CA', 'country')).toBe(country('CA'));
        expect(nameOf('Ontario, CA', 'region')).toBe(`Ontario, ${country('CA')}`);
        expect(nameOf('Portland, Oregon, US', 'city')).toBe(`Portland, Oregon, ${country('US')}`);
    });

    it('says the name of a city and its region once', () => {
        expect(nameOf('Berlin, Berlin, DE', 'city')).toBe(`Berlin, ${country('DE')}`);
    });

    it('says "Unknown" once', () => {
        expect(nameOf('', 'country')).toBe('Unknown');
        expect(nameOf('Unknown, Unknown, CA', 'city')).toBe(`Unknown, ${country('CA')}`);
        expect(nameOf('Portland, Unknown, US', 'city')).toBe(`Portland, ${country('US')}`);
        expect(nameOf('Unknown, Unknown, Unknown', 'city')).toBe('Unknown');
    });

    it('marks a network as one, and what the server dropped', () => {
        expect(nameOf('577', 'asn')).toBe('AS577');
        expect(nameOf('Unknown', 'asn')).toBe('Unknown');
        expect(nameOf('<dropped>', 'asn')).toBe('Not kept');
    });
});

it('placeOf names the smallest place it knows', () => {
    const entry = { city: 'Toronto', region: 'Ontario', country_code: 'CA' } as AnalyticsEntry;
    expect(placeOf(entry)).toBe(`Toronto, ${country('CA')}`);
    expect(placeOf({ ...entry, city: '<dropped>' })).toBe(`Ontario, ${country('CA')}`);
    expect(placeOf({ ...entry, city: null, region: null, country_code: null })).toBe('Unknown');
});

describe('toGroups', () => {
    const groups = (counts: readonly (readonly [string, number])[], total: number) =>
        toGroups(counts.map(([dimension, visit_count]) => ({ dimension, visit_count })), total, 'asn');

    it('adds what the largest groups leave out', () => {
        expect(groups([['1', 40], ['2', 10]], 60)).toEqual([
            { key: '=1', name: 'AS1', clicks: 40, length: 1 },
            { key: '=2', name: 'AS2', clicks: 10, length: 0.25 },
            { key: 'other', name: 'Other', clicks: 10, length: 0.25 },
        ]);
    });

    it('measures against the rest when that is the largest', () => {
        expect(groups([['1', 10]], 50).map(({ length }) => length)).toEqual([0.25, 1]);
    });

    it('adds nothing when the groups hold every click, or more', () => {
        expect(groups([['1', 5]], 5)).toHaveLength(1);
        expect(groups([['1', 5]], 3)).toHaveLength(1);
    });

    it('has none without a group', () => {
        expect(groups([], 50)).toEqual([]);
    });
});
