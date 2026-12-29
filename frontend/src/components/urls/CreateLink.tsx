import { useRef, type FormEvent } from 'react';
import { Link as LinkIcon } from 'lucide-react';
import { Button, InPlace, Invalid, SIZE, tooLong, useAction } from 'noiseless';
import { apiClient } from '../../api';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import { useTyped } from '../../lib/typed';
import { changing } from '../../sources';
import type { ShortenedUrl } from '../../types';
import { statusOf } from '../../utils/errorHandling';
import { normalizeOriginalUrl, withoutHttps } from '../../utils/url';

export const CreateLink = ({ base, onCreated }: { base?: string | null; onCreated: (url: ShortenedUrl) => void }) => {
    const [{ destination, code }, set] = useTyped(currentUser(useAuth().state)?.user_id, { destination: '', code: '' });
    const { busy, error, errorAt, run, clear } = useAction();
    const badCode = errorAt('code');
    const first = useRef<HTMLInputElement>(null);

    const create = (event: FormEvent) => {
        event.preventDefault();
        if (!destination.trim()) return first.current?.focus();
        const custom_code = code.trim() || undefined;
        void run(async () => {
            const long = tooLong(normalizeOriginalUrl(destination), SIZE.link);
            if (long) throw new Error(long);
            const longCode = tooLong(custom_code ?? '', SIZE.name);
            if (longCode) throw new Invalid('code', longCode);
            // Browser drops these parts from an address. Server refuses them too.
            if (custom_code?.split('/').some((part) => part === '.' || part === '..')) throw new Invalid('code', 'Not a usable short code');
            const creating = apiClient.createUrl({ url: destination, custom_code });
            const url = await changing(creating, 'Could not create').catch((error: Error): never => {
                throw statusOf(error.cause) === 409 ? new Invalid('code', error.message) : error;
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
                    onChange={(event) => set({ destination: event.target.value })}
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
                                onChange={(event) => set({ code: event.target.value })}
                            />
                        </span>
                    </InPlace>
                </label>
            )}
        </form>
    );
};
