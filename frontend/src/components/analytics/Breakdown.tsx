import { useMemo, useState } from 'react';
import { Button } from '#kit/Button.tsx';
import { Note } from '#kit/Note.tsx';
import { day } from '#kit/words.ts';
import { apiClient } from '../../api';
import { useRemoteQuery, type Fetcher } from '../../hooks/useRemoteQuery';
import { messageOf, valueOf } from '../../lib/remoteData';
import type { AnalyticsAggregateResponse, AnalyticsResponse } from '../../types';
import { formatCount, formatHour } from '../../utils/format';
import { NOT_LOADED } from './Clicks';
import { placeOf, toGroups, type Dimension } from './dimensions';

const TABS = [
    { name: 'Country', dimension: 'country' },
    { name: 'Region', dimension: 'region' },
    { name: 'City', dimension: 'city' },
    { name: 'Network', dimension: 'asn' },
    { name: 'Recent', dimension: null },
] as const;

const LIMIT = 20;

/** Where the clicks came from, one view at a time. Each is read when it is opened. */
export const Breakdown = ({ code }: { code: string }) => {
    const [tab, setTab] = useState<(typeof TABS)[number]>(TABS[0]);
    return (
        <section className="group">
            <div className="tabs" role="group" aria-label="Clicks by">
                {TABS.map((each) => (
                    <Button key={each.name} kind="quiet" aria-pressed={each === tab} onClick={() => setTab(each)}>
                        {each.name}
                    </Button>
                ))}
            </div>
            {tab.dimension ? <Groups code={code} dimension={tab.dimension} /> : <Recent code={code} />}
        </section>
    );
};

const Groups = ({ code, dimension }: { code: string; dimension: Dimension }) => {
    const fetcher = useMemo<Fetcher<AnalyticsAggregateResponse>>(
        () => (signal) => apiClient.getAnalyticsAggregate(code, { groupBy: dimension, limit: LIMIT, signal }),
        [code, dimension],
    );
    const { state } = useRemoteQuery(fetcher, NOT_LOADED);
    const response = valueOf(state);
    const groups = response && toGroups(response.aggregates, response.clicks, dimension);
    return (
        <Bars error={messageOf(state)} count={groups?.length}>
            {groups?.map(({ key, name, clicks, length }) => (
                <li key={key} className="bar">
                    <i style={{ width: `${100 * length}%` }} />
                    <span className="grow cut">{name}</span>
                    <span className="soft">{formatCount(clicks)}</span>
                </li>
            ))}
        </Bars>
    );
};

const Recent = ({ code }: { code: string }) => {
    const fetcher = useMemo<Fetcher<AnalyticsResponse>>(
        () => (signal) => apiClient.getAnalytics(code, { limit: LIMIT, signal }),
        [code],
    );
    const { state } = useRemoteQuery(fetcher, NOT_LOADED);
    const entries = valueOf(state)?.entries;
    return (
        <Bars error={messageOf(state)} count={entries?.length}>
            {entries?.map((entry) => (
                <li key={entry.id} className="bar">
                    <span className="grow cut">{placeOf(entry)}</span>
                    <span className="soft">
                        {day(entry.time_bucket * 1000)}, {formatHour(entry.time_bucket)}
                    </span>
                    <span className="count soft">{formatCount(entry.visit_count)}</span>
                </li>
            ))}
        </Bars>
    );
};

const Bars = ({ error, count, children }: { error?: string; count?: number; children: React.ReactNode }) => {
    if (error) return <Note>{error}</Note>;
    // A server without a location database, for one, has nothing to tell.
    if (count === 0) return <p className="soft">Not recorded</p>;
    return (
        <ul className="bars" aria-busy={count === undefined}>
            {children}
        </ul>
    );
};
