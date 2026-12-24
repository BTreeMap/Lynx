import { useLocation, useMatch, useNavigate, useParams } from 'react-router-dom';
import { Pencil } from 'lucide-react';
import { Empty } from '#kit/Animal.tsx';
import type { Answer } from '#kit/answers.ts';
import { Button } from '#kit/Button.tsx';
import { CopyButton } from '#kit/Copy.tsx';
import { InPlace } from '#kit/InPlace.tsx';
import { Menu } from '#kit/Menu.tsx';
import { Unread } from '#kit/Unread.tsx';
import { Unroll } from '#kit/Unroll.tsx';
import { useAnswer, useStart } from '#kit/useAnswer.ts';
import { apiClient } from '../api';
import { lynx } from '../face';
import { historyOf, link, readable, showMoved } from '../sources';
import type { ShortenedUrl } from '../types';
import { buildShortLink, decodeShortCodeFromApi, linkPath, withoutHttps } from '../utils/url';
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
    const missing = code === null || answer.value === null;
    const url = answer.value ?? from?.url;
    return (
        <Page back={`/${from?.list ?? ''}`}>
            {missing ? (
                <Empty face={lynx}>This link does not exist</Empty>
            ) : url ? (
                <Loaded key={url.id} url={url} answer={answer} />
            ) : answer.tag === 'failed' ? (
                <Unread face={lynx} busy={answer.busy}>
                    {answer.error}
                </Unread>
            ) : (
                <Unroll ready={false} />
            )}
        </Page>
    );
};

const Loaded = ({ url, answer }: { url: ShortenedUrl; answer: Answer<ShortenedUrl | null> }) => {
    const { short_code: code } = url;
    const navigate = useNavigate();
    const location = useLocation();
    const editing = useMatch('/url/:shortCode/edit') !== null;
    const edit = (open: boolean) =>
        navigate(open ? `${linkPath(code)}/edit` : linkPath(code), { replace: true, state: location.state as unknown });
    const { items, question, error } = useLinkActions(url);
    const history = useAnswer(historyOf(code));
    const lead = async (destination: string, failure: string) =>
        showMoved(await apiClient.updateUrl(code, destination).catch(readable(failure)));

    const short = buildShortLink(code, url.redirect_base_url);
    return (
        <>
            <section className="head">
                <div>
                    <LinkTile url={url} large />
                    <div className="grow">
                        <h1 className="cut">{code}</h1>
                        <InPlace error={error ?? answer.error}>
                            {url.is_active ? (
                                <span className="soft cut">{withoutHttps(url.original_url)}</span>
                            ) : (
                                <span className="warn">Inactive</span>
                            )}
                        </InPlace>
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
                {question}
            </section>
            {editing && (
                <Edit answer={answer} onSave={(next) => lead(next, 'Could not save.')} onClose={() => edit(false)} />
            )}
            {url.clicks > 0 ? (
                <>
                    <Clicks url={url} />
                    <Breakdown code={code} />
                </>
            ) : (
                <Empty face={lynx}>No clicks yet</Empty>
            )}
            {history.tag === 'failed' ? (
                <Unread face={lynx} busy={history.busy}>
                    {history.error}
                </Unread>
            ) : (
                <Unroll ready={history.value !== undefined}>
                    {history.value && (
                        <History
                            destinations={destinationsOf(url, history.value)}
                            onRestore={(previous) => lead(previous, 'Could not restore.')}
                        />
                    )}
                </Unroll>
            )}
        </>
    );
};

// Fresh answer only: row may be old.
const Edit = ({ answer, ...rest }: { answer: Answer<ShortenedUrl | null>; onSave: (destination: string) => Promise<void>; onClose: () => void }) => {
    const start = useStart(answer);
    if (!start && answer.tag !== 'waiting' && answer.error) {
        return (
            <Unread face={lynx} busy={answer.tag === 'failed' && answer.busy}>
                {answer.error}
            </Unread>
        );
    }
    return <Unroll ready={Boolean(start)}>{start && <EditLink destination={start.original_url} {...rest} />}</Unroll>;
};
