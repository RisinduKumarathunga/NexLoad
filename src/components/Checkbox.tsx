import type { InputHTMLAttributes } from "react";
import { CheckIcon } from "../icons/Icons";

export function Checkbox(props: Omit<InputHTMLAttributes<HTMLInputElement>, "type">) {
  return (
    <span className="checkbox">
      <input type="checkbox" {...props} />
      <CheckIcon size={18} strokeWidth={3} className="checkbox-mark" />
    </span>
  );
}
