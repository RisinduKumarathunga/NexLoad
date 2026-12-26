import type { DownloadStatus } from "../types";

interface ProgressBarProps {
  fraction: number;
  status: DownloadStatus;
  indeterminate: boolean;
  label: string;
}

export function ProgressBar({ fraction, status, indeterminate, label }: ProgressBarProps) {
  const percent = Math.floor(fraction * 100);
  const offset = indeterminate ? 0 : (fraction - 1) * 100;

  return (
    <div className="progress" data-status={status}>
      <div
        className="progress-track"
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={indeterminate ? undefined : percent}
      >
        <div className="progress-clip">
          <div
            className="progress-fill"
            data-indeterminate={indeterminate}
            style={{ transform: `translateX(${offset}%)` }}
          >
            {status === "downloading" && <span className="progress-stripes" />}
          </div>
        </div>
      </div>
    </div>
  );
}
