import type { ComponentProps, ReactNode } from "react";
import { ChevronDown } from "lucide-react";

// Browser draws list: best on phones.
export function Choice({ label, mark, shown, children, ...rest }: Omit<ComponentProps<"select">, "className"> & { label: string; mark?: ReactNode; shown: ReactNode }) {
    return (
        <span className="chip">
            {mark}
            <span className="cut">{shown}</span>
            <ChevronDown size={16} aria-hidden />
            <select aria-label={label} title={label} {...rest}>
                {children}
            </select>
        </span>
    );
}
