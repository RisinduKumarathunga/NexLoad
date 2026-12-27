export type DownloadStatus = "queued" | "downloading" | "paused" | "completed" | "error";

export type Category =
  | "videos"
  | "music"
  | "documents"
  | "programs"
  | "compressed"
  | "images"
  | "other";

export interface Download {
  id: string;
  url: string;
  fileName: string;
  saveDir: string;
  totalBytes: number | null;
  downloadedBytes: number;
  status: DownloadStatus;
  speed: number;
  category: Category;
  connections: number;
  resumable: boolean;
  error: string | null;
  createdAt: number;
}

export interface ProgressEvent {
  id: string;
  downloadedBytes: number;
  totalBytes: number | null;
  speed: number;
  status: DownloadStatus;
  error: string | null;
}

export type ProxyMode = "none" | "system" | "custom";

export interface Settings {
  captureTypes: string[];
  startWithSystem: boolean;
  clipboardMonitor: boolean;
  notifyOnComplete: boolean;
  theme: "dark";
  language: "en";
  saveDir: string;
  maxConcurrent: number;
  autoSort: boolean;
  downloadLimit: number;
  uploadLimit: number;
  proxyMode: ProxyMode;
  proxyUrl: string;
}

export interface Drive {
  name: string;
  mountPoint: string;
  totalBytes: number;
  availableBytes: number;
}

export interface Speeds {
  download: number;
  upload: number;
}

export type QueueFilter = "all" | "downloading" | "paused" | "completed";

export type ViewFilter =
  | { kind: "queue"; value: QueueFilter }
  | { kind: "category"; value: Exclude<Category, "other"> };
