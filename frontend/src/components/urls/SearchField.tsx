import { useEffect, useRef } from 'react';
import { Search } from 'lucide-react';

/** How long a pause ends a word. */
const PAUSE_MS = 250;

/** Searches while the user types, one request a pause. Escape closes it. */
export const SearchField = ({ q, onSearch, onClose }: { q: string; onSearch: (q: string) => void; onClose: () => void }) => {
    const input = useRef<HTMLInputElement>(null);
    const sent = useRef(q);
    const timer = useRef<number>(undefined);
    useEffect(() => () => window.clearTimeout(timer.current), []);

    // Back and the logo change the search from outside.
    useEffect(() => {
        if (q === sent.current || !input.current) return;
        sent.current = q;
        input.current.value = q;
    }, [q]);

    const send = () => {
        window.clearTimeout(timer.current);
        const next = input.current?.value.trim() ?? '';
        if (next === sent.current) return;
        sent.current = next;
        onSearch(next);
    };
    return (
        <form
            role="search"
            className="field"
            onSubmit={(event) => {
                event.preventDefault();
                send();
            }}
        >
            <Search size={20} aria-hidden />
            <input
                ref={input}
                type="search"
                aria-label="Search"
                placeholder="Search"
                autoFocus={q === ''}
                defaultValue={q}
                onChange={() => {
                    window.clearTimeout(timer.current);
                    timer.current = window.setTimeout(send, PAUSE_MS);
                }}
                onKeyDown={(event) => event.key === 'Escape' && onClose()}
            />
        </form>
    );
};
