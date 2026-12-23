/* Built once: making a formatter costs far more than using it, and these run for every row. */

const counts = new Intl.NumberFormat();
const hours = new Intl.DateTimeFormat(undefined, { hour: 'numeric' });

export const formatCount = (n: number): string => counts.format(n);

/** "3 PM", for a timestamp in Unix seconds. */
export const formatHour = (timestamp: number): string => hours.format(timestamp * 1000);
