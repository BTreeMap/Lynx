import { use, useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Ellipsis, type LucideIcon } from "lucide-react";
import { CloseMenu } from "./menu.ts";

// Kept free under an open menu, so that a phone's bottom bar never covers it.
const BELOW = 80;

const itemsIn = (root: HTMLElement | null) => [...(root?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

function flip(menu: HTMLDivElement | null) {
    if (!menu) return;
    const { top, bottom, height } = menu.getBoundingClientRect();
    if (bottom > innerHeight - BELOW && top > height) menu.dataset.up = "";
}

// The button that does many things. Its actions open below it, or above it near the end of the page.
export function Menu({ label = "More", trigger = <Ellipsis size={20} aria-hidden />, ring = false, head, children }: { label?: string; trigger?: ReactNode; ring?: boolean; head?: ReactNode; children: ReactNode }) {
    const [open, setOpen] = useState(false);
    const root = useRef<HTMLDivElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    // The button takes the focus back, unless that has already moved on.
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
            <button ref={button} type="button" className={ring ? "button icon ring" : "button icon"} title={label} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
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

// Runs onSelect, or opens href in a new tab, and closes the menu unless told to stay.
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
