import { useState } from 'react';
import { Link as LinkIcon } from 'lucide-react';
import { Button } from '#kit/Button.tsx';

/** The destination, ready to change. Escape leaves it as it is. */
export const EditLink = ({ destination, busy, onSave, onClose }: { destination: string; busy: boolean; onSave: (destination: string) => void; onClose: () => void }) => {
    const [draft, setDraft] = useState(destination);
    return (
        <form
            className="field first"
            onSubmit={(event) => {
                event.preventDefault();
                if (draft.trim() === destination) return onClose();
                onSave(draft);
            }}
        >
            <LinkIcon size={20} aria-hidden />
            <input
                aria-label="Destination"
                autoFocus
                inputMode="url"
                autoCapitalize="none"
                autoComplete="off"
                spellCheck={false}
                value={draft}
                onChange={(event) => setDraft(event.target.value)}
                onKeyDown={(event) => event.key === 'Escape' && onClose()}
            />
            <Button type="submit" kind="main" busy={busy}>
                Save
            </Button>
        </form>
    );
};
