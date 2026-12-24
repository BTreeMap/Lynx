import { useId, useMemo, useState, type PointerEvent } from 'react';
import { Unread } from '#kit/Unread.tsx';
import { useAnswer } from '#kit/useAnswer.ts';
import { day } from '#kit/words.ts';
import { lynx } from '../../face';
import { clicks } from '../../sources';
import type { ShortenedUrl } from '../../types';
import { formatCount } from '../../utils/format';
import { clicksPerDay, daysSince } from './days';

// Frame is drawn at once, so nothing jumps.
export const Clicks = ({ url }: { url: ShortenedUrl }) => {
    const created = url.created_at;
    const [now] = useState(Date.now);
    const days = useMemo(() => daysSince(created * 1000, now), [created, now]);
    const answer = useAnswer(clicks(url));
    const { value: response } = answer;
    const [waited] = useState(!response);
    const counts = useMemo(() => clicksPerDay(days, response?.aggregates ?? []), [days, response]);
    const [at, setAt] = useState<number | null>(null);

    const total = Math.max(url.clicks, response?.clicks ?? 0);
    const shown = at === null ? total : counts[at];
    return (
        <section className="group">
            <p className="line clicks">
                <span className="number">{formatCount(shown)}</span>
                <span className="soft">
                    {shown === 1 ? 'click' : 'clicks'}
                    {at !== null && `, ${day(days[at])}`}
                </span>
            </p>
            {answer.tag === 'failed' ? (
                <Unread face={lynx} busy={answer.busy}>
                    {answer.error}
                </Unread>
            ) : (
                <div className={waited && response ? 'rise' : undefined} aria-busy={!response}>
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
    const most = Math.max(1, ...counts);
    const x = (i: number) => (i * WIDTH) / (counts.length - 1);
    const y = (n: number) => HEIGHT - 6 - ((HEIGHT - 26) * n) / most;

    // Flat at every point: curve never passes a count.
    const line = counts.slice(1).reduce((path, n, i) => {
        const middle = (x(i) + x(i + 1)) / 2;
        return `${path}C${middle} ${y(counts[i])} ${middle} ${y(n)} ${x(i + 1)} ${y(n)}`;
    }, `M0 ${y(counts[0])}`);

    const point = (event: PointerEvent<HTMLDivElement>) => {
        const { left, width } = event.currentTarget.getBoundingClientRect();
        const i = Math.round(((event.clientX - left) / width) * (counts.length - 1));
        onPoint(Math.min(counts.length - 1, Math.max(0, i)));
    };
    const busiest = counts.includes(most) ? `most on ${day(days[counts.indexOf(most)])}: ${formatCount(most)}` : 'none';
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
