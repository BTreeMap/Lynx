/** Variant without a case fails to compile here. */
export const assertNever = (value: never): never => {
    throw new TypeError(`unexpected variant: ${String(value)}`);
};
