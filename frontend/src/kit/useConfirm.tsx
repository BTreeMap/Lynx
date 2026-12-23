import { useRef, useState, type ReactNode } from "react";
import { Question, type Ask } from "./Question.tsx";

// One question at a time. Escape, the backdrop and Cancel all say no.
export function useConfirm(): [ReactNode, (ask: Ask) => Promise<boolean>] {
    const [ask, setAsk] = useState<Ask | null>(null);
    const answer = useRef<(yes: boolean) => void>(() => {});
    const confirm = (next: Ask) => {
        setAsk(next);
        return new Promise<boolean>((resolve) => {
            answer.current = resolve;
        });
    };
    const finish = (yes: boolean) => {
        setAsk(null);
        answer.current(yes);
    };
    return [ask && <Question ask={ask} onAnswer={finish} />, confirm];
}
