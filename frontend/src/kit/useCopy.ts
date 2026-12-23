import { useEffect, useRef, useState } from "react";

export type Copying = "idle" | "busy" | "done" | "failed";

// Copies text, or text still on its way. Safari allows a copy only while it handles the tap, so the
// promise itself goes to the clipboard, not its answer later. The result shows for ms, then `after` runs.
export function useCopy(text: string | (() => Promise<string>), ms = 1500, after?: () => void) {
    const [state, setState] = useState<Copying>("idle");
    const timer = useRef<number>(undefined);
    useEffect(() => () => window.clearTimeout(timer.current), []);

    const settle = (result: Copying) => {
        window.clearTimeout(timer.current);
        setState(result);
        timer.current = window.setTimeout(() => {
            setState("idle");
            after?.();
        }, ms);
    };
    const copy = async () => {
        if (state === "busy") return;
        try {
            if (typeof text === "string") {
                await navigator.clipboard.writeText(text);
            } else {
                setState("busy");
                const blob = text().then((t) => new Blob([t], { type: "text/plain" }));
                await navigator.clipboard.write([new ClipboardItem({ "text/plain": blob })]);
            }
            settle("done");
        } catch {
            settle("failed");
        }
    };
    return [state, copy] as const;
}
