import { useState } from 'react';
import { Link as LinkIcon } from 'lucide-react';
import { Button } from '#kit/Button.tsx';
import { InPlace } from '#kit/InPlace.tsx';
import { SIZE, tooLong } from '#kit/sizes.ts';
import { useAction } from '#kit/useAction.ts';
import { normalizeOriginalUrl } from '../../utils/url';

export const EditLink = ({ destination, onSave, onClose }: { destination: string; onSave: (destination: string) => Promise<void>; onClose: () => void }) => {
    const [draft, setDraft] = useState(destination);
    const { busy, error, run, clear } = useAction();
    return (
        <form
            className="field first"
            onSubmit={(event) => {
                event.preventDefault();
                if (draft.trim() === destination) return onClose();
                void run(async () => {
                    const problem = tooLong('The destination', normalizeOriginalUrl(draft), SIZE.link);
                    if (problem) throw new Error(problem);
                    await onSave(draft);
                    onClose();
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
                    onChange={(event) => setDraft(event.target.value)}
                    onKeyDown={(event) => event.key === 'Escape' && onClose()}
                />
            </InPlace>
            <Button type="submit" kind="main" busy={busy}>
                Save
            </Button>
        </form>
    );
};
