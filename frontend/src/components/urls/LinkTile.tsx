import { Tile } from '#kit/Tile.tsx';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import type { ShortenedUrl } from '../../types';

export const LinkTile = ({ url, large }: { url: ShortenedUrl; large?: boolean }) => {
    const user = currentUser(useAuth().state);
    const stranger = url.created_by !== user?.user_id && url.created_by;
    return <Tile id={url.short_code} large={large} by={stranger || undefined} />;
};
