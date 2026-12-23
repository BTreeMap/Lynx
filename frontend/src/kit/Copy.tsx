import { use, type ReactNode } from "react";
import { Check, CircleAlert, Copy, type LucideIcon } from "lucide-react";
import { Button, Glyph, IconButton } from "./Button.tsx";
import { MenuItem } from "./Menu.tsx";
import { CloseMenu } from "./menu.ts";
import { Avatar } from "./Tile.tsx";
import { useCopy, type Copying } from "./useCopy.ts";
import { shortId } from "./words.ts";

type Text = string | (() => Promise<string>);

const shown = (state: Copying, icon: LucideIcon) => ({ idle: icon, busy: icon, done: Check, failed: CircleAlert })[state];

// Read aloud to people who cannot see the icon change.
const Said = ({ state }: { state: Copying }) => (
    <span role="status" className="said">
        {{ idle: "", busy: "", done: "Copied", failed: "Your browser did not allow the copy" }[state]}
    </span>
);

export function CopyIcon({ text, label }: { text: Text; label: string }) {
    const [state, copy] = useCopy(text);
    return (
        <>
            <IconButton label={label} icon={shown(state, Copy)} busy={state === "busy"} onClick={copy} />
            <Said state={state} />
        </>
    );
}

export function CopyButton({ text, icon = Copy, kind = "main", children, autoFocus }: { text: Text; icon?: LucideIcon; kind?: "main" | ""; children: string; autoFocus?: boolean }) {
    const [state, copy] = useCopy(text);
    return (
        <>
            <Button kind={kind} icon={shown(state, icon)} busy={state === "busy"} onClick={copy} autoFocus={autoFocus}>
                {children}
            </Button>
            <Said state={state} />
        </>
    );
}

// Says so in the menu for a moment, then closes it.
export function CopyItem({ text, icon = Copy, children }: { text: Text; icon?: LucideIcon; children: string }) {
    const [state, copy] = useCopy(text, 900, use(CloseMenu));
    return (
        <MenuItem icon={shown(state, icon)} stay onSelect={copy}>
            {{ idle: children, busy: children, done: "Copied", failed: "Not copied" }[state]}
        </MenuItem>
    );
}

// A slip of paper with a value to take along: an ID, a hash, an address, a command.
// It shows as much as tells it apart and fits. A click copies all of it.
export function Slip({ text, what, mark }: { text: string; what: string; mark?: ReactNode }) {
    const [state, copy] = useCopy(text);
    return (
        <>
            <button type="button" className="slip" title={text} aria-label={`Copy ${what} ${shortId(text)}`} onClick={copy}>
                {mark}
                <code>{shortId(text)}</code>
                <Glyph icon={shown(state, Copy)} size={12} />
            </button>
            <Said state={state} />
        </>
    );
}

export const UserId = ({ id }: { id: string }) => <Slip text={id} what="user ID" mark={<Avatar id={id} />} />;
