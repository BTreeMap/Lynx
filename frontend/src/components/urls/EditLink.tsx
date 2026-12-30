import { Link as LinkIcon } from 'lucide-react';
import { Button, InPlace, SIZE, tooLong, useAction } from 'noiseless';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import { useTyped } from '../../lib/typed';
import { normalizeOriginalUrl } from '../../utils/url';

export const EditLink = ({ destination, onSave, onClose }: { destination: string; onSave: (destination: string) => Promise<void>; onClose: () => void }) => {
    const [{ draft }, set] = useTyped(currentUser(useAuth().state)?.user_id, { draft: destination });
    const { busy, error, run, clear } = useAction();
    return (
        <form
            className="field first"
            onSubmit={(event) => {
                event.preventDefault();
                if (draft.trim() === destination) return onClose();
                void run(async (isHere) => {
                    const problem = tooLong(normalizeOriginalUrl(draft), SIZE.link);
                    if (problem) throw new Error(problem);
                    await onSave(draft);
                    if (isHere()) onClose();
                });
            }}
            onChange={clear}
        >
            <LinkIcon size={20} aria-hidden />
            <InPlace error={error}>
                <input
                    aria-label="Destination"
                    autoFocus
                    inputMode="url"
                    autoCapitalize="none"
                    autoComplete="off"
                    spellCheck={false}
                    aria-invalid={Boolean(error)}
                    value={draft}
                    onChange={(event) => set({ draft: event.target.value })}
                    onKeyDown={(event) => event.key === 'Escape' && onClose()}
                />
            </InPlace>
            <Button type="submit" kind="main" busy={busy}>
                Save
            </Button>
        </form>
    );
};
