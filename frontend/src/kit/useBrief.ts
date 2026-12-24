import { useEffect, useState } from "react";

// ms. To notice, then 17 characters a second, as subtitles give adults.
export const timeFor = (words: string) => Math.max(2000, 750 + 60 * words.length);

// `words` until read, or until `hide`. Same words again start anew: they are gone while work runs.
export function useBrief(words: string | undefined): [shown: string | undefined, hide: () => void] {
    const [read, setRead] = useState<string>();
    if (!words && read) setRead(undefined);
    const hide = () => setRead(words);
    useEffect(() => {
        if (!words) return;
        const timer = window.setTimeout(() => setRead(words), timeFor(words));
        return () => window.clearTimeout(timer);
    }, [words]);
    return [words === read ? undefined : words, hide];
}
