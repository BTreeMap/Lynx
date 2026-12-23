import { useMemo, useState } from 'react';
import { useLocation, useSearchParams } from 'react-router-dom';
import { Download, Search, SlidersHorizontal, type LucideIcon } from 'lucide-react';
import { Empty } from '#kit/Animal.tsx';
import { Button, IconButton } from '#kit/Button.tsx';
import { CopyButton } from '#kit/Copy.tsx';
import { Made } from '#kit/Made.tsx';
import { Note } from '#kit/Note.tsx';
import { lynx } from '../face';
import type { ShortenedUrl } from '../types';
import { buildShortLink, withoutScheme } from '../utils/url';
import { Page } from './Page';
import { CreateLink } from './urls/CreateLink';
import { useLinkExport } from './urls/exportLinks';
import { FilterChips } from './urls/FilterChips';
import { isFiltered, NO_FILTERS, readFilters, writeFilters, type Filters } from './urls/filters';
import { LinkRow } from './urls/LinkRow';
import { LinkTile } from './urls/LinkTile';
import { SearchField } from './urls/SearchField';
import { useLinkCollection, type LinkCollection } from './urls/useLinkCollection';

export const Dashboard = () => {
    const [params, setParams] = useSearchParams();
    const filters = useMemo(() => readFilters(params), [params]);
    const links = useLinkCollection(filters);
    const [made, setMade] = useState<ShortenedUrl | null>(null);

    return (
        <Page>
            {made ? (
                <Created url={made} onAgain={() => setMade(null)} />
            ) : (
                <CreateLink
                    base={links.state.items[0]?.redirect_base_url}
                    onCreated={(url) => {
                        setMade(url);
                        links.refresh();
                    }}
                />
            )}
            <Links
                links={links}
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
            name={link ? withoutScheme(link) : url.short_code}
            sub={withoutScheme(url.original_url)}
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

const Links = ({ links, filters, onFilter }: { links: LinkCollection; filters: Filters; onFilter: (filters: Filters) => void }) => {
    const { state } = links;
    const { search: address } = useLocation();
    const exporting = useLinkExport();
    const [searching, setSearching] = useState(false);
    const [filtering, setFiltering] = useState(false);

    // Search and filters in the address show, whoever opened them. Closing one clears it.
    const searchOpen = searching || filters.q !== '';
    const filtersOpen = filtering || isFiltered({ ...filters, q: '' });
    const toggleSearch = () => {
        setSearching(!searchOpen);
        if (filters.q) onFilter({ ...filters, q: '' });
    };
    const toggleFilters = () => {
        setFiltering(!filtersOpen);
        if (filtersOpen) onFilter({ ...NO_FILTERS, q: filters.q });
    };
    const error = state.error ?? exporting.error;

    return (
        <section className="group">
            <div className="line">
                <h2 className="grow">Links</h2>
                <span className="ends">
                    <Toggle label="Search" icon={Search} on={searchOpen} onClick={toggleSearch} />
                    <Toggle label="Filter" icon={SlidersHorizontal} on={filtersOpen} onClick={toggleFilters} />
                    <IconButton label="Export all links" icon={Download} busy={exporting.isExporting} onClick={exporting.exportJson} />
                </span>
            </div>
            {searchOpen && <SearchField q={filters.q} onSearch={(q) => onFilter({ ...filters, q })} onClose={toggleSearch} />}
            {filtersOpen && <FilterChips filters={filters} onChange={onFilter} />}
            {error && <Note>{error}</Note>}
            {state.phase === 'ready' && !state.error && state.items.length === 0 && (
                <Empty face={lynx}>{isFiltered(filters) ? 'Nothing found' : 'No links yet'}</Empty>
            )}
            <ul className="list">
                {state.items.map((url) => (
                    <LinkRow key={url.id} url={url} list={address} onChange={links.change} />
                ))}
            </ul>
            {state.cursor !== null && (
                <div className="line center">
                    <Button busy={state.phase === 'appending'} onClick={links.loadMore}>
                        Show more
                    </Button>
                </div>
            )}
        </section>
    );
};

const Toggle = ({ on, ...rest }: { label: string; icon: LucideIcon; on: boolean; onClick: () => void }) => (
    <IconButton aria-pressed={on} {...rest} />
);
