import { assert, test } from "vitest";
import { SIZE, tooLong } from "./sizes.ts";

test("what fits here fits on the server, whatever the script", () => {
    for (const unit of ["a", "é", "字", "🦊", "\0"]) {
        const longest = unit.repeat(SIZE.line / unit.length);
        assert.equal(tooLong("The title", longest, SIZE.line), undefined);
        assert.ok(new TextEncoder().encode(longest).length <= 4 * SIZE.line);
    }
});

test("too long says by how much", () => {
    assert.equal(tooLong("The title", "a".repeat(257), SIZE.line), "The title is 1 character too long.");
    assert.equal(tooLong("The text", "a".repeat(SIZE.text + 1200), SIZE.text), "The text is 1,200 characters too long.");
});
