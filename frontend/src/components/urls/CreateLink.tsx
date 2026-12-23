import { useRef, useState, type FormEvent } from 'react';
import { Link as LinkIcon } from 'lucide-react';
import { Button } from '#kit/Button.tsx';
import { Note } from '#kit/Note.tsx';
import { apiClient } from '../../api';
import { shortCodeMaxLength } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import type { ShortenedUrl } from '../../types';
import { extractErrorMessage } from '../../utils/errorHandling';
import { withoutHttps } from '../../utils/url';

type Creating =
    | { readonly tag: 'idle' }
    | { readonly tag: 'busy' }
    | { readonly tag: 'failed'; readonly message: string };

export const CreateLink = ({ base, onCreated }: { base?: string | null; onCreated: (url: ShortenedUrl) => void }) => {
    const { state } = useAuth();
    const [destination, setDestination] = useState('');
    const [code, setCode] = useState('');
    const [creating, setCreating] = useState<Creating>({ tag: 'idle' });
    const first = useRef<HTMLInputElement>(null);

    const create = async (event: FormEvent) => {
        event.preventDefault();
        if (creating.tag === 'busy') return;
        if (!destination.trim()) return first.current?.focus();
        setCreating({ tag: 'busy' });
        try {
            const custom_code = code.trim() || undefined;
            onCreated(await apiClient.createUrl({ url: destination, custom_code }));
        } catch (cause) {
            const message = extractErrorMessage(cause, 'Lynx could not create the link. Try again.');
            setCreating({ tag: 'failed', message });
        }
    };

    return (
        <section className="group">
            <form className="field first" onSubmit={(event) => void create(event)}>
                <LinkIcon size={20} aria-hidden />
                <input
                    ref={first}
                    aria-label="Destination"
                    placeholder="Paste a link"
                    inputMode="url"
                    autoCapitalize="none"
                    autoComplete="off"
                    spellCheck={false}
                    value={destination}
                    onChange={(event) => setDestination(event.target.value)}
                />
                <Button type="submit" kind="main" busy={creating.tag === 'busy'}>
                    Create
                </Button>
                {/* Waits for a destination, so that the page starts with one field. */}
                {(destination || code) && (
                    <label className="line code soft">
                        {base && withoutHttps(base).replace(/\/$/, '')}/
                        <input
                            aria-label="Short code"
                            placeholder="my-link"
                            autoCapitalize="none"
                            autoComplete="off"
                            spellCheck={false}
                            maxLength={shortCodeMaxLength(state)}
                            value={code}
                            onChange={(event) => setCode(event.target.value)}
                        />
                    </label>
                )}
            </form>
            {creating.tag === 'failed' && <Note>{creating.message}</Note>}
        </section>
    );
};
