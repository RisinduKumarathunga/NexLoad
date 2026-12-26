import { useState } from "react";
import type { FormEvent } from "react";
import { validateUrl } from "../lib/backend";
import { Dialog } from "./Dialog";

interface AddUrlDialogProps {
  saveDir: string;
  onAdd: (url: string, fileName: string) => Promise<void>;
  onClose: () => void;
}

export function AddUrlDialog({ saveDir, onAdd, onClose }: AddUrlDialogProps) {
  const [url, setUrl] = useState("");
  const [fileName, setFileName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const problem = validateUrl(url);
    if (problem) {
      setError(problem);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onAdd(url.trim(), fileName.trim());
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  };

  return (
    <Dialog title="Add download" onClose={onClose}>
      <form className="dialog-form" onSubmit={submit} noValidate>
        <label className="field">
          <span className="field-label">Download link</span>
          <input
            type="url"
            className="input"
            placeholder="https://example.com/file.zip"
            value={url}
            autoFocus
            required
            aria-invalid={error !== null}
            aria-describedby={error ? "add-url-error" : undefined}
            onChange={(event) => setUrl(event.target.value)}
          />
        </label>
        <label className="field">
          <span className="field-label">
            File name <span className="field-hint">(optional)</span>
          </span>
          <input
            type="text"
            className="input"
            placeholder="Taken from the link"
            value={fileName}
            onChange={(event) => setFileName(event.target.value)}
          />
        </label>
        <p className="field-hint">
          Saves to <span className="mono">{saveDir}</span>
        </p>
        {error && (
          <p id="add-url-error" className="field-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" className="button" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="button button-primary" disabled={busy}>
            {busy ? "Adding..." : "Start download"}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
