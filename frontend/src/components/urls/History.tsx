import { Undo2 } from 'lucide-react';
import { day, IconButton, InPlace, Patches, useAction, UserId } from 'noiseless';
import { currentUser } from '../../auth/model';
import { useAuth } from '../../hooks/useAuth';
import { withoutHttps } from '../../utils/url';
import type { Destination } from './destinations';

export const History = ({ destinations, onRestore }: { destinations: readonly Destination[]; onRestore: (url: string) => Promise<void> }) => (
    <section className="group">
        <h2>History</h2>
        <ol>
            {destinations.map((each) => (
                <Entry key={each.key} destination={each} isNow={each.url === destinations[0].url} onRestore={onRestore} />
            ))}
        </ol>
    </section>
);

/** Restore undoes itself, so never asks. */
const Entry = ({ destination: { url, by: chooser, at }, isNow, onRestore }: { destination: Destination; isNow: boolean; onRestore: (url: string) => Promise<void> }) => {
    const user = currentUser(useAuth().state);
    const { busy, error, run } = useAction();
    const by = chooser && chooser !== user?.user_id ? chooser : undefined;
    return (
        <li className="time">
            <Patches id={url} by={by} />
            <div className="grow">
                <p className="cut">{withoutHttps(url)}</p>
                <InPlace error={error}>
                    <span className="soft small">
                        {day(at * 1000)}
                        {by && <> by <UserId id={by} /></>}
                    </span>
                </InPlace>
            </div>
            {!isNow && (
                <span className="ends">
                    <IconButton label={`Restore ${withoutHttps(url)}`} icon={Undo2} busy={busy} onClick={() => run(() => onRestore(url))} />
                </span>
            )}
        </li>
    );
};
