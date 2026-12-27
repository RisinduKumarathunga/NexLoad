import { Activity, useState } from "react";
import type { ViewFilter } from "./types";
import { store, useAppState } from "./lib/store";
import { useSpeedHistory } from "./hooks/useSpeedHistory";
import { useUpdates, UpdatePrompt } from "./components/Updates";
import { DropLinks } from "./components/DropLinks";
import { ClipboardPrompt } from "./components/ClipboardPrompt";
import { DownloadsView } from "./components/DownloadsView";
import { Notices } from "./components/Notices";
import { SettingsPage } from "./components/SettingsPage";
import { Sidebar } from "./components/Sidebar";

export function App() {
  const state = useAppState();
  const updates = useUpdates(state.ready);
  const [filter, setFilter] = useState<ViewFilter>({ kind: "queue", value: "all" });
  const [settingsOpen, setSettingsOpen] = useState(false);

  const downloadSpeed = state.downloads.reduce((sum, d) => (d.status === "downloading" ? sum + d.speed : sum), 0);
  const uploadSpeed = 0;
  const downloadHistory = useSpeedHistory(downloadSpeed);
  const uploadHistory = useSpeedHistory(uploadSpeed);

  return (
    <div className="app">
      <Sidebar
        downloads={state.downloads}
        filter={filter}
        onFilterChange={(next) => {
          setFilter(next);
          setSettingsOpen(false);
        }}
        settingsOpen={settingsOpen}
        onToggleSettings={() => setSettingsOpen((open) => !open)}
        drives={state.drives}
        settings={state.settings}
        onSelectDrive={(drive) => store.selectDrive(drive)}
      />

      <main className="main">
        {!state.ready && <p className="loading">Loading downloads...</p>}
        {state.loadError && (
          <p className="load-error" role="alert">
            Couldn&apos;t load NexLoad data: {state.loadError}
          </p>
        )}
        {state.ready && state.settings && settingsOpen && (
          <SettingsPage onCheckUpdates={updates.check} updateStatus={updates.checkStatus} updateBusy={updates.busy}
            onGetStartup={store.getStartupState}
            onSetStartup={store.setStartupState}
            settings={state.settings}
            onSave={(next) => store.saveSettings(next)}
          />
        )}
        {state.ready && state.settings && (
          <Activity mode={settingsOpen ? "hidden" : "visible"}>
            <DownloadsView
              downloads={state.downloads}
              settings={state.settings}
              filter={filter}
              downloadSpeed={downloadSpeed}
              uploadSpeed={uploadSpeed}
              downloadHistory={downloadHistory}
              uploadHistory={uploadHistory}
            />
          </Activity>
        )}
      </main>

      <UpdatePrompt updates={updates} activeDownloads={state.downloads.some(d => d.status === "queued" || d.status === "downloading")} />
      <DropLinks enabled={state.ready} />
      <ClipboardPrompt enabled={!!state.settings?.clipboardMonitor} />
      <Notices notices={state.notices} onDismiss={(id) => store.dismiss(id)} />
    </div>
  );
}
