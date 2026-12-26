import type { Drive } from "../types";
import { formatBytes } from "../lib/format";
import { Select } from "./Select";

interface DriveCardProps {
  drives: Drive[];
  saveDir: string;
  onSelect: (drive: Drive) => void;
}

function driveForPath(drives: Drive[], path: string): Drive | undefined {
  const lower = path.toLowerCase();
  return [...drives]
    .sort((a, b) => b.mountPoint.length - a.mountPoint.length)
    .find((drive) => lower.startsWith(drive.mountPoint.toLowerCase()));
}

export function DriveCard({ drives, saveDir, onSelect }: DriveCardProps) {
  const current = driveForPath(drives, saveDir) ?? drives[0];
  if (!current) return null;

  const used = Math.max(0, current.totalBytes - current.availableBytes);
  const fraction = current.totalBytes > 0 ? used / current.totalBytes : 0;

  return (
    <section className="drive-card" aria-labelledby="drive-card-title">
      <label id="drive-card-title" htmlFor="drive-select" className="drive-title">
        Save to drive
      </label>
      <Select
        id="drive-select"
        value={current.mountPoint}
        onChange={(event) => {
          const drive = drives.find((d) => d.mountPoint === event.target.value);
          if (drive) onSelect(drive);
        }}
      >
        {drives.map((drive) => (
          <option key={drive.mountPoint} value={drive.mountPoint}>
            {drive.name}
          </option>
        ))}
      </Select>
      <div
        className="drive-bar"
        role="meter"
        aria-label="Drive space used"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(fraction * 100)}
      >
        <div className="drive-bar-fill" style={{ transform: `scaleX(${fraction})` }} />
      </div>
      <div className="drive-stats">
        <span>{formatBytes(used)} used</span>
        <span className="drive-free">{formatBytes(current.availableBytes)} free</span>
      </div>
      <div className="drive-total">Total {formatBytes(current.totalBytes)}</div>
    </section>
  );
}
