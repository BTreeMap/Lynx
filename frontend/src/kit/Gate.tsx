import type { ReactNode } from "react";
import { Asleep, type Face } from "./Animal.tsx";

// A screen with one thing to do, such as signing in.
export function Gate({ face, foot, children }: { face: Face; foot?: ReactNode; children?: ReactNode }) {
    return (
        <main className="gate">
            <div className="name">
                <Asleep face={face} size={80} />
                <h1>{face.name}</h1>
            </div>
            {children}
            {foot && <div className="foot">{foot}</div>}
        </main>
    );
}
