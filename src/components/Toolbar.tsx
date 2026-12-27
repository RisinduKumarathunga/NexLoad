import { PauseIcon, PlayIcon, PlusIcon, TrashIcon } from "../icons/Icons";
import { SpeedGauge } from "./SpeedGauge";

interface ToolbarProps {
  canResume: boolean;
  canPause: boolean;
  canDelete: boolean;
  hasSelection: boolean;
  onAdd: () => void;
  onBatch: () => void;
  onResume: () => void;
  onPause: () => void;
  onDelete: () => void;
  limit: number;
  onLimitChange: (limit: number) => void;
  query: string;
  onQueryChange: (query: string) => void;
}

export function Toolbar({
  canResume,
  canPause,
  canDelete,
  hasSelection,
  onAdd,
  onBatch,
  onResume,
  onPause,
  onDelete,
  limit,
  onLimitChange,
  query,
  onQueryChange,
}: ToolbarProps) {
  const scope = hasSelection ? "selected downloads" : "all downloads in this view";
  return (
    <div className="toolbar" role="toolbar" aria-label="Download actions">
      <button type="button" className="button button-primary" onClick={onAdd}>
        <PlusIcon size={18} strokeWidth={2.6} />
        Add URL
      </button>
      <button type="button" className="button" onClick={onBatch}>Batch</button>
      <button
        type="button"
        className="button"
        onClick={onResume}
        disabled={!canResume}
        title={`Resume ${scope}`}
      >
        <PlayIcon size={18} className="tone-green" />
        Resume
      </button>
      <button
        type="button"
        className="button"
        onClick={onPause}
        disabled={!canPause}
        title={`Pause ${scope}`}
      >
        <PauseIcon size={18} className="tone-yellow" />
        Pause
      </button>
      <button
        type="button"
        className="button"
        onClick={onDelete}
        disabled={!canDelete}
        title={canDelete ? "Delete selected downloads" : "Select downloads to delete"}
      >
        <TrashIcon size={18} className="tone-red" />
        Delete
      </button>
      <SpeedGauge limit={limit} onChange={onLimitChange} />
      <label className="search">
        <span className="sr-only">Search downloads</span>
        <input
          type="search"
          placeholder="Search downloads"
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
        />
      </label>
    </div>
  );
}
