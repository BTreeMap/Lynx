import { useState } from 'react';
import { useLocation, useMatch, useNavigate, useParams } from 'react-router-dom';
import { Pencil } from 'lucide-react';
import { Empty } from '#kit/Animal.tsx';
import type { Answer } from '#kit/answers.ts';
import { Button } from '#kit/Button.tsx';
import { CopyButton } from '#kit/Copy.tsx';
import { Menu } from '#kit/Menu.tsx';
import { Note } from '#kit/Note.tsx';
import { SIZE, tooLong } from '#kit/sizes.ts';
import { Unroll } from '#kit/Unroll.tsx';
import { useAnswer, useStart } from '#kit/useAnswer.ts';
import { apiClient } from '../api';
import { lynx } from '../face';
import { historyOf, link, showMoved } from '../sources';
import type { ShortenedUrl } from '../types';
import { extractErrorMessage } from '../utils/errorHandling';
import { buildShortLink, decodeShortCodeFromApi, linkPath, normalizeOriginalUrl, withoutHttps } from '../utils/url';
import { Breakdown } from './analytics/Breakdown';
import { Clicks } from './analytics/Clicks';
import { Page } from './Page';
import { destinationsOf } from './urls/destinations';
import { EditLink } from './urls/EditLink';
import { History } from './urls/History';
import type { LinkState } from './urls/LinkRow';
import { LinkTile } from './urls/LinkTile';
import { useLinkActions } from './urls/useLinkActions';

export const LinkPage = () => {
    const { shortCode = '' } = useParams();
    // Pressed row is enough for page, before first answer.
    const from = useLocation().state as LinkState | null;
    const code = decodeShortCodeFromApi(shortCode);
    const answer = useAnswer(code === null ? null : link(code));
    const url = answer.value ?? from?.url;
    const error = code === null ? 'Lynx has no link with this short code.' : answer.error;
    return (
        <Page back={`/${from?.list ?? ''}`}>
            {error && <Note>{error}</Note>}
            {url && <Loaded key={url.id} url={url} answer={answer} />}
            {!url && !error && <Unroll ready={false} />}
        </Page>
    );
};

const Loaded = ({ url, answer }: { url: ShortenedUrl; answer: Answer<ShortenedUrl> }) => {
    const { short_code: code } = url;
    const navigate = useNavigate();
    const location = useLocation();
    const editing = useMatch('/url/:shortCode/edit') !== null;
    const edit = (open: boolean) =>
        navigate(open ? `${linkPath(code)}/edit` : linkPath(code), { replace: true, state: location.state as unknown });
    const { items, question, error } = useLinkActions(url);
    const { value: entries, error: historyError } = useAnswer(historyOf(code));

    const [busy, setBusy] = useState(false);
    const [saveError, setSaveError] = useState<string | null>(null);
    const lead = async (destination: string, failure: string) => {
        setBusy(true);
        setSaveError(null);
        try {
            await showMoved(await apiClient.updateUrl(code, destination));
            if (editing) edit(false);
        } catch (cause) {
            setSaveError(extractErrorMessage(cause, failure));
        } finally {
            setBusy(false);
        }
    };

    const short = buildShortLink(code, url.redirect_base_url);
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
                                <p className="soft cut">{withoutHttps(url.original_url)}</p>
                            ) : (
                                <p className="warn">Inactive</p>
                            )}
                        </div>
                    </div>
                    <div className="line">
                        {short && (
                            <CopyButton text={short} kind={editing ? '' : 'main'}>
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
                <Edit
                    answer={answer}
                    busy={busy}
                    onSave={(next) => {
                        const message = tooLong('The destination', normalizeOriginalUrl(next), SIZE.link);
                        if (message) return setSaveError(message);
                        void lead(next, 'Lynx could not save the destination. Try again.');
                    }}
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
            {(entries || !historyError) && (
                <Unroll ready={entries !== undefined}>
                    {entries && (
                        <History
                            destinations={destinationsOf(url, entries)}
                            busy={busy}
                            onRestore={(previous) => void lead(previous, 'Lynx could not restore the destination. Try again.')}
                        />
                    )}
                </Unroll>
            )}
        </>
    );
};

// Fresh answer only: row may be old.
const Edit = ({ answer, ...rest }: { answer: Answer<ShortenedUrl>; busy: boolean; onSave: (destination: string) => void; onClose: () => void }) => {
    const start = useStart(answer);
    if (!start && answer.error) return null;
    return <Unroll ready={start !== undefined}>{start && <EditLink destination={start.original_url} {...rest} />}</Unroll>;
};
