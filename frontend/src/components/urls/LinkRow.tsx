import { memo } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { MousePointerClick } from 'lucide-react';
import { CopyIcon } from '#kit/Copy.tsx';
import { Menu } from '#kit/Menu.tsx';
import { Note } from '#kit/Note.tsx';
import type { ShortenedUrl } from '../../types';
import { formatCount } from '../../utils/format';
import { buildShortLink, linkPath, withoutHttps } from '../../utils/url';
import { LinkTile } from './LinkTile';
import { useLinkActions } from './useLinkActions';

// What link's page gets from row that led there.
export interface LinkState {
    readonly list: string;
    readonly url: ShortenedUrl;
}

export interface LinkRowProps {
    readonly url: ShortenedUrl;
    /** Where Back on the page of the link leads. */
    readonly list: string;
}

/** Redraws only when its own link changed. */
export const LinkRow = memo(({ url, list }: LinkRowProps) => {
    const { short_code: code, is_active: active } = url;
    const navigate = useNavigate();
    const state: LinkState = { list, url };
    const { items, question, error } = useLinkActions(url, () => navigate(`${linkPath(code)}/edit`, { state }));
    const link = buildShortLink(code, url.redirect_base_url);
    return (
        <li>
            <div className={active ? 'row' : 'row off'}>
                <LinkTile url={url} />
                <Link to={linkPath(code)} state={state} className="what">
                    <span className="cut">{code}</span>
                    {active ? (
                        <span className="soft small cut">{withoutHttps(url.original_url)}</span>
                    ) : (
                        <span className="warn small">Inactive</span>
                    )}
                </Link>
                <span className="line soft small" title="Clicks">
                    <MousePointerClick size={16} role="img" aria-label="Clicks" />
                    {formatCount(url.clicks)}
                </span>
                <span className="ends">
                    {link && <CopyIcon text={link} label={`Copy ${code}`} />}
                    <Menu label={`More for ${code}`}>{items}</Menu>
                </span>
            </div>
            {error && <Note>{error}</Note>}
            {question}
        </li>
    );
});
LinkRow.displayName = 'LinkRow';
