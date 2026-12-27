import { useState } from "react";
import { store } from "../lib/store";
import { Dialog } from "./Dialog";

export function LinkPreview({ links, title = "Preview downloads", onClose, onAdded }: { links: string[]; title?: string; onClose: () => void; onAdded?: () => void }) {
  const [remaining, setRemaining] = useState(links);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const add = async () => {
    setBusy(true);
    setError("");
    let index = 0;
    try {
      for (; index < remaining.length; index++) await store.addDownload({ url: remaining[index] });
      store.notify("info", `Added ${index} downloads.`);
      (onAdded ?? onClose)();
    } catch (e) {
      setRemaining(remaining.slice(index));
      setError(`Could not add the remaining links. ${String(e)}`);
    } finally { setBusy(false); }
  };
  return <Dialog title={title} onClose={() => { if (!busy) onClose(); }}>
    <div className="dialog-form">
      <p>{remaining.length} links will be added to the queue.</p>
      <ol style={{ maxHeight: 240, overflow: "auto", overflowWrap: "anywhere" }}>
        {remaining.map(link => <li key={link}>{link}</li>)}
      </ol>
      {error && <p className="field-error" role="alert">{error}</p>}
      <div className="dialog-actions">
        <button className="button" disabled={busy} onClick={onClose}>Cancel</button>
        <button className="button button-primary" disabled={busy || !remaining.length} onClick={() => void add()}>{busy ? "Adding…" : "Add to queue"}</button>
      </div>
    </div>
  </Dialog>;
}
