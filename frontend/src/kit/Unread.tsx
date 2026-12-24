import { Empty, type Face } from "./Animal.tsx";
import { retry } from "./answers.ts";
import { Button } from "./Button.tsx";

// One sentence alone, as on any empty screen: no full stop.
const alone = (words: string) => (/^[^.]+\.$/.test(words) ? words.slice(0, -1) : words);

// Nothing to show: it could not be loaded. One press asks again for all that failed on this page.
export function Unread({ face, busy, onRetry = retry, children }: { face: Face; busy: boolean; onRetry?: () => void; children: string }) {
    return (
        <div className="unread" role="status">
            <Empty face={face}>{alone(children)}</Empty>
            <Button busy={busy} onClick={onRetry}>
                Try again
            </Button>
        </div>
    );
}
