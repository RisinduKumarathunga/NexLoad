import { useSyncExternalStore } from "react";
import type { Download, Drive, ProgressEvent, Settings } from "../types";
import type { AddDownloadInput, Backend, BackendEvent, StartupState } from "./backend";
import { createTauriBackend } from "./tauriBackend";

export interface Notice {
  id: number;
  kind: "info" | "error";
  text: string;
}

export interface AppState {
  ready: boolean;
  loadError: string | null;
  downloads: Download[];
  settings: Settings | null;
  drives: Drive[];
  notices: Notice[];
  revision: number;
}

function messageOf(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  return "Something went wrong.";
}

function mergeProgress(downloads: Download[], items: ProgressEvent[]): Download[] {
  const byId = new Map(items.map((item) => [item.id, item]));
  let changed = false;
  const next = downloads.map((d) => {
    const item = byId.get(d.id);
    if (!item) return d;
    if (
      d.downloadedBytes === item.downloadedBytes &&
      d.totalBytes === item.totalBytes &&
      d.speed === item.speed &&
      d.status === item.status &&
      d.error === item.error
    ) {
      return d;
    }
    changed = true;
    return {
      ...d,
      downloadedBytes: item.downloadedBytes,
      totalBytes: item.totalBytes,
      speed: item.speed,
      status: item.status,
      error: item.error,
    };
  });
  return changed ? next : downloads;
}

class AppStore {
  private state: AppState = {
    ready: false,
    loadError: null,
    downloads: [],
    settings: null,
    drives: [],
    notices: [],
    revision: 0,
  };
  private listeners = new Set<() => void>();
  private noticeId = 0;
  private pendingEvents: BackendEvent[] = [];

  constructor(private backend: Backend) {
    backend.subscribe((event) => {
      if (!this.state.ready) {
        this.pendingEvents.push(event);
        return;
      }
      this.applyEvent(event);
    });
    void this.load();
  }

  get isNative(): boolean {
    return this.backend.isNative;
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = () => this.state;

  private set(patch: Partial<AppState>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((listener) => listener());
  }

  private applyEvent(event: BackendEvent) {
    if (event.type === "notice") {
      this.notify(event.kind, event.text);
      return;
    }
    if (event.revision <= this.state.revision) return;
    if (event.type === "downloads") {
      this.set({ downloads: event.downloads, revision: event.revision });
      return;
    }
    this.set({
      downloads: mergeProgress(this.state.downloads, event.items),
      revision: event.revision,
    });
  }

  private async load() {
    try {
      const [snapshot, settings, drives] = await Promise.all([
        this.backend.listDownloads(),
        this.backend.getSettings(),
        this.backend.listDrives(),
      ]);
      const useSnapshot = snapshot.revision >= this.state.revision;
      const pending = this.pendingEvents;
      this.pendingEvents = [];
      this.set({
        ready: true,
        loadError: null,
        downloads: useSnapshot ? snapshot.downloads : this.state.downloads,
        revision: Math.max(this.state.revision, snapshot.revision),
        settings,
        drives,
      });
      // Replay anything that arrived while the initial snapshot was loading.
      pending.forEach((event) => this.applyEvent(event));
    } catch (error) {
      this.pendingEvents = [];
      this.set({ ready: true, loadError: messageOf(error) });
    }
  }

  notify(kind: Notice["kind"], text: string) {
    this.noticeId += 1;
    const notice = { id: this.noticeId, kind, text };
    this.set({ notices: [...this.state.notices.slice(-2), notice] });
    window.setTimeout(() => this.dismiss(notice.id), kind === "error" ? 6000 : 3500);
  }

  dismiss(id: number) {
    this.set({ notices: this.state.notices.filter((n) => n.id !== id) });
  }

  private async run<T>(action: () => Promise<T>): Promise<T | undefined> {
    try {
      return await action();
    } catch (error) {
      this.notify("error", messageOf(error));
      return undefined;
    }
  }

  addDownload(input: AddDownloadInput) {
    return this.backend.addDownload(input);
  }

  pause(ids: string[]) {
    return this.run(() => this.backend.pause(ids));
  }

  resume(ids: string[]) {
    return this.run(() => this.backend.resume(ids));
  }

  remove(ids: string[], deleteFiles: boolean) {
    return this.run(() => this.backend.remove(ids, deleteFiles));
  }

  scanDefender(id: string) { return this.backend.scanDefender(id); }

  sha256(id: string) { return this.backend.sha256(id); }

  openFile(id: string) {
    return this.run(() => this.backend.openFile(id));
  }

  revealFile(id: string) {
    return this.run(() => this.backend.revealFile(id));
  }

  private updateStartupState = (result: StartupState): StartupState => {
    if (result.enabled !== null && this.state.settings) {
      this.set({ settings: { ...this.state.settings, startWithSystem: result.enabled } });
    }
    return result;
  };

  getStartupState = async (): Promise<StartupState> => {
    try { return this.updateStartupState(await this.backend.getStartupState()); }
    catch (error) { return { enabled: null, error: messageOf(error) }; }
  };

  setStartupState = async (enabled: boolean): Promise<StartupState> => {
    try { return this.updateStartupState(await this.backend.setStartupState(enabled)); }
    catch (error) {
      const actual = await this.getStartupState();
      return { enabled: actual.enabled, error: messageOf(error) };
    }
  };

  async saveSettings(next: Settings): Promise<boolean> {
    const saved = await this.run(() => this.backend.saveSettings(next));
    if (!saved) return false;
    this.set({ settings: saved });
    return true;
  }

  setDownloadLimit(bytesPerSecond: number) {
    if (!this.state.settings) return;
    this.set({ settings: { ...this.state.settings, downloadLimit: bytesPerSecond } });
    void this.run(() => this.backend.setDownloadLimit(bytesPerSecond));
  }

  selectDrive(drive: Drive) {
    const current = this.state.settings;
    if (!current) return;
    const separator = drive.mountPoint.includes("\\") ? "\\" : "/";
    const root = drive.mountPoint.endsWith(separator) ? drive.mountPoint : drive.mountPoint + separator;
    void this.saveSettings({ ...current, saveDir: `${root}Downloads` });
  }
}

export const store = new AppStore(createTauriBackend());

export function useAppState(): AppState {
  return useSyncExternalStore(store.subscribe, store.getSnapshot);
}
