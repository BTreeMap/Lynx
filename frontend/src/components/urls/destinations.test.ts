import { expect, it } from 'vitest';
import type { ShortenedUrl, UrlHistoryEntry } from '../../types';
import { destinationsOf } from './destinations';

const link: ShortenedUrl = {
    id: 1,
    short_code: 'talk',
    original_url: 'https://c.example',
    created_at: 100,
    created_by: 'ann',
    clicks: 0,
    is_active: true,
};
const entry = (id: number, historic_url: string, changed_at: number, changed_by: string | null): UrlHistoryEntry => ({
    id,
    short_code: 'talk',
    historic_url,
    changed_at,
    changed_by,
});

it('says who chose each destination, not who replaced it', () => {
    const history = [entry(8, 'https://b.example', 300, 'joe'), entry(7, 'https://a.example', 200, null)];
    expect(destinationsOf(link, history)).toEqual([
        { key: 'now', url: 'https://c.example', by: 'joe', at: 300 },
        { key: 8, url: 'https://b.example', by: null, at: 200 },
        { key: 7, url: 'https://a.example', by: 'ann', at: 100 },
    ]);
});

it('starts with the one its creator chose', () => {
    expect(destinationsOf(link, [])).toEqual([{ key: 'now', url: 'https://c.example', by: 'ann', at: 100 }]);
});
