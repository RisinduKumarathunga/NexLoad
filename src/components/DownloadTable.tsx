import { memo, useCallback, useEffect, useRef, useState } from "react";
import type { CSSProperties, KeyboardEvent, MouseEvent } from "react";
import type { Download } from "../types";
import { FolderIcon, OpenFileIcon } from "../icons/Icons";
import { formatBytes, formatSpeed, progressFraction } from "../lib/format";
import { DownloadContextMenu } from "./DownloadContextMenu";
import { ProgressBar } from "./ProgressBar";
import { StatusText } from "./StatusText";

interface DownloadTableProps {
  downloads: Download[];
  selected: Set<string>;
  onSelectionChange: (next: Set<string>) => void;
  onScan: (id: string) => void;
  onInspect: (id: string) => void;
  onDeleteRequest: () => void;
  onOpenFile: (id: string) => void;
  onRevealFile: (id: string) => void;
  emptyMessage: string;
}

interface RowProps {
  download: Download;
  index: number;
  selected: boolean;
  onActivate: (id: string, event: MouseEvent | KeyboardEvent) => void;
  onContextMenu: (id: string, event: MouseEvent | KeyboardEvent) => void;
  onOpenFile: (id: string) => void;
  onRevealFile: (id: string) => void;
}

const DownloadRow = memo(function DownloadRow({
  download,
  index,
  selected,
  onActivate,
  onContextMenu,
  onOpenFile,
  onRevealFile,
}: RowProps) {
  const fraction = progressFraction(download.downloadedBytes, download.totalBytes);
  const unknownSize = download.totalBytes === null;
  const pill = unknownSize ? formatBytes(download.downloadedBytes) : `${Math.floor(fraction * 100 + 1e-6)}%`;
  const active = download.status === "downloading";

  return (
    <tr
      className="row"
      data-status={download.status}
      aria-selected={selected}
      tabIndex={0}
      style={{ "--i": index } as CSSProperties}
      onClick={(event) => onActivate(download.id, event)}
      onContextMenu={(event) => onContextMenu(download.id, event)}
      onKeyDown={(event) => {
        if (event.key === " " || event.key === "Enter") {
          event.preventDefault();
          onActivate(download.id, event);
        } else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
          event.preventDefault();
          onContextMenu(download.id, event);
        }
      }}
    >
      <td className="cell-name">
        <div className="file-name-line">
          <span className="file-name" title={download.fileName}>
            {download.fileName}
          </span>
          {download.status === "completed" && (
            <div className="row-actions">
              <button
                type="button"
                className="row-action"
                title="Open file"
                aria-label="Open file"
                onKeyDown={(event) => event.stopPropagation()}
                onClick={(event) => {
                  event.stopPropagation();
                  onOpenFile(download.id);
                }}
              >
                <OpenFileIcon size={16} />
              </button>
              <button
                type="button"
                className="row-action"
                title="Show in folder"
                aria-label="Show in folder"
                onKeyDown={(event) => event.stopPropagation()}
                onClick={(event) => {
                  event.stopPropagation();
                  onRevealFile(download.id);
                }}
              >
                <FolderIcon size={16} />
              </button>
            </div>
          )}
        </div>
        {download.error && <span className="file-error">{download.error}</span>}
      </td>
      <td className="cell-size">{formatBytes(download.totalBytes)}</td>
      <td className="cell-progress">
        <div className="progress-cell">
          <ProgressBar
            fraction={unknownSize ? 1 : fraction}
            status={download.status}
            indeterminate={unknownSize && active}
            label={`${download.fileName} progress`}
          />
          <span className="pill" data-status={download.status}>
            {pill}
          </span>
        </div>
      </td>
      <td className="cell-status">
        <StatusText status={download.status} />
      </td>
      <td className="cell-speed">{active ? formatSpeed(download.speed) : <span aria-label="No speed">{"\u2014"}</span>}</td>
    </tr>
  );
});

export function DownloadTable({
  downloads,
  selected,
  onSelectionChange,
  onScan,
  onInspect,
  onDeleteRequest,
  onOpenFile,
  onRevealFile,
  emptyMessage,
}: DownloadTableProps) {
  const anchor = useRef<string | null>(null);
  const menuTrigger = useRef<HTMLElement | null>(null);
  const [menu, setMenu] = useState<{ id: string; x: number; y: number } | null>(null);

  const closeMenu = useCallback((restoreFocus = false) => {
    setMenu(null);
    if (restoreFocus) menuTrigger.current?.focus({ preventScroll: true });
  }, []);

  useEffect(() => {
    if (menu && !downloads.some((download) => download.id === menu.id)) {
      setMenu(null);
    }
  }, [downloads, menu]);

  const openMenu = (id: string, event: MouseEvent | KeyboardEvent) => {
    event.preventDefault();
    const trigger = event.currentTarget as HTMLElement;
    menuTrigger.current = trigger;
    if (!selected.has(id)) onSelectionChange(new Set([id]));
    if (event.type === "contextmenu" && "clientX" in event) {
      setMenu({ id, x: event.clientX, y: event.clientY });
    } else {
      const rect = trigger.getBoundingClientRect();
      setMenu({ id, x: rect.left + 24, y: rect.bottom - 2 });
    }
  };

  const activate = (id: string, event: MouseEvent | KeyboardEvent) => {
    const toggle = event.ctrlKey || event.metaKey;
    if (event.shiftKey && anchor.current) {
      const ids = downloads.map((d) => d.id);
      const from = ids.indexOf(anchor.current);
      const to = ids.indexOf(id);
      if (from !== -1 && to !== -1) {
        const [start, end] = from < to ? [from, to] : [to, from];
        const range = new Set(toggle ? selected : []);
        ids.slice(start, end + 1).forEach((rowId) => range.add(rowId));
        onSelectionChange(range);
        return;
      }
    }
    anchor.current = id;
    if (toggle || event.type === "keydown") {
      const next = new Set(selected);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      onSelectionChange(next);
      return;
    }
    onSelectionChange(selected.size === 1 && selected.has(id) ? new Set() : new Set([id]));
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTableElement>) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
      event.preventDefault();
      onSelectionChange(new Set(downloads.map((d) => d.id)));
    } else if (event.key === "Delete" && selected.size > 0) {
      event.preventDefault();
      onDeleteRequest();
    } else if (event.key === "Escape") {
      onSelectionChange(new Set());
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const rows = Array.from(event.currentTarget.querySelectorAll<HTMLTableRowElement>("tbody tr.row"));
      const current = rows.indexOf(document.activeElement as HTMLTableRowElement);
      const next = rows[current + (event.key === "ArrowDown" ? 1 : -1)];
      if (next) {
        event.preventDefault();
        next.focus();
      }
    }
  };

  const menuDownload = menu ? (downloads.find((download) => download.id === menu.id) ?? null) : null;

  return (
    <>
      <section className="table-card" aria-label="Downloads">
        <table className="table" role="grid" aria-multiselectable="true" onKeyDown={onKeyDown}>
          <colgroup>
            <col className="col-name" />
            <col className="col-size" />
            <col className="col-progress" />
            <col className="col-status" />
            <col className="col-speed" />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">File name</th>
              <th scope="col">Size</th>
              <th scope="col">Progress</th>
              <th scope="col">Status</th>
              <th scope="col">Speed</th>
            </tr>
          </thead>
          <tbody>
            {downloads.map((download, index) => (
              <DownloadRow
                key={download.id}
                download={download}
                index={index}
                selected={selected.has(download.id)}
                onActivate={activate}
                onContextMenu={openMenu}
                onOpenFile={onOpenFile}
                onRevealFile={onRevealFile}
              />
            ))}
          </tbody>
        </table>
        {downloads.length === 0 && <p className="table-empty">{emptyMessage}</p>}
      </section>
      {menu && menuDownload && (
        <DownloadContextMenu
          key={`${menu.id}:${menu.x}:${menu.y}`}
          download={menuDownload}
          x={menu.x}
          y={menu.y}
          onOpenFile={onOpenFile}
          onRevealFile={onRevealFile}
          onScan={onScan}
          onInspect={onInspect}
          onClose={closeMenu}
        />
      )}
    </>
  );
}
