import type { DownloadStatus } from "../types";

const LABELS: Record<DownloadStatus, string> = {
  queued: "Queued",
  downloading: "Downloading",
  paused: "Paused",
  completed: "Completed",
  error: "Failed",
};

export function StatusText({ status }: { status: DownloadStatus }) {
  return (
    <span className="status" data-status={status}>
      {LABELS[status]}
    </span>
  );
}
