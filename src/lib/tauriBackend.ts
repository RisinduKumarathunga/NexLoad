import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Download, Drive, ProgressEvent, Settings } from "../types";
import type { AddDownloadInput, Backend, BackendEvent, DownloadSnapshot, StartupState } from "./backend";

interface DownloadsChangedPayload {
  revision: number;
  downloads: Download[];
}

interface DownloadProgressPayload {
  revision: number;
  items: ProgressEvent[];
}

interface NoticePayload {
  kind: "info" | "error";
  text: string;
}

export function createTauriBackend(): Backend {
  const listeners = new Set<(event: BackendEvent) => void>();
  let unlisteners: UnlistenFn[] = [];
  let startPromise: Promise<void> | null = null;

  const emit = (event: BackendEvent) => {
    listeners.forEach((listener) => listener(event));
  };

  const ensureListeners = (): Promise<void> => {
    if (!startPromise) {
      startPromise = Promise.all([
        listen<DownloadsChangedPayload>("downloads-changed", ({ payload }) => {
          emit({ type: "downloads", revision: payload.revision, downloads: payload.downloads });
        }),
        listen<DownloadProgressPayload>("download-progress", ({ payload }) => {
          emit({ type: "progress", revision: payload.revision, items: payload.items });
        }),
        listen<NoticePayload>("notice", ({ payload }) => {
          emit({ type: "notice", kind: payload.kind, text: payload.text });
        }),
      ])
        .then((registered) => {
          unlisteners = registered;
        })
        .catch((error: unknown) => {
          startPromise = null;
          throw error;
        });
    }
    return startPromise;
  };

  const call = async <T>(command: string, args?: Record<string, unknown>): Promise<T> => {
    await ensureListeners();
    return invoke<T>(command, args);
  };

  return {
    isNative: true,

    async listDownloads() {
      return call<DownloadSnapshot>("list_downloads");
    },

    async addDownload(input: AddDownloadInput) {
      return call<Download>("add_download", { url: input.url, fileName: input.fileName ?? null });
    },

    async pause(ids: string[]) {
      await call<void>("pause_downloads", { ids });
    },

    async resume(ids: string[]) {
      await call<void>("resume_downloads", { ids });
    },

    async remove(ids: string[], deleteFiles: boolean) {
      await call<void>("remove_downloads", { ids, deleteFiles });
    },

    async scanDefender(id: string) { return call<import("./backend").ScanResult>("scan_download_defender", { id }); },

    async sha256(id: string) { return call<string>("download_sha256", { id }); },

    async openFile(id: string) {
      await call<void>("open_download_file", { id });
    },

    async revealFile(id: string) {
      await call<void>("reveal_download_file", { id });
    },

    async getStartupState() {
      return call<StartupState>("get_startup_state");
    },

    async setStartupState(enabled: boolean) {
      return call<StartupState>("set_startup_state", { enabled });
    },

    async getSettings() {
      return call<Settings>("get_settings");
    },

    async saveSettings(settings: Settings) {
      return call<Settings>("save_settings", { settings });
    },

    async setDownloadLimit(bytesPerSecond: number) {
      await call<void>("set_download_limit", { bytesPerSecond });
    },

    async listDrives() {
      return call<Drive[]>("list_drives");
    },

    subscribe(listener) {
      listeners.add(listener);
      void ensureListeners().catch(() => {
        // listDownloads() awaits the same promise and surfaces the failure to the store.
      });
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unlisteners.forEach((unlisten) => unlisten());
          unlisteners = [];
          startPromise = null;
        }
      };
    },
  };
}
