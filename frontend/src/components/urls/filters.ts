import type { SearchParams } from '../../types';

/** Address holds it, so Back, reload and bookmark keep it. */
export interface Filters {
    /** In short code or destination. */
    readonly q: string;
    /** User ID. */
    readonly by?: string;
    /** Created in last so many days. */
    readonly days?: number;
    readonly active?: boolean;
}

export const NO_FILTERS: Filters = { q: '' };

export const PERIODS = [
    { days: 7, name: 'Past week' },
    { days: 30, name: 'Past month' },
    { days: 365, name: 'Past year' },
] as const;

const STATUS = new Map([
    ['active', true],
    ['inactive', false],
]);

/** Anyone may have written it: unknown parts are left out. */
export const readFilters = (params: URLSearchParams): Filters => ({
    q: params.get('q')?.trim() ?? '',
    by: params.get('by') || undefined,
    days: PERIODS.find(({ days }) => String(days) === params.get('days'))?.days,
    active: STATUS.get(params.get('status') ?? ''),
});

export const writeFilters = ({ q, by, days, active }: Filters): URLSearchParams => {
    const params = new URLSearchParams();
    if (q) params.set('q', q);
    if (by) params.set('by', by);
    if (days) params.set('days', String(days));
    if (active !== undefined) params.set('status', active ? 'active' : 'inactive');
    return params;
};

export const isFiltered = ({ q, by, days, active }: Filters): boolean =>
    q !== '' || by !== undefined || days !== undefined || active !== undefined;

const DAY = 86_400;

export const toSearchParams = ({ q, by, days, active }: Filters, now = Date.now()): SearchParams => ({
    q,
    created_by: by,
    created_from: days && Math.floor(now / 1000) - days * DAY,
    is_active: active,
});
