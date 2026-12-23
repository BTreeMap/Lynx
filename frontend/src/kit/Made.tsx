import type { ReactNode } from "react";
import { Plus } from "lucide-react";
import { IconButton } from "./Button.tsx";

// What the user just made, with the one thing to do next. The plus brings the empty form back.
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
