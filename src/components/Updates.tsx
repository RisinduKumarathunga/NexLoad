import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Dialog } from "./Dialog";

interface UpdateInfo { configured: boolean; version: string | null; notes: string | null }

export function useUpdates(ready: boolean) {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const checking = useRef(false);
  const installing = useRef(false);
  const dismissed = useRef<string | null>(null);
  const check = useCallback(async (manual = true) => {
    if (checking.current || installing.current) return;
    checking.current = true;
    if (manual) { setBusy(true); setMessage("Checking for updates…"); }
    try {
      const result = await invoke<UpdateInfo>("check_update");
      if (result.version && (manual || dismissed.current !== result.version)) {
        setInfo(result); setMessage("");
      } else if (manual) {
        setInfo(null);
        setMessage(result.configured ? "NexLoad is up to date." : "The GitHub update channel has not been configured.");
      }
    } catch (e) { if (manual) { setInfo(null); setMessage("Update check failed: " + String(e)); } }
    finally { checking.current = false; if (manual) setBusy(false); }
  }, []);
  useEffect(() => {
    if (!ready) return;
    void check(false);
    const timer = window.setInterval(() => void check(false), 6 * 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [ready, check]);
  const close = () => {
    if (installing.current) return;
    if (info?.version) dismissed.current = info.version;
    setInfo(null); setMessage("");
  };
  const install = async () => {
    if (installing.current) return;
    installing.current = true; setBusy(true); setMessage("");
    try { await invoke("install_update"); }
    catch (e) { setMessage(String(e)); }
    finally { installing.current = false; setBusy(false); }
  };
  return { info, message, busy, check: () => void check(true), close, install };
}

type Updates = ReturnType<typeof useUpdates>;
export function UpdatePrompt({ updates, activeDownloads }: { updates: Updates; activeDownloads: boolean }) {
  if (!updates.info?.version && !updates.message) return null;
  return <Dialog title={updates.info?.version ? "NexLoad update available" : "App updates"} onClose={updates.close}>
    <div className="dialog-form">
      {updates.info?.version && <p>Version {updates.info.version} is available. Install it now?</p>}
      {updates.info?.notes && <p style={{ whiteSpace: "pre-wrap", maxHeight: 200, overflow: "auto" }}>{updates.info.notes}</p>}
      {activeDownloads && updates.info?.version && <p>Finish or pause queued and active downloads before installing.</p>}
      {updates.message && <p role="status">{updates.message}</p>}
      {updates.busy && <p role="status">Working…</p>}
      <div className="dialog-actions"><button className="button" disabled={updates.busy} onClick={updates.close}>{updates.info?.version ? "Later" : "Close"}</button>
        {updates.info?.version && <button className="button button-primary" disabled={updates.busy || activeDownloads} onClick={() => void updates.install()}>Install update</button>}
      </div>
    </div>
  </Dialog>;
}
