import type { ComponentProps } from "react";
import { LoaderCircle, type LucideIcon } from "lucide-react";

type Props = Omit<ComponentProps<"button">, "className"> & { busy?: boolean };

// A busy button turns its icon and keeps its label, so nothing moves.
export function Button({ kind = "", icon: Icon, busy = false, disabled, children, ...rest }: Props & { kind?: "main" | "quiet" | "danger" | ""; icon?: LucideIcon }) {
    return (
        <button type="button" className={`button ${kind}`} disabled={disabled || busy} aria-busy={busy} {...rest}>
            {Icon && <Glyph icon={Icon} busy={busy} size={18} />}
            {children}
        </button>
    );
}

// An action its icon alone explains. The label is for screen readers and the pointer.
export function IconButton({ label, icon, busy = false, disabled, ...rest }: Omit<Props, "children"> & { label: string; icon: LucideIcon }) {
    return (
        <button type="button" className="button icon" title={label} aria-label={label} disabled={disabled || busy} aria-busy={busy} {...rest}>
            <Glyph icon={icon} busy={busy} size={20} />
        </button>
    );
}

// An icon, or a spinner in its place.
export function Glyph({ icon: Icon, busy = false, size }: { icon: LucideIcon; busy?: boolean; size: number }) {
    return busy ? <LoaderCircle size={size} className="spin" aria-hidden /> : <Icon size={size} aria-hidden />;
}
