import { useState } from "react";
import { Invalid } from "./invalid.ts";

const message = (e: unknown): string | undefined => (e instanceof Error ? e.message : String(e));

// `explain`: words for user. None: user knows.
export function useAction(explain = message) {
    const [busy, setBusy] = useState(false);
    const [failure, setFailure] = useState<{ field?: string; words?: string }>();
    const clear = () => setFailure(undefined);
    const run = async (work: () => Promise<void>) => {
        setBusy(true);
        clear();
        try {
            await work();
        } catch (e) {
            setFailure(e instanceof Invalid ? { field: e.field, words: e.message } : { words: explain(e) });
        } finally {
            setBusy(false);
        }
    };
    const errorAt = (field?: string) => (failure?.field === field ? failure?.words : undefined);
    return { busy, error: errorAt(), errorAt, run, clear };
}
