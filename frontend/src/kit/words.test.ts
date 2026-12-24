import { assert, test } from "vitest";
import { alone, day, shortId } from "./words.ts";

test("only a UUID or a hash is shortened", () => {
    assert.equal(shortId("9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b68"), "9c41e07b");
    assert.equal(shortId("mKkGGCzcY7dD0b3q2kXwN8fPzL1aVtRe5sHuJi9oQmB4cW6xZgTyK0pE3nMdSv_-"), "mKkGGCzc");
    for (const whole of ["local-dev", "9c41e07b-not-a-uuid", "auth0|5f7c8ec7c33c6c004bbafe82aabbccddeeff0011", "billing_at_shop.example_quiet-lake-heron@duck.com", "docker compose --file deploy/compose.yml up"]) {
        assert.equal(shortId(whole), whole);
    }
});

test("a sentence alone has no full stop", () => {
    assert.equal(alone("Add another passkey first."), "Add another passkey first");
    for (const whole of ["No response", "Out of sync. Reload the page."]) assert.equal(alone(whole), whole);
});

test("the year shows only when it is not this one", () => {
    const now = new Date(2026, 11, 22).getTime();
    assert.ok(!/2026/.test(day(new Date(2026, 0, 1).getTime(), now)));
    assert.match(day(new Date(2025, 11, 31).getTime(), now), /2025/);
});
