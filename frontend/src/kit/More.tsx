import { useState } from "react";
import { Button } from "./Button.tsx";
import { Note } from "./Note.tsx";

// End of a list read page by page. `next` null: no more.
export function More({ next, read }: { next: string | null; read: (next: string) => Promise<void> }) {
    const [state, setState] = useState<{ next: string; error?: string }>();
    if (next === null) return null;
    const { error } = state?.next === next ? state : {};
    const go = () => {
        setState({ next });
        read(next).then(
            () => setState(undefined),
            (e: Error) => setState({ next, error: e.message }),
        );
    };
    return (
        <>
            {error && <Note>{error}</Note>}
            <div className="line center">
                <Button busy={state?.next === next && !error} onClick={go}>
                    Show more
                </Button>
            </div>
        </>
    );
}
