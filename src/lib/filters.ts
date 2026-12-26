import type { Download, QueueFilter, ViewFilter } from "../types";

export function matchesQueue(download: Download, filter: QueueFilter): boolean {
  switch (filter) {
    case "all":
      return true;
    case "downloading":
      return download.status === "downloading" || download.status === "queued";
    case "paused":
      return download.status === "paused" || download.status === "error";
    case "completed":
      return download.status === "completed";
  }
}

export function matchesView(download: Download, filter: ViewFilter, query: string): boolean {
  const inView =
    filter.kind === "queue" ? matchesQueue(download, filter.value) : download.category === filter.value;
  if (!inView) return false;
  const needle = query.trim().toLowerCase();
  return needle === "" || download.fileName.toLowerCase().includes(needle);
}
