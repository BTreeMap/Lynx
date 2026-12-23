import { useState, useSyncExternalStore } from "react";
import { ahead, Look, WAITING, type Answer, type Fresh, type Source } from "./answers.ts";

const nothing = () => () => {};
const waiting = () => WAITING;

// Source's answer on this screen. No source: waits.
export function useAnswer<T>(source: Source<T> | null): Answer<T> {
    const [look, setLook] = useState(() => source && new Look(source));
    if (look?.key !== source?.key) setLook(source && new Look(source));
    return useSyncExternalStore<Answer<T>>(look?.open ?? nothing, look?.answer ?? waiting);
}

// One place, one question after another: old answer stays until new one here. Second value: it does.
// Give that to `aria-busy`, long waits pale.
export function useKept<T>(answer: Answer<T>): [Answer<T>, boolean] {
    const [kept, setKept] = useState(answer);
    if (answer.tag === "waiting") return kept.value === undefined ? [answer, false] : [kept, true];
    if (answer !== kept) setKept(answer);
    return [answer, false];
}

// Form starts from first fresh answer. Later ones never change it under user.
export function useStart<T>(answer: Answer<T>): T | undefined {
    const [start, setStart] = useState<Fresh<T>>();
    if (!start && answer.tag === "fresh") setStart(answer);
    return start?.value;
}

// ms. Pointer or finger that rests will press. Sweep and scroll will not.
const REST = 65;
let resting: number | undefined;
const stop = () => window.clearTimeout(resting);

// For a link: reads what its page needs. Mouse button down: at once.
export function readAhead(sources: () => readonly Source<unknown>[]) {
    const go = () => {
        stop();
        ahead(...sources());
    };
    return {
        onPointerEnter: () => {
            stop();
            resting = window.setTimeout(go, REST);
        },
        onPointerDown: (e: { pointerType: string }) => e.pointerType === "mouse" && go(),
        onPointerLeave: stop,
        onPointerCancel: stop,
        onFocus: go,
    };
}
