/* Once: making a formatter costs far more than using it, rows are many. */

const counts = new Intl.NumberFormat();
const hours = new Intl.DateTimeFormat(undefined, { hour: 'numeric' });

export const formatCount = (n: number): string => counts.format(n);

/** Unix seconds to "3 PM". */
export const formatHour = (timestamp: number): string => hours.format(timestamp * 1000);
