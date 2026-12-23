import { use, useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Ellipsis, type LucideIcon } from "lucide-react";
import { CloseMenu } from "./menu.ts";

// px free below open menu: phone's bottom bar.
const BELOW = 80;

const itemsIn = (root: HTMLElement | null) => [...(root?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

function flip(menu: HTMLDivElement | null) {
    if (!menu) return;
    const { top, bottom, height } = menu.getBoundingClientRect();
    if (bottom > innerHeight - BELOW && top > height) menu.dataset.up = "";
}

// Button that does many things. Opens below, or above near page end. `onOpen` can read ahead.
export function Menu({ label = "More", trigger = <Ellipsis size={20} aria-hidden />, ring = false, head, onOpen, children }: { label?: string; trigger?: ReactNode; ring?: boolean; head?: ReactNode; onOpen?: () => void; children: ReactNode }) {
    const [open, setOpen] = useState(false);
    const root = useRef<HTMLDivElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    // Focus back to button, unless it moved on.
    const close = useCallback(() => {
        if (root.current?.contains(document.activeElement)) button.current?.focus();
        setOpen(false);
    }, []);

    useEffect(() => {
        if (!open) return;
        itemsIn(root.current)[0]?.focus({ preventScroll: true });
        const away = (e: Event) => root.current?.contains(e.target as Node) || close();
        document.addEventListener("pointerdown", away);
        document.addEventListener("focusin", away);
        return () => {
            document.removeEventListener("pointerdown", away);
            document.removeEventListener("focusin", away);
        };
    }, [open, close]);

    const toggle = () => {
        if (!open) onOpen?.();
        setOpen(!open);
    };
    const onKeyDown = (e: KeyboardEvent) => {
        if (!open) return;
        if (e.key === "Escape") return close();
        const items = itemsIn(root.current);
        const at = items.indexOf(document.activeElement as HTMLElement);
        const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 }[e.key];
        if (to === undefined) return;
        e.preventDefault();
        items.at(to % items.length)?.focus();
    };

    return (
        <div ref={root} className="menu-root" onKeyDown={onKeyDown}>
            <button ref={button} type="button" className={ring ? "button icon ring" : "button icon"} title={label} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={toggle}>
                {trigger}
            </button>
            {open && (
                <div ref={flip} role="menu" aria-label={label} className="menu">
                    {head}
                    <CloseMenu value={close}>{children}</CloseMenu>
                </div>
            )}
        </div>
    );
}

// Runs onSelect or opens href in new tab. Closes menu unless told to stay.
export function MenuItem({ icon: Icon, href, danger = false, stay = false, onSelect, children }: { icon: LucideIcon; href?: string; danger?: boolean; stay?: boolean; onSelect?: () => void; children: ReactNode }) {
    const close = use(CloseMenu);
    const props = {
        role: "menuitem",
        tabIndex: -1,
        className: danger ? "danger" : undefined,
        onClick: () => {
            if (!stay) close();
            onSelect?.();
        },
    };
    const inside = (
        <>
            <Icon size={20} aria-hidden />
            {children}
        </>
    );
    return href ? <a href={href} target="_blank" rel="noreferrer" {...props}>{inside}</a> : <button type="button" {...props}>{inside}</button>;
}
