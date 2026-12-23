import { useMemo, useState } from 'react';
import { useLocation, useMatch, useNavigate, useParams } from 'react-router-dom';
import { Pencil } from 'lucide-react';
import { Empty } from '#kit/Animal.tsx';
import { Button } from '#kit/Button.tsx';
import { CopyButton } from '#kit/Copy.tsx';
import { Menu } from '#kit/Menu.tsx';
import { Note } from '#kit/Note.tsx';
import { apiClient } from '../api';
import { lynx } from '../face';
import { useRemoteQuery, type Fetcher } from '../hooks/useRemoteQuery';
import { messageOf, valueOf } from '../lib/remoteData';
import type { ShortenedUrl, UrlHistoryEntry } from '../types';
import { extractErrorMessage } from '../utils/errorHandling';
import { buildShortLink, decodeShortCodeFromApi, linkPath, withoutScheme } from '../utils/url';
import { Breakdown } from './analytics/Breakdown';
import { Clicks } from './analytics/Clicks';
import { Page } from './Page';
import { destinationsOf } from './urls/destinations';
import { EditLink } from './urls/EditLink';
import { History } from './urls/History';
import { LinkTile } from './urls/LinkTile';
import { useLinkActions } from './urls/useLinkActions';

const NO_SUCH_LINK = 'Lynx has no link with this short code.';
const LINK_NOT_LOADED = 'Lynx could not load this link. Reload the page to try again.';
const HISTORY_NOT_LOADED = 'Lynx could not load the history. Reload the page to try again.';

/** The list this page was opened from, searched and filtered as it was. */
const listOf = (state: unknown): string => (state as { list?: string } | null)?.list ?? '';

export const LinkPage = () => {
    const { shortCode = '' } = useParams();
    const location = useLocation();
    const code = useMemo(() => decodeShortCodeFromApi(shortCode), [shortCode]);
    const fetcher = useMemo<Fetcher<ShortenedUrl> | null>(
        () => (code === null ? null : (signal) => apiClient.getUrl(code, { signal })),
        [code],
    );
    const { state, replace } = useRemoteQuery(fetcher, LINK_NOT_LOADED);
    const url = valueOf(state);
    const error = code === null ? NO_SUCH_LINK : messageOf(state);
    return (
        <Page back={`/${listOf(location.state)}`}>
            {error && <Note>{error}</Note>}
            {url && <Loaded key={url.id} url={url} onChange={replace} />}
        </Page>
    );
};

const Loaded = ({ url, onChange }: { url: ShortenedUrl; onChange: (url: ShortenedUrl) => void }) => {
    const { short_code: code } = url;
    const navigate = useNavigate();
    const location = useLocation();
    const editing = useMatch('/url/:shortCode/edit') !== null;
    const edit = (open: boolean) =>
        navigate(open ? `${linkPath(code)}/edit` : linkPath(code), { replace: true, state: location.state as unknown });
    const { items, question, error } = useLinkActions(url, onChange);

    const history = useRemoteQuery(
        useMemo<Fetcher<readonly UrlHistoryEntry[]>>(() => (signal) => apiClient.getUrlHistory(code, { signal }), [code]),
        HISTORY_NOT_LOADED,
    );
    const entries = valueOf(history.state);
    const destinations = useMemo(() => entries && destinationsOf(url, entries), [url, entries]);
    const historyError = messageOf(history.state);

    const [busy, setBusy] = useState(false);
    const [saveError, setSaveError] = useState<string | null>(null);
    const lead = async (destination: string, failure: string) => {
        setBusy(true);
        setSaveError(null);
        try {
            const updated = await apiClient.updateUrl(code, destination);
            // The link and its history change on screen together.
            const after = await apiClient.getUrlHistory(code).catch(() => null);
            if (after) history.replace(after);
            onChange(updated);
            if (editing) edit(false);
        } catch (cause) {
            setSaveError(extractErrorMessage(cause, failure));
        } finally {
            setBusy(false);
        }
    };

    const link = buildShortLink(code, url.redirect_base_url);
    const problem = saveError ?? error;
    return (
        <>
            <section className="group">
                <div className="head">
                    <div>
                        <LinkTile url={url} large />
                        <div className="grow">
                            <h1 className="cut">{code}</h1>
                            {url.is_active ? (
                                <p className="soft cut">{withoutScheme(url.original_url)}</p>
                            ) : (
                                <p className="warn">Inactive</p>
                            )}
                        </div>
                    </div>
                    <div className="line">
                        {link && (
                            <CopyButton text={link} kind={editing ? '' : 'main'}>
                                Copy
                            </CopyButton>
                        )}
                        <Button icon={Pencil} aria-expanded={editing} onClick={() => edit(!editing)}>
                            Edit
                        </Button>
                        <Menu ring>{items}</Menu>
                    </div>
                </div>
                {problem && <Note>{problem}</Note>}
                {question}
            </section>
            {editing && (
                <EditLink
                    destination={url.original_url}
                    busy={busy}
                    onSave={(next) => void lead(next, 'Lynx could not save the destination. Try again.')}
                    onClose={() => edit(false)}
                />
            )}
            {url.clicks > 0 ? (
                <>
                    <Clicks url={url} />
                    <Breakdown code={code} />
                </>
            ) : (
                <Empty face={lynx}>No clicks yet</Empty>
            )}
            {historyError && <Note>{historyError}</Note>}
            {destinations && (
                <History
                    destinations={destinations}
                    busy={busy}
                    onRestore={(previous) => void lead(previous, 'Lynx could not restore the destination. Try again.')}
                />
            )}
        </>
    );
};
