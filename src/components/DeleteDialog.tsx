import { useState } from "react";
import { Checkbox } from "./Checkbox";
import { Dialog } from "./Dialog";

interface DeleteDialogProps {
  names: string[];
  onConfirm: (deleteFiles: boolean) => void;
  onClose: () => void;
}

export function DeleteDialog({ names, onConfirm, onClose }: DeleteDialogProps) {
  const [deleteFiles, setDeleteFiles] = useState(false);
  const title = names.length === 1 ? "Delete download?" : `Delete ${names.length} downloads?`;

  return (
    <Dialog title={title} onClose={onClose}>
      <div className="dialog-form">
        <ul className="delete-list">
          {names.slice(0, 5).map((name) => (
            <li key={name}>{name}</li>
          ))}
          {names.length > 5 && <li className="field-hint">and {names.length - 5} more</li>}
        </ul>
        <label className="check-row">
          <Checkbox checked={deleteFiles} onChange={(event) => setDeleteFiles(event.target.checked)} />
          <span>Also delete the files from disk</span>
        </label>
        <div className="dialog-actions">
          <button type="button" className="button" onClick={onClose} autoFocus>
            Cancel
          </button>
          <button type="button" className="button button-danger" onClick={() => onConfirm(deleteFiles)}>
            Delete
          </button>
        </div>
      </div>
    </Dialog>
  );
}
