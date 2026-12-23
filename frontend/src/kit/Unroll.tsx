import { useState, type ReactNode } from "react";

// Height unknown until `ready`: nothing after it is drawn, so nothing jumps.
// Ready from start: no motion.
export function Unroll({ ready, paper = false, children }: { ready: boolean; paper?: boolean; children?: ReactNode }) {
    const [waited] = useState(!ready);
    if (ready) return <div className={waited ? "unroll waited" : "unroll"}>{children}</div>;
    return (
        <div className="unroll" aria-busy="true">
            <div className={paper ? "paper mono" : undefined} role="status" aria-label="Loading">
                <i className="caret" />
            </div>
        </div>
    );
}
