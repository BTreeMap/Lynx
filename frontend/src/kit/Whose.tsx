import { Fingerprint, UserRound, UsersRound } from "lucide-react";
import { Choice } from "./Choice.tsx";
import { CopyItem } from "./Copy.tsx";
import { MenuItem } from "./Menu.tsx";
import { Avatar } from "./Tile.tsx";
import { shortId } from "./words.ts";

// Beside title of list: whose things it shows. `everyone`: user may see all. `by`: one user's only.
export function Whose({ me, everyone, by, onChange }: { me: string; everyone: boolean; by?: string; onChange: (by?: string) => void }) {
    const other = by === me ? undefined : by;
    if (!everyone && !other) return null;
    return (
        <Choice
            label="Created by"
            mark={by ? <Avatar id={by} /> : <UsersRound size={16} aria-hidden />}
            shown={other ? shortId(other) : by ? "You" : "Everyone"}
            value={by ?? ""}
            onChange={(e) => onChange(e.target.value || undefined)}
        >
            {everyone && <option value="">Everyone</option>}
            <option value={me}>You</option>
            {other && <option value={other}>{shortId(other)}</option>}
        </Choice>
    );
}

// In menu of a thing that someone else made.
export function UserItems({ id, onAll }: { id: string; onAll: () => void }) {
    return (
        <>
            <MenuItem icon={UserRound} onSelect={onAll}>
                All by this user
            </MenuItem>
            <CopyItem text={id} icon={Fingerprint}>
                Copy user ID
            </CopyItem>
        </>
    );
}
