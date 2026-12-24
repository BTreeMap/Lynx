import { useRef, useState, type FormEvent } from 'react';
import { Link as LinkIcon } from 'lucide-react';
import { Button } from '#kit/Button.tsx';
import { InPlace } from '#kit/InPlace.tsx';
import { Invalid } from '#kit/invalid.ts';
import { SIZE, tooLong } from '#kit/sizes.ts';
import { useAction } from '#kit/useAction.ts';
import { apiClient } from '../../api';
import type { ShortenedUrl } from '../../types';
import { extractErrorMessage, statusOf } from '../../utils/errorHandling';
import { normalizeOriginalUrl, withoutHttps } from '../../utils/url';

export const CreateLink = ({ base, onCreated }: { base?: string | null; onCreated: (url: ShortenedUrl) => void }) => {
    const [destination, setDestination] = useState('');
    const [code, setCode] = useState('');
    const { busy, error, errorAt, run, clear } = useAction();
    const badCode = errorAt('code');
    const first = useRef<HTMLInputElement>(null);

    const create = (event: FormEvent) => {
        event.preventDefault();
        if (busy) return;
        if (!destination.trim()) return first.current?.focus();
        const custom_code = code.trim() || undefined;
        void run(async () => {
            const long = tooLong('The destination', normalizeOriginalUrl(destination), SIZE.link);
            if (long) throw new Error(long);
            const longCode = tooLong('The short code', custom_code ?? '', SIZE.name);
            if (longCode) throw new Invalid('code', longCode);
            const url = await apiClient.createUrl({ url: destination, custom_code }).catch((cause: unknown): never => {
                const words = extractErrorMessage(cause, 'Could not create.');
                throw statusOf(cause) === 409 ? new Invalid('code', words) : new Error(words);
            });
            onCreated(url);
        });
    };

    return (
        <form className="field first" onSubmit={create} onChange={clear}>
            <LinkIcon size={20} aria-hidden />
            <InPlace error={error}>
                <input
                    ref={first}
                    aria-label="Destination"
                    placeholder="Paste a link"
                    inputMode="url"
                    autoCapitalize="none"
                    autoComplete="off"
                    spellCheck={false}
                    aria-invalid={Boolean(error)}
                    value={destination}
                    onChange={(event) => setDestination(event.target.value)}
                />
            </InPlace>
            <Button type="submit" kind="main" busy={busy}>
                Create
            </Button>
            {/* Appears with destination: page starts with one field. */}
            {(destination || code) && (
                <label className="code soft">
                    <InPlace error={badCode}>
                        <span className="line">
                            {base && withoutHttps(base).replace(/\/$/, '')}/
                            <input
                                aria-label="Short code"
                                placeholder="my-link"
                                autoCapitalize="none"
                                autoComplete="off"
                                spellCheck={false}
                                aria-invalid={Boolean(badCode)}
                                value={code}
                                onChange={(event) => setCode(event.target.value)}
                            />
                        </span>
                    </InPlace>
                </label>
            )}
        </form>
    );
};
