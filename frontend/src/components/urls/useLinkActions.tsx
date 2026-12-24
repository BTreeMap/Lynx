import type { ReactNode } from 'react';
import { useNavigate } from 'react-router-dom';
import { ExternalLink, Pencil, Power, PowerOff } from 'lucide-react';
import { MenuItem } from '#kit/Menu.tsx';
import { useAction } from '#kit/useAction.ts';
import { useConfirm } from '#kit/useConfirm.tsx';
import { UserItems } from '#kit/Whose.tsx';
import { apiClient } from '../../api';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import { readable, showLink } from '../../sources';
import type { ShortenedUrl } from '../../types';
import { NO_FILTERS, writeFilters } from './filters';
import { LinkTile } from './LinkTile';

export interface LinkActions {
    readonly items: ReactNode;
    readonly question: ReactNode;
    readonly error: string | undefined;
}

/** For row and page alike. */
export const useLinkActions = (url: ShortenedUrl, onEdit?: () => void): LinkActions => {
    const user = currentUser(useAuth().state);
    const navigate = useNavigate();
    const [question, confirm] = useConfirm();
    const { error, run } = useAction();
    const { short_code: code, created_by: creator, is_active: active } = url;

    // Deactivate cuts people off, so asks. Reactivate undoes itself.
    const power = async () => {
        const ask = {
            tile: <LinkTile url={url} large />,
            title: `Deactivate ${code}?`,
            body: 'The link stops working.',
            action: 'Deactivate',
        };
        if (active && !(await confirm(ask))) return;
        void run(async () => {
            const [change, failure] = active
                ? [apiClient.deactivateUrl(code), 'Could not deactivate.']
                : [apiClient.reactivateUrl(code), 'Could not reactivate.'];
            await change.catch(readable(failure));
            showLink({ ...url, is_active: !active });
        });
    };

    const items = (
        <>
            {creator && creator !== user?.user_id && (
                <UserItems
                    id={creator}
                    onAll={() => navigate(`/?${writeFilters({ ...NO_FILTERS, by: creator })}`)}
                />
            )}
            <MenuItem icon={ExternalLink} href={url.original_url}>
                Open destination
            </MenuItem>
            {onEdit && (
                <MenuItem icon={Pencil} onSelect={onEdit}>
                    Edit
                </MenuItem>
            )}
            {user?.is_admin && (
                <MenuItem icon={active ? Power : PowerOff} onSelect={() => void power()}>
                    {active ? 'Deactivate' : 'Reactivate'}
                </MenuItem>
            )}
        </>
    );
    return { items, question, error };
};
