import type { SelectHTMLAttributes } from "react";
import { ChevronDownIcon } from "../icons/Icons";

export function Select({ className, children, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <div className={`select ${className ?? ""}`}>
      <select {...rest}>{children}</select>
      <ChevronDownIcon size={18} className="select-chevron" strokeWidth={2.4} />
    </div>
  );
}
