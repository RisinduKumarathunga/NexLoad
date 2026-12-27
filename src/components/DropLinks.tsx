import { useEffect, useState } from "react";
import { MAX_TEXT_BYTES, parseLinks } from "../lib/linkList";
import { store } from "../lib/store";
import { LinkPreview } from "./LinkPreview";

export function DropLinks({ enabled }: { enabled: boolean }) {
  const [links, setLinks] = useState<string[] | null>(null);
  useEffect(() => {
    if (!enabled) return;
    const over = (event: DragEvent) => {
      if (event.dataTransfer?.types.some(t => ["Files", "text/uri-list", "text/plain"].includes(t))) event.preventDefault();
    };
    const drop = async (event: DragEvent) => {
      const data = event.dataTransfer;
      if (!data) return;
      const files = [...data.files];
      const text = data.getData("text/uri-list") || data.getData("text/plain");
      if (!files.length && !text) return;
      if (!files.length && (event.target as HTMLElement)?.closest("input,textarea,[contenteditable=true]")) return;
      event.preventDefault();
      if (files.some(f => !f.name.toLowerCase().endsWith(".txt")) ||
          files.reduce((sum, f) => sum + f.size, 0) > MAX_TEXT_BYTES) {
        store.notify("error", "Drop only .txt lists up to 1 MB total.");
        return;
      }
      try {
        const content = files.length ? (await Promise.all(files.map(f => f.text()))).join("\n") : text;
        const parsed = parseLinks(content);
        if (parsed.error) store.notify("error", parsed.error);
        else setLinks(parsed.links);
      } catch { store.notify("error", "Could not read the dropped list."); }
    };
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    return () => { window.removeEventListener("dragover", over); window.removeEventListener("drop", drop); };
  }, [enabled]);
  return links && <LinkPreview links={links} onClose={() => setLinks(null)} />;
}
