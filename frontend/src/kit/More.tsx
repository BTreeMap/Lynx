import { Button } from "./Button.tsx";
import { useAction } from "./useAction.ts";
import { useBrief } from "./useBrief.ts";

// `next` null: no more pages.
export function More({ next, read }: { next: string | null; read: (next: string) => Promise<void> }) {
    const { busy, error, run } = useAction();
    const [failed] = useBrief(error && "Could not load. Try again");
    if (next === null) return null;
    return (
        <div className="line center">
            <Button kind={failed ? "danger" : ""} busy={busy} onClick={() => run(() => read(next))}>
                {failed ?? "Show more"}
            </Button>
        </div>
    );
}
