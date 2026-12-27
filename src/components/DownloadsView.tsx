import { useMemo, useState } from "react";
import type { Download, Settings, ViewFilter } from "../types";
import { CATEGORY_LABELS } from "../lib/category";
import { matchesView } from "../lib/filters";
import { store } from "../lib/store";
import { ScanDialog } from "./ScanDialog";
import { BatchDialog } from "./BatchDialog";
import { HashDialog } from "./HashDialog";
import { AddUrlDialog } from "./AddUrlDialog";
import { DeleteDialog } from "./DeleteDialog";
import { DownloadTable } from "./DownloadTable";
import { SpeedCard } from "./SpeedCard";
import { Toolbar } from "./Toolbar";

interface DownloadsViewProps {
  downloads: Download[];
  settings: Settings;
  filter: ViewFilter;
  downloadSpeed: number;
  uploadSpeed: number;
  downloadHistory: number[];
  uploadHistory: number[];
}

function emptyMessage(filter: ViewFilter, query: string): string {
  if (query.trim()) return `No downloads match "${query.trim()}".`;
  if (filter.kind === "category") return `No ${CATEGORY_LABELS[filter.value].toLowerCase()} yet.`;
  switch (filter.value) {
    case "all":
      return "No downloads yet. Use Add URL to start one.";
    case "downloading":
      return "Nothing is downloading right now.";
    case "paused":
      return "No paused downloads.";
    case "completed":
      return "No completed downloads yet.";
  }
}

export function DownloadsView({
  downloads,
  settings,
  filter,
  downloadSpeed,
  uploadSpeed,
  downloadHistory,
  uploadHistory,
}: DownloadsViewProps) {
  const [scanId, setScanId] = useState<string | null>(null);
  const [hashId, setHashId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [dialog, setDialog] = useState<"add" | "batch" | "delete" | null>(null);

  const visible = useMemo(
    () => downloads.filter((d) => matchesView(d, filter, query)),
    [downloads, filter, query],
  );
  const selectedVisible = visible.filter((d) => selected.has(d.id));
  const targets = selectedVisible.length > 0 ? selectedVisible : visible;

  const resumable = targets.filter((d) => d.status === "paused" || d.status === "error");
  const pausable = targets.filter((d) => d.status === "downloading" || d.status === "queued");
  return (
    <>
      <div className="speed-row">
        <SpeedCard direction="download" speed={downloadSpeed} history={downloadHistory} />
        <SpeedCard direction="upload" speed={uploadSpeed} history={uploadHistory} />
      </div>

      <Toolbar
        canResume={resumable.length > 0}
        canPause={pausable.length > 0}
        canDelete={selectedVisible.length > 0}
        hasSelection={selectedVisible.length > 0}
        onBatch={() => setDialog("batch")}
        onAdd={() => setDialog("add")}
        onResume={() => void store.resume(resumable.map((d) => d.id))}
        onPause={() => void store.pause(pausable.map((d) => d.id))}
        onDelete={() => setDialog("delete")}
        limit={settings.downloadLimit}
        onLimitChange={(limit) => store.setDownloadLimit(limit)}
        query={query}
        onQueryChange={setQuery}
      />

      <DownloadTable
        downloads={visible}
        selected={selected}
        onSelectionChange={setSelected}
        onDeleteRequest={() => setDialog("delete")}
        onScan={setScanId}
        onInspect={setHashId}
        onOpenFile={(id) => void store.openFile(id)}
        onRevealFile={(id) => void store.revealFile(id)}
        emptyMessage={emptyMessage(filter, query)}
      />

      {scanId && <ScanDialog id={scanId} onClose={() => setScanId(null)} />}
      {hashId && <HashDialog id={hashId} onClose={() => setHashId(null)} />}
      {dialog === "batch" && <BatchDialog onClose={() => setDialog(null)} />}
      {dialog === "add" && (
        <AddUrlDialog
          saveDir={settings.saveDir}
          onClose={() => setDialog(null)}
          onAdd={async (url, fileName) => {
            const added = await store.addDownload({ url, fileName: fileName || undefined });
            store.notify("info", `Added ${added.fileName}.`);
          }}
        />
      )}

      {dialog === "delete" && selectedVisible.length > 0 && (
        <DeleteDialog
          names={selectedVisible.map((d) => d.fileName)}
          onClose={() => setDialog(null)}
          onConfirm={(deleteFiles) => {
            const ids = selectedVisible.map((d) => d.id);
            void store.remove(ids, deleteFiles);
            setSelected(new Set());
            setDialog(null);
          }}
        />
      )}
    </>
  );
}
