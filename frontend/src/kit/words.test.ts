import { expect, it } from 'vitest';
import { day, shortId } from './words.ts';

it('shortens only a UUID or a hash', () => {
    expect(shortId('9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b68')).toBe('9c41e07b');
    expect(shortId('mKkGGCzcY7dD0b3q2kXwN8fPzL1aVtRe5sHuJi9oQmB4cW6xZgTyK0pE3nMdSv_-')).toBe('mKkGGCzc');
    for (const whole of ['local-dev', '9c41e07b-not-a-uuid', 'auth0|5f7c8ec7c33c6c004bbafe82aabbccddeeff0011', 'billing_at_shop.example_quiet-lake-42@duck.com', 'docker compose --file deploy/compose.yml up']) {
        expect(shortId(whole)).toBe(whole);
    }
});

it('shows the year only when it is not this one', () => {
    const now = new Date(2026, 11, 22).getTime();
    expect(day(new Date(2026, 0, 1).getTime(), now)).not.toMatch(/2026/);
    expect(day(new Date(2025, 11, 31).getTime(), now)).toMatch(/2025/);
});
