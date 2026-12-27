import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { store } from "../lib/store";
import { Dialog } from "./Dialog";

export function ClipboardPrompt({ enabled }: { enabled: boolean }) {
  const last = useRef<string | null>(null);
  const pending = useRef(false);
  const [link, setLink] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!enabled) { last.current = null; setLink(null); return; }
    let active = true;
    let timer: number;
    const poll = async () => {
      if (!pending.current) {
        pending.current = true;
        try {
          const value = await invoke<string | null>("clipboard_file_link");
          if (active && value !== last.current) {
            last.current = value;
            if (value) setLink(value);
          }
        } catch { /* Clipboard may be temporarily unavailable. */ }
        finally { pending.current = false; }
      }
      if (active) timer = window.setTimeout(poll, 1500);
    };
    void poll();
    return () => { active = false; window.clearTimeout(timer); };
  }, [enabled]);
  const add = async () => {
    if (!link) return;
    setBusy(true);
    try { const added = await store.addDownload({ url: link }); store.notify("info", `Added ${added.fileName}.`); setLink(null); }
    catch (e) { store.notify("error", String(e)); }
    finally { setBusy(false); }
  };
  if (!enabled || !link) return null;
  return <Dialog title="Add copied file link?" onClose={() => setLink(null)}>
    <div className="dialog-form"><p style={{ overflowWrap: "anywhere" }}>{link}</p>
      <div className="dialog-actions"><button className="button" onClick={() => setLink(null)}>Ignore</button>
        <button className="button button-primary" disabled={busy} onClick={() => void add()}>Add download</button></div>
    </div>
  </Dialog>;
}
