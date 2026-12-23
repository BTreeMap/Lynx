import type { ComponentProps, ReactNode } from "react";
import { ChevronDown } from "lucide-react";

// One of several, as a chip. The browser draws the list, which works best on phones.
export function Choice({ label, shown, children, ...rest }: Omit<ComponentProps<"select">, "className"> & { label: string; shown: ReactNode }) {
    return (
        <span className="chip">
            <span className="cut">{shown}</span>
            <ChevronDown size={16} aria-hidden />
            <select aria-label={label} title={label} {...rest}>
                {children}
            </select>
        </span>
    );
}
