import { useId, useMemo, useState, type PointerEvent } from 'react';
import { Note } from '#kit/Note.tsx';
import { day } from '#kit/words.ts';
import { apiClient } from '../../api';
import { useRemoteQuery, type Fetcher } from '../../hooks/useRemoteQuery';
import { messageOf, valueOf } from '../../lib/remoteData';
import type { AnalyticsAggregateResponse, ShortenedUrl } from '../../types';
import { formatCount } from '../../utils/format';
import { clicksPerDay, daysSince } from './days';

export const NOT_LOADED = 'Lynx could not load the clicks. Reload the page to try again.';

/** All clicks as a number and the latest days as a line. Pointing at a day shows that day. */
export const Clicks = ({ url }: { url: ShortenedUrl }) => {
    const { short_code: code, created_at: created } = url;
    const [now] = useState(Date.now);
    const days = useMemo(() => daysSince(created * 1000, now), [created, now]);
    const fetcher = useMemo<Fetcher<AnalyticsAggregateResponse>>(
        () => (signal) =>
            apiClient.getAnalyticsAggregate(code, { groupBy: 'hour', startTime: days[0] / 1000, limit: 1000, signal }),
        [code, days],
    );
    const { state } = useRemoteQuery(fetcher, NOT_LOADED);
    const response = valueOf(state);
    const counts = useMemo(() => clicksPerDay(days, response?.aggregates ?? []), [days, response]);
    const [at, setAt] = useState<number | null>(null);

    const total = Math.max(url.clicks, response?.clicks ?? 0);
    const shown = at === null ? total : counts[at];
    const error = messageOf(state);
    return (
        <section className="group">
            <p className="line clicks">
                <span className="number">{formatCount(shown)}</span>
                <span className="soft">
                    {shown === 1 ? 'click' : 'clicks'}
                    {at !== null && `, ${day(days[at])}`}
                </span>
            </p>
            {error && <Note>{error}</Note>}
            {counts.some((n) => n > 0) && (
                <div>
                    <Chart days={days} counts={counts} at={at} onPoint={setAt} />
                    <div className="line soft small">
                        <span className="grow">{day(days[0])}</span>
                        {day(days[days.length - 1])}
                    </div>
                </div>
            )}
        </section>
    );
};

const WIDTH = 600;
const HEIGHT = 150;

const Chart = ({ days, counts, at, onPoint }: { days: readonly number[]; counts: readonly number[]; at: number | null; onPoint: (at: number | null) => void }) => {
    const fill = useId();
    const most = Math.max(...counts);
    const x = (i: number) => (i * WIDTH) / (counts.length - 1);
    const y = (n: number) => HEIGHT - 6 - ((HEIGHT - 26) * n) / most;

    // Flat at every point, so the line never dips below a count or rises above one.
    const line = counts.slice(1).reduce((path, n, i) => {
        const middle = (x(i) + x(i + 1)) / 2;
        return `${path}C${middle} ${y(counts[i])} ${middle} ${y(n)} ${x(i + 1)} ${y(n)}`;
    }, `M0 ${y(counts[0])}`);

    const point = (event: PointerEvent<HTMLDivElement>) => {
        const { left, width } = event.currentTarget.getBoundingClientRect();
        const i = Math.round(((event.clientX - left) / width) * (counts.length - 1));
        onPoint(Math.min(counts.length - 1, Math.max(0, i)));
    };
    const busiest = `most on ${day(days[counts.indexOf(most)])}: ${formatCount(most)}`;
    return (
        <div className="chart" onPointerMove={point} onPointerDown={point} onPointerLeave={() => onPoint(null)} onPointerCancel={() => onPoint(null)}>
            <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} height={HEIGHT} preserveAspectRatio="none" role="img" aria-label={`Clicks per day, ${busiest}`}>
                <linearGradient id={fill} x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" stopColor="var(--main)" stopOpacity="0.22" />
                    <stop offset="1" stopColor="var(--main)" stopOpacity="0" />
                </linearGradient>
                <path d={`${line}V${HEIGHT}H0Z`} fill={`url(#${fill})`} />
                <path d={line} fill="none" stroke="var(--main)" strokeWidth="2" vectorEffect="non-scaling-stroke" />
            </svg>
            {at !== null && <i style={{ left: `${(100 * x(at)) / WIDTH}%`, top: y(counts[at]) }} />}
        </div>
    );
};
