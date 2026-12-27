import type { Download, Drive, ProgressEvent, Settings } from "../types";

export interface AddDownloadInput {
  url: string;
  fileName?: string;
}

export interface DownloadSnapshot {
  revision: number;
  downloads: Download[];
}

export type BackendEvent =
  | { type: "progress"; revision: number; items: ProgressEvent[] }
  | { type: "downloads"; revision: number; downloads: Download[] }
  | { type: "notice"; kind: "info" | "error"; text: string };

export interface ScanResult {
  status: "clean" | "threat" | "couldNotScan";
  message: string;
}

export interface StartupState {
  enabled: boolean | null;
  error: string | null;
}

export interface Backend {
  readonly isNative: boolean;
  listDownloads(): Promise<DownloadSnapshot>;
  addDownload(input: AddDownloadInput): Promise<Download>;
  pause(ids: string[]): Promise<void>;
  resume(ids: string[]): Promise<void>;
  remove(ids: string[], deleteFiles: boolean): Promise<void>;
  scanDefender(id: string): Promise<ScanResult>;
  sha256(id: string): Promise<string>;
  openFile(id: string): Promise<void>;
  revealFile(id: string): Promise<void>;
  getStartupState(): Promise<StartupState>;
  setStartupState(enabled: boolean): Promise<StartupState>;
  getSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<Settings>;
  setDownloadLimit(bytesPerSecond: number): Promise<void>;
  listDrives(): Promise<Drive[]>;
  subscribe(listener: (event: BackendEvent) => void): () => void;
}

export function validateUrl(raw: string): string | null {
  const value = raw.trim();
  if (!value) return "Enter a download link.";
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return "That doesn't look like a valid link.";
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return "Only http:// and https:// links are supported.";
  }
  return null;
}
