import { useMemo, useState } from 'react';
import { useLocation, useSearchParams } from 'react-router-dom';
import { Download, Search, SlidersHorizontal, type LucideIcon } from 'lucide-react';
import { Empty } from '#kit/Animal.tsx';
import { changed, type Answer } from '#kit/answers.ts';
import { IconButton } from '#kit/Button.tsx';
import { CopyButton } from '#kit/Copy.tsx';
import { InPlace } from '#kit/InPlace.tsx';
import { Made } from '#kit/Made.tsx';
import { More } from '#kit/More.tsx';
import { SearchField } from '#kit/SearchField.tsx';
import type { Pages } from '#kit/pages.ts';
import { Unread } from '#kit/Unread.tsx';
import { Unroll } from '#kit/Unroll.tsx';
import { useAnswer, useKept } from '#kit/useAnswer.ts';
import { Whose } from '#kit/Whose.tsx';
import { authMode, currentUser } from '../auth/model';
import { lynx } from '../face';
import { useAuth } from '../hooks/useAuth';
import { links, moreLinks } from '../sources';
import type { ShortenedUrl } from '../types';
import { buildShortLink, withoutHttps } from '../utils/url';
import { Page } from './Page';
import { CreateLink } from './urls/CreateLink';
import { useLinkExport } from './urls/exportLinks';
import { FilterChips } from './urls/FilterChips';
import { isFiltered, NO_FILTERS, readFilters, writeFilters, type Filters } from './urls/filters';
import { LinkRow } from './urls/LinkRow';
import { LinkTile } from './urls/LinkTile';

export const Dashboard = () => {
    const [params, setParams] = useSearchParams();
    const filters = useMemo(() => readFilters(params), [params]);
    // Rows stay while next answer is on its way: typing never blinks.
    const [answer, isAsking] = useKept(useAnswer(links(filters)));
    const [made, setMade] = useState<ShortenedUrl | null>(null);

    return (
        <Page>
            {made ? (
                <Created url={made} onAgain={() => setMade(null)} />
            ) : (
                <CreateLink
                    base={answer.value?.items[0]?.redirect_base_url}
                    onCreated={(url) => {
                        setMade(url);
                        changed('links');
                    }}
                />
            )}
            <Links
                answer={answer}
                isAsking={isAsking}
                filters={filters}
                onFilter={(next) => setParams(writeFilters(next), { replace: true })}
            />
        </Page>
    );
};

const Created = ({ url, onAgain }: { url: ShortenedUrl; onAgain: () => void }) => {
    const link = buildShortLink(url.short_code, url.redirect_base_url);
    return (
        <Made
            tile={<LinkTile url={url} large />}
            name={link ? withoutHttps(link) : url.short_code}
            sub={withoutHttps(url.original_url)}
            again="New link"
            onAgain={onAgain}
        >
            {link && (
                <CopyButton text={link} autoFocus>
                    Copy
                </CopyButton>
            )}
        </Made>
    );
};

interface LinksProps {
    readonly answer: Answer<Pages<ShortenedUrl>>;
    readonly isAsking: boolean;
    readonly filters: Filters;
    readonly onFilter: (filters: Filters) => void;
}

const Links = ({ answer, isAsking, filters, onFilter }: LinksProps) => {
    const { value: list, error: unread } = answer;
    const { search: address } = useLocation();
    const { state } = useAuth();
    const user = currentUser(state);
    const exporting = useLinkExport();
    const [searching, setSearching] = useState(false);
    const [filtering, setFiltering] = useState(false);

    // Address holds search and filters. Closing one clears it.
    const searchOpen = searching || filters.q !== '';
    const filtersOpen = filtering || isFiltered({ ...filters, q: '', by: undefined });
    const toggleSearch = () => {
        setSearching(!searchOpen);
        if (filters.q) onFilter({ ...filters, q: '' });
    };
    const toggleFilters = () => {
        setFiltering(!filtersOpen);
        if (filtersOpen) onFilter({ ...NO_FILTERS, q: filters.q, by: filters.by });
    };

    return (
        <section className="group">
            <div className="line">
                <h2>
                    <InPlace error={exporting.error ?? (list && unread)}>
                        <span>Links</span>
                    </InPlace>
                </h2>
                {user?.user_id && (
                    <Whose
                        me={user.user_id}
                        everyone={user.is_admin && authMode(state) !== 'none'}
                        by={filters.by}
                        onChange={(by) => onFilter({ ...filters, by })}
                    />
                )}
                <span className="grow" />
                <span className="ends">
                    <Toggle label="Search" icon={Search} on={searchOpen} onClick={toggleSearch} />
                    <Toggle label="Filter" icon={SlidersHorizontal} on={filtersOpen} onClick={toggleFilters} />
                    <IconButton label="Export all links" icon={Download} busy={exporting.isExporting} onClick={exporting.exportJson} />
                </span>
            </div>
            {searchOpen && <SearchField q={filters.q} onSearch={(q) => onFilter({ ...filters, q })} onClose={toggleSearch} />}
            {filtersOpen && <FilterChips filters={filters} onChange={onFilter} />}
            {answer.tag === 'failed' ? (
                <Unread face={lynx} busy={answer.busy}>
                    {answer.error}
                </Unread>
            ) : (
                <Unroll ready={list !== undefined}>
                    {list?.items.length === 0 && (
                        <Empty face={lynx}>{isFiltered(filters) ? 'Nothing found' : 'No links yet'}</Empty>
                    )}
                    <ul className="list" aria-busy={isAsking}>
                        {list?.items.map((url) => <LinkRow key={url.id} url={url} list={address} />)}
                    </ul>
                </Unroll>
            )}
            <More next={list?.next ?? null} read={(next) => moreLinks(filters, next)} />
        </section>
    );
};

const Toggle = ({ on, ...rest }: { label: string; icon: LucideIcon; on: boolean; onClick: () => void }) => (
    <IconButton aria-pressed={on} {...rest} />
);
