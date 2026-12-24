import { useState } from 'react';
import { Button } from '#kit/Button.tsx';
import { Unread } from '#kit/Unread.tsx';
import { Unroll } from '#kit/Unroll.tsx';
import { useAnswer, useKept } from '#kit/useAnswer.ts';
import { day } from '#kit/words.ts';
import { lynx } from '../../face';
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

// At first. Last one leads to rest, so long view is as high as short one.
const ROWS = 6;

export const Breakdown = ({ code }: { code: string }) => {
    const [by, setBy] = useState<(typeof TABS)[number]['by']>('country');
    // Old rows stay until next are here: what is below keeps its place.
    const [answer, isAsking] = useKept(useAnswer(groups(code, by)));
    const { value } = answer;
    return (
        <section className="group">
            <div className="tabs" role="group" aria-label="Clicks by">
                {TABS.map((each) => (
                    <Button key={each.by} kind="quiet" aria-pressed={each.by === by} onClick={() => setBy(each.by)}>
                        {each.name}
                    </Button>
                ))}
            </div>
            {answer.tag === 'failed' ? (
                <Unread face={lynx} busy={answer.busy}>
                    {answer.error}
                </Unread>
            ) : (
                <Unroll ready={value !== undefined}>{value && <Bars key={by} groups={value} isAsking={isAsking} />}</Unroll>
            )}
        </section>
    );
};

const Bars = ({ groups, isAsking }: { groups: readonly Group[]; isAsking: boolean }) => {
    const [all, setAll] = useState(false);
    // Such as server without location database.
    if (groups.length === 0) return <p className="soft">Not recorded</p>;
    const shown = all || groups.length <= ROWS ? groups : groups.slice(0, ROWS - 1);
    return (
        <ul className="bars" aria-busy={isAsking}>
            {shown.map(({ key, name, clicks, length, at }) => (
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
            {shown.length < groups.length && (
                <li className="bar">
                    <Button kind="quiet" onClick={() => setAll(true)}>
                        {groups.length - shown.length} more
                    </Button>
                </li>
            )}
        </ul>
    );
};
