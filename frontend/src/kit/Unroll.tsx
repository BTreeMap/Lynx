import { useState, type ReactNode } from "react";

// Part of unknown height. Until `ready`, nothing after it is drawn, so nothing jumps.
// Ready from start: no motion, nobody saw it wait. `paper`: content lies on a sheet.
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
