import { useEffect, useId, useRef, type ReactNode } from "react";
import { Button } from "./Button.tsx";

export interface Ask {
    tile: ReactNode;
    title: string;
    body: string;
    action: string;
    // Cannot be undone: the action is red and the focus starts on Cancel.
    danger?: boolean;
    // Offers "Do not ask again", and runs when the user agrees with it ticked.
    onStop?: () => void;
}

export function Question({ ask, onAnswer }: { ask: Ask; onAnswer: (yes: boolean) => void }) {
    const dialog = useRef<HTMLDialogElement>(null);
    const stop = useRef<HTMLInputElement>(null);
    const first = useRef<HTMLButtonElement>(null);
    const id = useId();
    useEffect(() => {
        if (!dialog.current?.open) dialog.current?.showModal();
        first.current?.focus();
    }, []);

    return (
        <dialog ref={dialog} className="dialog" aria-labelledby={`${id}t`} aria-describedby={`${id}b`} onClose={() => onAnswer(false)} onClick={(e) => e.target === e.currentTarget && onAnswer(false)}>
            <div className="group">
                <div className="line center">{ask.tile}</div>
                <div>
                    <h2 id={`${id}t`} className="serif">
                        {ask.title}
                    </h2>
                    <p id={`${id}b`} className="soft">
                        {ask.body}
                    </p>
                </div>
                {ask.onStop && (
                    <label className="line center">
                        <input ref={stop} type="checkbox" />
                        Do not ask again
                    </label>
                )}
                <div className="choices">
                    <Button ref={ask.danger ? first : undefined} onClick={() => onAnswer(false)}>
                        Cancel
                    </Button>
                    <Button
                        kind={ask.danger ? "danger" : "main"}
                        ref={ask.danger ? undefined : first}
                        onClick={() => {
                            if (stop.current?.checked) ask.onStop?.();
                            onAnswer(true);
                        }}
                    >
                        {ask.action}
                    </Button>
                </div>
            </div>
        </dialog>
    );
}
