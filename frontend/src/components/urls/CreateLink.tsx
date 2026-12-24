import { useRef, useState, type FormEvent } from 'react';
import { Link as LinkIcon } from 'lucide-react';
import { Button } from '#kit/Button.tsx';
import { Note } from '#kit/Note.tsx';
import { SIZE, tooLong } from '#kit/sizes.ts';
import { apiClient } from '../../api';
import type { ShortenedUrl } from '../../types';
import { extractErrorMessage } from '../../utils/errorHandling';
import { normalizeOriginalUrl, withoutHttps } from '../../utils/url';

type Creating =
    | { readonly tag: 'idle' }
    | { readonly tag: 'busy' }
    | { readonly tag: 'failed'; readonly message: string };

export const CreateLink = ({ base, onCreated }: { base?: string | null; onCreated: (url: ShortenedUrl) => void }) => {
    const [destination, setDestination] = useState('');
    const [code, setCode] = useState('');
    const [creating, setCreating] = useState<Creating>({ tag: 'idle' });
    const first = useRef<HTMLInputElement>(null);

    const create = async (event: FormEvent) => {
        event.preventDefault();
        if (creating.tag === 'busy') return;
        if (!destination.trim()) return first.current?.focus();
        const custom_code = code.trim() || undefined;
        const message =
            tooLong('The destination', normalizeOriginalUrl(destination), SIZE.link) ??
            tooLong('The short code', custom_code ?? '', SIZE.name);
        if (message) return setCreating({ tag: 'failed', message });
        setCreating({ tag: 'busy' });
        try {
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
                {/* Appears with destination: page starts with one field. */}
                {(destination || code) && (
                    <label className="line code soft">
                        {base && withoutHttps(base).replace(/\/$/, '')}/
                        <input
                            aria-label="Short code"
                            placeholder="my-link"
                            autoCapitalize="none"
                            autoComplete="off"
                            spellCheck={false}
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
