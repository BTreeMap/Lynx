import type { LucideIcon } from "lucide-react";
import { tone, tones } from "./tone.ts";

// A thing. The tone says which one; an icon says which kind, or else the name's first letter shows.
// Without an ID it is a plain tile, for a row that names no thing.
export function Tile({ id, name = id ?? "", icon: Icon, large = false, by }: { id?: string; name?: string; icon?: LucideIcon; large?: boolean; by?: string }) {
    return (
        <span className={large ? "tile large" : "tile"} data-tone={id === undefined ? undefined : tone(id)}>
            {Icon ? <Icon size={large ? 28 : 20} aria-hidden /> : <b aria-hidden>{[...name.trim()][0]?.toUpperCase()}</b>}
            {by && <Avatar id={by} />}
        </span>
    );
}

// A piece of content, from four tones of its hash or address: same content, same patches.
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

// A person, from two tones of their user ID.
export function Avatar({ id, large = false }: { id: string; large?: boolean }) {
    const [from, to] = tones(id, 2);
    return (
        <span className={large ? "avatar large" : "avatar"} data-tone={from} role="img" aria-label={`User ${id}`} title={id}>
            <i data-tone={to} />
        </span>
    );
}
