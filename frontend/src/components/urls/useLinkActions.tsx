import { useState, type ReactNode } from 'react';
import { useNavigate } from 'react-router-dom';
import { ExternalLink, Fingerprint, Pencil, Power, PowerOff, UserRound } from 'lucide-react';
import { CopyItem } from '#kit/Copy.tsx';
import { MenuItem } from '#kit/Menu.tsx';
import { useConfirm } from '#kit/useConfirm.tsx';
import { apiClient } from '../../api';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import type { ShortenedUrl } from '../../types';
import { extractErrorMessage } from '../../utils/errorHandling';
import { NO_FILTERS, writeFilters } from './filters';
import { LinkTile } from './LinkTile';

export interface LinkActions {
    readonly items: ReactNode;
    readonly question: ReactNode;
    readonly error: string | null;
}

/** What the menu of a link offers, in its row and on its page. */
export const useLinkActions = (
    url: ShortenedUrl,
    onChange: (url: ShortenedUrl) => void,
    onEdit?: () => void,
): LinkActions => {
    const user = currentUser(useAuth().state);
    const navigate = useNavigate();
    const [question, confirm] = useConfirm();
    const [error, setError] = useState<string | null>(null);
    const { short_code: code, created_by: creator, is_active: active } = url;

    // Deactivating takes the link away from people, so it always asks. Reactivating only
    // brings it back.
    const power = async () => {
        const ask = {
            tile: <LinkTile url={url} large />,
            title: `Deactivate ${code}?`,
            body: 'The link stops working.',
            action: 'Deactivate',
        };
        if (active && !(await confirm(ask))) return;
        setError(null);
        try {
            await (active ? apiClient.deactivateUrl(code) : apiClient.reactivateUrl(code));
            onChange({ ...url, is_active: !active });
        } catch (cause) {
            const verb = active ? 'deactivate' : 'reactivate';
            setError(extractErrorMessage(cause, `Lynx could not ${verb} the link. Try again.`));
        }
    };

    const items = (
        <>
            {creator && creator !== user?.user_id && (
                <>
                    <MenuItem
                        icon={UserRound}
                        onSelect={() => navigate(`/?${writeFilters({ ...NO_FILTERS, by: creator })}`)}
                    >
                        All by this user
                    </MenuItem>
                    <CopyItem text={creator} icon={Fingerprint}>
                        Copy user ID
                    </CopyItem>
                </>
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
