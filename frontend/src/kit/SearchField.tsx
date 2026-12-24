import { useEffect, useRef } from "react";
import { Search } from "lucide-react";

// ms. Pause that ends a word: one search per pause.
const PAUSE = 250;

export function SearchField({ q, onSearch, onClose }: { q: string; onSearch: (q: string) => void; onClose: () => void }) {
    const input = useRef<HTMLInputElement>(null);
    const sent = useRef(q);
    const timer = useRef<number>(undefined);
    useEffect(() => () => window.clearTimeout(timer.current), []);

    // Back and logo change search from outside.
    useEffect(() => {
        if (q === sent.current || !input.current) return;
        sent.current = q;
        input.current.value = q;
    }, [q]);

    const send = () => {
        window.clearTimeout(timer.current);
        const next = input.current?.value.trim() ?? "";
        if (next === sent.current) return;
        sent.current = next;
        onSearch(next);
    };
    return (
        <form
            role="search"
            className="field"
            onSubmit={(e) => {
                e.preventDefault();
                send();
            }}
        >
            <Search size={20} aria-hidden />
            <input
                ref={input}
                type="search"
                aria-label="Search"
                placeholder="Search"
                autoFocus={q === ""}
                defaultValue={q}
                onChange={() => {
                    window.clearTimeout(timer.current);
                    timer.current = window.setTimeout(send, PAUSE);
                }}
                onKeyDown={(e) => e.key === "Escape" && onClose()}
            />
        </form>
    );
}
