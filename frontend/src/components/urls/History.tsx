import { Undo2 } from 'lucide-react';
import { IconButton } from '#kit/Button.tsx';
import { UserId } from '#kit/Copy.tsx';
import { Patches } from '#kit/Tile.tsx';
import { day } from '#kit/words.ts';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import { withoutHttps } from '../../utils/url';
import type { Destination } from './destinations';

/** Every place the link has led to. A restore can be undone the same way, so it never asks. Where the link leads now there is none. */
export const History = ({ destinations, busy, onRestore }: { destinations: readonly Destination[]; busy: boolean; onRestore: (url: string) => void }) => {
    const user = currentUser(useAuth().state);
    return (
        <section className="group">
            <h2>History</h2>
            <ol>
                {destinations.map(({ key, url, by, at }) => (
                    <li key={key} className="time">
                        <Patches id={url} by={by && by !== user?.user_id ? by : undefined} />
                        <div className="grow">
                            <p className="cut">{withoutHttps(url)}</p>
                            <p className="soft small">
                                {day(at * 1000)}
                                {by && by !== user?.user_id && <> by <UserId id={by} /></>}
                            </p>
                        </div>
                        {url !== destinations[0].url && (
                            <span className="ends">
                                <IconButton label={`Restore ${withoutHttps(url)}`} icon={Undo2} disabled={busy} onClick={() => onRestore(url)} />
                            </span>
                        )}
                    </li>
                ))}
            </ol>
        </section>
    );
};
