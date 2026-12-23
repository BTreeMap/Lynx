import type { ReactNode } from "react";

// App's animal: white shape on 32 unit tile, black details, eyes.
export interface Face {
    name: string;
    shape: ReactNode;
    details?: ReactNode;
    eyes: readonly (readonly [x: number, y: number])[];
    eye: number;
}

const lid = ([x, y]: readonly [number, number]) => `M${x - 1.75} ${y - 0.3}q1.75 1.9 3.5 0`;

// App icon, eyes shut. In a Gate they open when someone comes.
export function Asleep({ face, size }: { face: Face; size: number }) {
    return (
        <svg className="asleep" width={size} height={size} viewBox="0 0 32 32" aria-hidden>
            <rect width="32" height="32" rx="7" fill="#000" />
            <g fill="#fff">{face.shape}</g>
            <g fill="#000">
                {face.details}
                <path className="shut" d={face.eyes.map(lid).join("")} fill="none" stroke="#000" strokeLinecap="round" />
                <g className="awake">
                    {face.eyes.map(([cx, cy]) => (
                        <circle key={cx} cx={cx} cy={cy} r={face.eye} />
                    ))}
                </g>
            </g>
        </svg>
    );
}

// Nothing yet: animal's shadow, few words.
export function Empty({ face, children }: { face: Face; children: string }) {
    return (
        <div className="empty">
            <svg width={72} height={72} viewBox="0 0 32 32" aria-hidden>
                <g fill="var(--edge)">{face.shape}</g>
                <g fill="var(--ground)">{face.details}</g>
                <path d={face.eyes.map(lid).join("")} fill="none" stroke="var(--ground)" strokeLinecap="round" />
            </svg>
            {children}
        </div>
    );
}
