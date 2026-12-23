import { useState } from 'react';
import { Button } from '#kit/Button.tsx';
import { Note } from '#kit/Note.tsx';
import { Unroll } from '#kit/Unroll.tsx';
import { useAnswer, useKept } from '#kit/useAnswer.ts';
import { day } from '#kit/words.ts';
import { groups } from '../../sources';
import { formatCount, formatHour } from '../../utils/format';
import type { Group } from './dimensions';

const TABS = [
    { name: 'Country', by: 'country' },
    { name: 'Region', by: 'region' },
    { name: 'City', by: 'city' },
    { name: 'Network', by: 'asn' },
    { name: 'Recent', by: 'latest' },
] as const;

/** Where the clicks came from, one view at a time. Each is read when it is opened. */
export const Breakdown = ({ code }: { code: string }) => {
    const [by, setBy] = useState<(typeof TABS)[number]['by']>('country');
    // Old view's rows stay until next ones are here: what is below keeps its place.
    const [{ value, error }, isAsking] = useKept(useAnswer(groups(code, by)));
    return (
        <section className="group">
            <div className="tabs" role="group" aria-label="Clicks by">
                {TABS.map((each) => (
                    <Button key={each.by} kind="quiet" aria-pressed={each.by === by} onClick={() => setBy(each.by)}>
                        {each.name}
                    </Button>
                ))}
            </div>
            {error && <Note>{error}</Note>}
            {(value || !error) && (
                <Unroll ready={value !== undefined}>{value && <Bars key={by} groups={value} isAsking={isAsking} />}</Unroll>
            )}
        </section>
    );
};

const Bars = ({ groups, isAsking }: { groups: readonly Group[]; isAsking: boolean }) => {
    // Such as server without location database.
    if (groups.length === 0) return <p className="soft">Not recorded</p>;
    return (
        <ul className="bars" aria-busy={isAsking}>
            {groups.map(({ key, name, clicks, length, at }) => (
                <li key={key} className="bar">
                    {length > 0 && <i style={{ width: `${100 * length}%` }} />}
                    <span className="grow cut">{name}</span>
                    {at !== undefined && (
                        <span className="soft">
                            {day(at * 1000)}, {formatHour(at)}
                        </span>
                    )}
                    <span className="count soft">{formatCount(clicks)}</span>
                </li>
            ))}
        </ul>
    );
};
