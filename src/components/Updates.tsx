import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Dialog } from "./Dialog";

interface UpdateInfo { configured: boolean; version: string | null; notes: string | null }

export function useUpdates(ready: boolean) {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [message, setMessage] = useState("");
  const [checkStatus, setCheckStatus] = useState("Not checked yet.");
  const [busy, setBusy] = useState(false);
  const checking = useRef(false);
  const installing = useRef(false);
  const dismissed = useRef<string | null>(null);
  const check = useCallback(async (manual = true) => {
    if (checking.current || installing.current) return;
    checking.current = true;
    setBusy(true);
    if (manual) setCheckStatus("Checking for updates…");
    try {
      const result = await invoke<UpdateInfo>("check_update");
      if (!result.configured) {
        setCheckStatus("Updates are not configured. Set the GitHub repository and public signing key.");
        if (manual) setInfo(null);
      } else if (result.version) {
        setCheckStatus(`Update available: ${result.version}`);
        if (manual || dismissed.current !== result.version) { setInfo(result); setMessage(""); }
      } else {
        setCheckStatus("NexLoad is up to date.");
        if (manual) setInfo(null);
      }
    } catch (e) {
      setCheckStatus(String(e));
      if (manual) setInfo(null);
    } finally { checking.current = false; setBusy(false); }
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
  return { info, message, checkStatus, busy, check: () => void check(true), close, install };
}

type Updates = ReturnType<typeof useUpdates>;
export function UpdatePrompt({ updates, activeDownloads }: { updates: Updates; activeDownloads: boolean }) {
  if (!updates.info?.version) return null;
  return <Dialog title="NexLoad update available" onClose={updates.close}>
    <div className="dialog-form">
      <p>Version {updates.info.version} is available. Install it now?</p>
      {updates.info.notes && <p style={{ whiteSpace: "pre-wrap", maxHeight: 200, overflow: "auto" }}>{updates.info.notes}</p>}
      {activeDownloads && <p>Finish or pause queued and active downloads before installing.</p>}
      {updates.message && <p role="alert">{updates.message}</p>}
      {updates.busy && <p role="status">Working…</p>}
      <div className="dialog-actions"><button className="button" disabled={updates.busy} onClick={updates.close}>Later</button>
        <button className="button button-primary" disabled={updates.busy || activeDownloads} onClick={() => void updates.install()}>Install update</button>
      </div>
    </div>
  </Dialog>;
}
