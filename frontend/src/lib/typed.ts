// Same file in Lynx and Serval.
import { useEffect, useEffectEvent, useState } from "react";

const read = <T>(key: string): Partial<T> => {
    try {
        return JSON.parse(sessionStorage.getItem(key) ?? "{}") as Partial<T>;
    } catch {
        return {};
    }
};

const write = (key: string, typed: object): void => {
    try {
        if (Object.keys(typed).length) sessionStorage.setItem(key, JSON.stringify(typed));
        else sessionStorage.removeItem(key);
    } catch {
        // Too long, or browser keeps nothing: a reload loses it, as it would anyway.
    }
};

/**
 * Fields of a form that `user` fills in. An ended sign-in needs a reload, and a phone drops a page that is out of sight: what was
 * typed outlives both, in its tab. Only that: every other field is as `start` says, since someone else may have changed it.
 */
export function useTyped<T extends object>(user: string | undefined, start: T): [T, (change: Partial<T>) => void] {
    const [key] = useState(() => `typed:${user}:${window.location.pathname}`);
    const [typed, setTyped] = useState(() => read<T>(key));
    const keep = useEffectEvent(() => write(key, typed));
    const isTyped = Object.keys(typed).length > 0;
    useEffect(() => {
        if (!isTyped) return;
        const leave = () => keep();
        // Phones tell nothing after this one.
        document.addEventListener("visibilitychange", leave);
        // For Firefox: with an opener policy it forgets what is stored any later, if next page is of another site.
        window.addEventListener("beforeunload", leave);
        return () => {
            document.removeEventListener("visibilitychange", leave);
            window.removeEventListener("beforeunload", leave);
        };
    }, [isTyped]);
    useEffect(() => () => write(key, {}), [key]);
    return [{ ...start, ...typed }, (change) => setTyped((now) => ({ ...now, ...change }))];
}
