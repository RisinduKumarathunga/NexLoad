import { useState } from "react";
import { expandBatch } from "../lib/batchLinks";
import { Dialog } from "./Dialog";
import { LinkPreview } from "./LinkPreview";

export function BatchDialog({ onClose }: { onClose: () => void }) {
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [links, setLinks] = useState<string[] | null>(null);
  const preview = () => {
    const result = expandBatch(text);
    if (result.error) setError(result.error);
    else { setError(""); setLinks(result.links); }
  };
  if (links) return <LinkPreview links={links} title="Preview batch downloads" onAdded={onClose} onClose={() => setLinks(null)} />;
  return <Dialog title="Batch download" onClose={onClose}>
    <div className="dialog-form">
      <label className="field"><span className="field-label">Links or patterns</span>
        <textarea className="input" rows={5} value={text} onChange={e => setText(e.target.value)}
          placeholder="https://example.com/file[001-100].zip" />
      </label>
      <p className="field-hint">One link per line. Use a numeric range such as [001-100]. Up to 500 downloads.</p>
      {error && <p className="field-error" role="alert">{error}</p>}
      <div className="dialog-actions"><button className="button" onClick={onClose}>Cancel</button>
        <button className="button button-primary" onClick={preview}>Preview</button></div>
    </div>
  </Dialog>;
}
