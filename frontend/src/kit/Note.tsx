import type { ReactNode } from "react";
import { Check, CircleAlert } from "lucide-react";

// A bad note interrupts a screen reader, a good one waits its turn, and advice is only there to be found.
const ROLE = { ok: "status", warn: "note", bad: "alert" } as const;

// What happened, then what to do about it.
export function Note({ tone = "bad", id, children }: { tone?: keyof typeof ROLE; id?: string; children: ReactNode }) {
    const Icon = tone === "ok" ? Check : CircleAlert;
    return (
        <div id={id} role={ROLE[tone]} className={`note ${tone}`}>
            <Icon size={20} aria-hidden />
            <div className="grow">{children}</div>
        </div>
    );
}
