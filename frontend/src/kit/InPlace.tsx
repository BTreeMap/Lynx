import type { ReactNode } from "react";
import { useBrief } from "./useBrief.ts";
import { alone } from "./words.ts";

// `error` lies over `children` for a moment, `note` as long as it is given.
// Children keep room, focus and what was typed: key, click or tap brings them back at once. Scroll does not.
export function InPlace({ error, note, children }: { error: string | undefined; note?: string; children?: ReactNode }) {
    const [shown, hide] = useBrief(error && alone(error));
    return (
        <span className="in-place" onKeyDown={hide} onInput={hide} onClick={hide}>
            {children}
            {(shown ?? note) && (
                <span role={shown ? "alert" : "status"} className={shown ? "over bad" : "over"}>
                    {shown ?? note}
                </span>
            )}
        </span>
    );
}
