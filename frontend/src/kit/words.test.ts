import { expect, it } from 'vitest';
import { day, shortId } from './words.ts';

it('shortens only a UUID', () => {
    expect(shortId('9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b68')).toBe('9c41e07b');
    expect(shortId('local-dev')).toBe('local-dev');
    expect(shortId('9c41e07b-not-a-uuid')).toBe('9c41e07b-not-a-uuid');
});

it('shows the year only when it is not this one', () => {
    const now = new Date(2026, 11, 22).getTime();
    expect(day(new Date(2026, 0, 1).getTime(), now)).not.toMatch(/2026/);
    expect(day(new Date(2025, 11, 31).getTime(), now)).toMatch(/2025/);
});
