import type { ReactNode } from "react";
import { Plus } from "lucide-react";
import { IconButton } from "./Button.tsx";

// What user just made, and one thing to do next. Plus brings form back.
export function Made({ tile, name, sub, again, onAgain, children }: { tile: ReactNode; name: string; sub?: string; again: string; onAgain: () => void; children: ReactNode }) {
    return (
        <section className="paper made" role="status">
            {tile}
            <div>
                <h1>{name}</h1>
                {sub && <p className="soft cut">{sub}</p>}
            </div>
            {children}
            <span className="again">
                <IconButton label={again} icon={Plus} onClick={onAgain} />
            </span>
        </section>
    );
}
