import type { Notice } from "../lib/store";
import { AlertIcon, CheckIcon, CloseIcon } from "../icons/Icons";

interface NoticesProps {
  notices: Notice[];
  onDismiss: (id: number) => void;
}

export function Notices({ notices, onDismiss }: NoticesProps) {
  return (
    <div className="notices" role="status" aria-live="polite">
      {notices.map((notice) => (
        <div key={notice.id} className="notice" data-kind={notice.kind}>
          {notice.kind === "error" ? <AlertIcon size={18} /> : <CheckIcon size={18} />}
          <span className="notice-text">{notice.text}</span>
          <button
            type="button"
            className="icon-button icon-button-small"
            aria-label="Dismiss"
            onClick={() => onDismiss(notice.id)}
          >
            <CloseIcon size={16} />
          </button>
        </div>
      ))}
    </div>
  );
}
