import { Choice } from '#kit/Choice.tsx';
import { PERIODS, type Filters } from './filters';

export const FilterChips = ({ filters, onChange }: { filters: Filters; onChange: (filters: Filters) => void }) => {
    const { days, active } = filters;
    return (
        <div className="chips">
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
