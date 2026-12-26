import type { ComponentType, SVGProps } from "react";
import type { Category, Download, Drive, QueueFilter, Settings, ViewFilter } from "../types";
import { CATEGORY_LABELS, CATEGORY_ORDER } from "../lib/category";
import { matchesQueue } from "../lib/filters";
import {
  ArchiveIcon,
  CheckIcon,
  DocumentIcon,
  DownloadIcon,
  ImageIcon,
  ListIcon,
  MusicIcon,
  PauseIcon,
  ProgramIcon,
  SettingsIcon,
  VideoIcon,
} from "../icons/Icons";
import { DriveCard } from "./DriveCard";

type IconComponent = ComponentType<SVGProps<SVGSVGElement> & { size?: number }>;

const QUEUE_ITEMS: { value: QueueFilter; label: string; icon: IconComponent }[] = [
  { value: "all", label: "All Downloads", icon: ListIcon },
  { value: "downloading", label: "Downloading", icon: DownloadIcon },
  { value: "paused", label: "Paused", icon: PauseIcon },
  { value: "completed", label: "Completed", icon: CheckIcon },
];

const CATEGORY_ICONS: Record<Exclude<Category, "other">, IconComponent> = {
  videos: VideoIcon,
  music: MusicIcon,
  documents: DocumentIcon,
  programs: ProgramIcon,
  compressed: ArchiveIcon,
  images: ImageIcon,
};

interface SidebarProps {
  downloads: Download[];
  filter: ViewFilter;
  onFilterChange: (filter: ViewFilter) => void;
  settingsOpen: boolean;
  onToggleSettings: () => void;
  drives: Drive[];
  settings: Settings | null;
  onSelectDrive: (drive: Drive) => void;
}

export function Sidebar({
  downloads,
  filter,
  onFilterChange,
  settingsOpen,
  onToggleSettings,
  drives,
  settings,
  onSelectDrive,
}: SidebarProps) {
  const isActive = (candidate: ViewFilter) =>
    !settingsOpen && candidate.kind === filter.kind && candidate.value === filter.value;

  return (
    <aside className="sidebar">
      <div className="brand">
        <div className="brand-logo" aria-hidden="true">
          <DownloadIcon size={26} strokeWidth={2.6} />
        </div>
        <div className="brand-text">
          <span className="brand-name">NexLoad</span>
          <span className="brand-version">Version 1.0.0</span>
        </div>
        <button
          type="button"
          className="icon-button"
          aria-label={settingsOpen ? "Close settings" : "Open settings"}
          aria-pressed={settingsOpen}
          onClick={onToggleSettings}
        >
          <SettingsIcon size={20} />
        </button>
      </div>

      <nav className="sidebar-nav" aria-label="Downloads">
        <h2 className="sidebar-heading">Download Queue</h2>
        <ul className="nav-list">
          {QUEUE_ITEMS.map(({ value, label, icon: ItemIcon }) => {
            const candidate: ViewFilter = { kind: "queue", value };
            const active = isActive(candidate);
            const count = downloads.filter((d) => matchesQueue(d, value)).length;
            return (
              <li key={value}>
                <button
                  type="button"
                  className="nav-item"
                  data-active={active}
                  aria-current={active ? "page" : undefined}
                  onClick={() => onFilterChange(candidate)}
                >
                  <ItemIcon size={18} />
                  <span className="nav-label">{label}</span>
                  <span className="nav-count">{count}</span>
                </button>
              </li>
            );
          })}
        </ul>

        <h2 className="sidebar-heading">Categories</h2>
        <ul className="nav-list">
          {CATEGORY_ORDER.map((category) => {
            const ItemIcon = CATEGORY_ICONS[category];
            const candidate: ViewFilter = { kind: "category", value: category };
            const active = isActive(candidate);
            const count = downloads.filter((d) => d.category === category).length;
            return (
              <li key={category}>
                <button
                  type="button"
                  className="nav-item nav-item-boxed"
                  data-active={active}
                  aria-current={active ? "page" : undefined}
                  onClick={() => onFilterChange(candidate)}
                >
                  <ItemIcon size={18} className={`cat-icon cat-${category}`} />
                  <span className="nav-label">{CATEGORY_LABELS[category]}</span>
                  <span className="nav-count nav-count-muted">{count}</span>
                </button>
              </li>
            );
          })}
        </ul>
      </nav>

      <DriveCard drives={drives} saveDir={settings?.saveDir ?? ""} onSelect={onSelectDrive} />
    </aside>
  );
}
