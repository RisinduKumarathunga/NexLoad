import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import type { Download } from "../types";
import { FolderIcon, OpenFileIcon } from "../icons/Icons";

interface DownloadContextMenuProps {
  download: Download;
  x: number;
  y: number;
  onScan: (id: string) => void;
  onInspect: (id: string) => void;
  onOpenFile: (id: string) => void;
  onRevealFile: (id: string) => void;
  onClose: (restoreFocus?: boolean) => void;
}

export function DownloadContextMenu({
  download,
  x,
  y,
  onScan,
  onInspect,
  onOpenFile,
  onRevealFile,
  onClose,
}: DownloadContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ x, y });
  const completed = download.status === "completed";

  // Keep the menu fully inside the window near the right and bottom edges.
  useLayoutEffect(() => {
    const menu = menuRef.current;
    if (!menu) return;
    const { width, height } = menu.getBoundingClientRect();
    const margin = 8;
    const nextX = Math.max(margin, Math.min(x, window.innerWidth - width - margin));
    const nextY = Math.max(margin, Math.min(y, window.innerHeight - height - margin));
    if (nextX !== position.x || nextY !== position.y) {
      setPosition({ x: nextX, y: nextY });
    }
  }, [x, y, completed, position.x, position.y]);

  useEffect(() => {
    const menu = menuRef.current;
    if (!menu) return;
    const first = menu.querySelector<HTMLButtonElement>("button:not(:disabled)");
    (first ?? menu).focus({ preventScroll: true });
  }, [download.id]);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) onClose();
    };
    const dismiss = () => onClose();
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("blur", dismiss);
    window.addEventListener("resize", dismiss);
    document.addEventListener("scroll", dismiss, true);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("blur", dismiss);
      window.removeEventListener("resize", dismiss);
      document.removeEventListener("scroll", dismiss, true);
    };
  }, [onClose]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      onClose(true);
      return;
    }
    if (event.key === "Tab") {
      onClose();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp" && event.key !== "Home" && event.key !== "End") {
      return;
    }
    const items = Array.from(
      menuRef.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [],
    );
    if (items.length === 0) return;
    event.preventDefault();
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = current;
    if (event.key === "ArrowDown") next = (current + 1) % items.length;
    else if (event.key === "ArrowUp") next = (current - 1 + items.length) % items.length;
    else if (event.key === "Home") next = 0;
    else next = items.length - 1;
    items[next].focus();
  };

  const run = (action: (id: string) => void) => {
    const id = download.id;
    onClose();
    action(id);
  };

  return createPortal(
    <div
      ref={menuRef}
      className="context-menu"
      role="menu"
      aria-label={`Actions for ${download.fileName}`}
      tabIndex={-1}
      style={{ left: position.x, top: position.y }}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => event.preventDefault()}
    >
      {!completed && (
        <p className="context-menu-hint" role="presentation">
          Available once the download is complete.
        </p>
      )}
      <button type="button" role="menuitem" className="context-menu-item" disabled={!completed}
        onClick={() => run(onInspect)}>Verify SHA-256</button>
      <button type="button" role="menuitem" className="context-menu-item" disabled={!completed}
        onClick={() => run(onScan)}>Scan with Defender</button>
      <button
        type="button"
        role="menuitem"
        className="context-menu-item"
        disabled={!completed}
        onClick={() => run(onOpenFile)}
      >
        <OpenFileIcon size={16} className="tone-blue" />
        Open file
      </button>
      <button
        type="button"
        role="menuitem"
        className="context-menu-item"
        disabled={!completed}
        onClick={() => run(onRevealFile)}
      >
        <FolderIcon size={16} className="tone-blue" />
        Show in folder
      </button>
    </div>,
    document.body,
  );
}
