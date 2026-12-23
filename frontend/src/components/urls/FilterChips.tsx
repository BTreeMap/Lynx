import { X } from 'lucide-react';
import { Choice } from '#kit/Choice.tsx';
import { Avatar } from '#kit/Tile.tsx';
import { shortId } from '#kit/words.ts';
import { PERIODS, type Filters } from './filters';

/** One creator, a period and a state. Each applies as soon as it is chosen. */
export const FilterChips = ({ filters, onChange }: { filters: Filters; onChange: (filters: Filters) => void }) => {
    const { by, days, active } = filters;
    return (
        <div className="chips">
            {by && (
                <button
                    type="button"
                    className="chip"
                    title="Show links by everyone"
                    aria-label={`By user ${by}. Show links by everyone.`}
                    onClick={() => onChange({ ...filters, by: undefined })}
                >
                    <Avatar id={by} />
                    {shortId(by)}
                    <X size={16} aria-hidden />
                </button>
            )}
            <Choice
                label="Created"
                shown={PERIODS.find((period) => period.days === days)?.name ?? 'Any date'}
                value={days ?? ''}
                onChange={(event) => onChange({ ...filters, days: Number(event.target.value) || undefined })}
            >
                <option value="">Any date</option>
                {PERIODS.map((period) => (
                    <option key={period.days} value={period.days}>
                        {period.name}
                    </option>
                ))}
            </Choice>
            <Choice
                label="Status"
                shown={active === undefined ? 'Any status' : active ? 'Active' : 'Inactive'}
                value={active === undefined ? '' : String(active)}
                onChange={({ target: { value } }) =>
                    onChange({ ...filters, active: value === '' ? undefined : value === 'true' })
                }
            >
                <option value="">Any status</option>
                <option value="true">Active</option>
                <option value="false">Inactive</option>
            </Choice>
        </div>
    );
};
