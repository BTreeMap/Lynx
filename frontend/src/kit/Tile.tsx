import type { LucideIcon } from "lucide-react";
import { tone, tones } from "./tone.ts";

// Thing. Tone: which one. Icon: which kind, else name's first letter. No ID: plain, for row that names no thing.
export function Tile({ id, name = id ?? "", icon: Icon, large = false, by }: { id?: string; name?: string; icon?: LucideIcon; large?: boolean; by?: string }) {
    return (
        <span className={large ? "tile large" : "tile"} data-tone={id === undefined ? undefined : tone(id)}>
            {Icon ? <Icon size={large ? 28 : 20} aria-hidden /> : <b aria-hidden>{[...name.trim()][0]?.toUpperCase()}</b>}
            {by && <Avatar id={by} />}
        </span>
    );
}

// Content, four tones of its hash or address. Same content, same patches.
export function Patches({ id, by }: { id: string; by?: string }) {
    return (
        <span className="patches">
            {tones(id, 4).map((t) => (
                <i key={t} data-tone={t} />
            ))}
            {by && <Avatar id={by} />}
        </span>
    );
}

// Person, two tones of user ID.
export function Avatar({ id, large = false }: { id: string; large?: boolean }) {
    const [from, to] = tones(id, 2);
    return (
        <span className={large ? "avatar large" : "avatar"} data-tone={from} role="img" aria-label={`User ${id}`} title={id}>
            <i data-tone={to} />
        </span>
    );
}
