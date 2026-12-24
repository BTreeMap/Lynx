import { useEffect, useRef, useState } from "react";
import { timeFor } from "./useBrief.ts";

export type Copying = "idle" | "busy" | "done" | "failed";

// Safari copies only during tap, so promise itself goes to clipboard.
export function useCopy(text: string | (() => Promise<string>), ms = 1500, after?: () => void) {
    const [state, setState] = useState<Copying>("idle");
    const timer = useRef<number>(undefined);
    useEffect(() => () => window.clearTimeout(timer.current), []);

    const settle = (result: "done" | "failed") => {
        window.clearTimeout(timer.current);
        setState(result);
        const back = () => {
            setState("idle");
            if (result === "done") after?.();
        };
        timer.current = window.setTimeout(back, result === "done" ? ms : timeFor(""));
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
