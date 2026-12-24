import type { ReactNode } from "react";
import { Check, CircleAlert } from "lucide-react";
import { alone } from "./words.ts";

// Screen reader: bad interrupts, good waits, advice waits to be found.
const ROLE = { ok: "status", warn: "note", bad: "alert" } as const;

// Bad follows field or button it is about, which shows that already: no icon.
export function Note({ tone = "bad", id, children }: { tone?: keyof typeof ROLE; id?: string; children: ReactNode }) {
    const Icon = tone === "ok" ? Check : CircleAlert;
    return (
        <div id={id} role={ROLE[tone]} className={`note ${tone}`}>
            {tone !== "bad" && <Icon size={20} aria-hidden />}
            <div className="grow">{typeof children === "string" ? alone(children) : children}</div>
        </div>
    );
}
