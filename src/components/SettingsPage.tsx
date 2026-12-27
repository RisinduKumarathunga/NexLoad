import { useEffect, useState } from "react";
import type { StartupState } from "../lib/backend";
import type { FormEvent } from "react";
import type { ProxyMode, Settings } from "../types";
import { LIMIT_STEPS, limitIndex, limitLabel } from "../lib/limits";
import { Checkbox } from "./Checkbox";
import { Select } from "./Select";
import { SettingRow, SettingsSection } from "./SettingsSection";

interface SettingsPageProps {
  onCheckUpdates: () => void;
  updateStatus: string;
  updateBusy: boolean;
  settings: Settings;
  onSave: (next: Settings) => Promise<boolean>;
  onGetStartup: () => Promise<StartupState>;
  onSetStartup: (enabled: boolean) => Promise<StartupState>;
}

const CAPTURE_TYPES = ["pdf", "zip", "rar", "7z", "png", "jpg", "jpeg", "mp4", "mp3", "webm", "wav", "flac"];

const CONCURRENCY = Array.from({ length: 10 }, (_, i) => i + 1);

function proxyError(mode: ProxyMode, url: string): string | null {
  if (mode !== "custom") return null;
  const value = url.trim();
  if (!value) return "Enter a proxy address.";
  try {
    const parsed = new URL(value);
    if (!["http:", "https:", "socks5:", "socks5h:"].includes(parsed.protocol)) {
      return "Use an http://, https:// or socks5:// proxy address.";
    }
  } catch {
    return "That proxy address isn't valid.";
  }
  return null;
}

export function SettingsPage({ settings, onSave, onGetStartup, onSetStartup, onCheckUpdates, updateStatus, updateBusy }: SettingsPageProps) {
  const [draft, setDraft] = useState<Settings>(settings);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState("");
  const [startup, setStartup] = useState<StartupState | null>(null);
  const [startupBusy, setStartupBusy] = useState(true);

  const applyStartup = (result: StartupState) => {
    setStartup(result);
    if (result.enabled !== null) setDraft(prev => ({ ...prev, startWithSystem: result.enabled! }));
    setStartupBusy(false);
  };

  useEffect(() => {
    let active = true;
    void onGetStartup().then(result => {
      if (!active) return;
      setStartup(result);
      if (result.enabled !== null) setDraft(prev => ({ ...prev, startWithSystem: result.enabled! }));
      setStartupBusy(false);
    });
    return () => { active = false; };
  }, [onGetStartup]);

  const changeStartup = async (enabled: boolean) => {
    setStartupBusy(true);
    applyStartup(await onSetStartup(enabled));
  };

  const retryStartup = async () => {
    setStartupBusy(true);
    applyStartup(await onGetStartup());
  };

  const dirty = JSON.stringify(draft) !== JSON.stringify(settings);
  const folderError = draft.saveDir.trim() ? null : "Choose a folder to save files to.";
  const proxyProblem = proxyError(draft.proxyMode, draft.proxyUrl);
  const valid = !folderError && !proxyProblem;

  const patch = <K extends keyof Settings>(key: K, value: Settings[K]) => {
    setStatus("");
    setDraft((prev) => ({ ...prev, [key]: value }));
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!valid || !dirty) return;
    setSaving(true);
    const next = { ...draft, captureTypes: CAPTURE_TYPES.filter(type => draft.captureTypes.includes(type)),
      saveDir: draft.saveDir.trim(), proxyUrl: draft.proxyUrl.trim() };
    const ok = await onSave(next);
    if (ok) setDraft(next);
    setSaving(false);
    setStatus(ok ? "Settings saved." : "");
  };

  return (
    <form className="settings" onSubmit={submit} noValidate>
      <h1 className="settings-title">Settings</h1>

      <SettingsSection id="settings-general" title="General">
        <SettingRow label="Start NexLoad with Windows" htmlFor="set-startup"
          hint="Starts in the system tray when you sign in." error={startup?.error}>
          <Checkbox
            id="set-startup"
            checked={draft.startWithSystem}
            disabled={startupBusy || startup?.enabled == null}
            onChange={(e) => void changeStartup(e.target.checked)}
          />
          {startup?.enabled === null && <button type="button" onClick={() => void retryStartup()} disabled={startupBusy}>Retry</button>}
        </SettingRow>
        <SettingRow label="Watch clipboard for file links" htmlFor="set-clipboard" hint="Ask before adding copied file links.">
          <Checkbox id="set-clipboard" checked={draft.clipboardMonitor} onChange={e => patch("clipboardMonitor", e.target.checked)} />
        </SettingRow>
        <SettingRow label="Show notification when done" htmlFor="set-notify">
          <Checkbox
            id="set-notify"
            checked={draft.notifyOnComplete}
            onChange={(e) => patch("notifyOnComplete", e.target.checked)}
          />
        </SettingRow>
        <SettingRow label="Theme" htmlFor="set-theme">
          <Select id="set-theme" value={draft.theme} onChange={() => patch("theme", "dark")}>
            <option value="dark">Dark</option>
          </Select>
        </SettingRow>
        <SettingRow label="Language" htmlFor="set-language">
          <Select id="set-language" value={draft.language} onChange={() => patch("language", "en")}>
            <option value="en">English</option>
          </Select>
        </SettingRow>
      </SettingsSection>

      <SettingsSection id="settings-downloads" title="Downloads">
        <SettingRow label="Save files to" htmlFor="set-folder" error={folderError}>
          <input
            id="set-folder"
            className="input"
            value={draft.saveDir}
            spellCheck={false}
            aria-invalid={folderError !== null}
            onChange={(e) => patch("saveDir", e.target.value)}
          />
        </SettingRow>
        <SettingRow label="Downloads at the same time" htmlFor="set-concurrent">
          <Select
            id="set-concurrent"
            value={draft.maxConcurrent}
            onChange={(e) => patch("maxConcurrent", Number(e.target.value))}
          >
            {CONCURRENCY.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </Select>
        </SettingRow>
        <SettingRow label="Auto sort into categories" htmlFor="set-autosort">
          <Checkbox id="set-autosort" checked={draft.autoSort} onChange={(e) => patch("autoSort", e.target.checked)} />
        </SettingRow>
      </SettingsSection>

      <SettingsSection id="settings-browser" title="Browser capture">
        <SettingRow label="File types to capture" htmlFor="capture-types" hint="Changes sync to the browser when it checks NexLoad.">
          <div id="capture-types" className="capture-types">
            {CAPTURE_TYPES.map((type) => (
              <label key={type}>
                <Checkbox checked={draft.captureTypes.includes(type)} onChange={(e) => patch("captureTypes",
                  e.target.checked ? [...draft.captureTypes, type] : draft.captureTypes.filter((t) => t !== type))} />
                {type.toUpperCase()}
              </label>
            ))}
          </div>
        </SettingRow>
      </SettingsSection>

      <SettingsSection id="settings-network" title="Speed and network">
        <SettingRow label="Download limit" htmlFor="set-down-limit">
          <Select
            id="set-down-limit"
            value={LIMIT_STEPS[limitIndex(draft.downloadLimit)]}
            onChange={(e) => patch("downloadLimit", Number(e.target.value))}
          >
            {LIMIT_STEPS.map((step) => (
              <option key={step} value={step}>
                {limitLabel(step)}
              </option>
            ))}
          </Select>
        </SettingRow>
        <SettingRow label="Upload limit" htmlFor="set-up-limit" hint="Applies once upload support is added.">
          <Select
            id="set-up-limit"
            value={LIMIT_STEPS[limitIndex(draft.uploadLimit)]}
            onChange={(e) => patch("uploadLimit", Number(e.target.value))}
          >
            {LIMIT_STEPS.map((step) => (
              <option key={step} value={step}>
                {limitLabel(step)}
              </option>
            ))}
          </Select>
        </SettingRow>
        <SettingRow label="Proxy" htmlFor="set-proxy">
          <Select id="set-proxy" value={draft.proxyMode} onChange={(e) => patch("proxyMode", e.target.value as ProxyMode)}>
            <option value="none">None</option>
            <option value="system">System</option>
            <option value="custom">Custom</option>
          </Select>
        </SettingRow>
        {draft.proxyMode === "custom" && (
          <SettingRow label="Proxy address" htmlFor="set-proxy-url" error={proxyProblem}>
            <input
              id="set-proxy-url"
              className="input"
              placeholder="socks5://127.0.0.1:1080"
              value={draft.proxyUrl}
              spellCheck={false}
              aria-invalid={proxyProblem !== null}
              onChange={(e) => patch("proxyUrl", e.target.value)}
            />
          </SettingRow>
        )}
      </SettingsSection>

      <SettingsSection id="settings-about" title="About">
        <SettingRow label="NexLoad updates" htmlFor="check-updates">
          <div><button id="check-updates" type="button" className="button" disabled={updateBusy} onClick={onCheckUpdates}>Check for updates</button>
            <p role="status" aria-live="polite" style={{ overflowWrap: "anywhere" }}>{updateStatus}</p>
          </div>
        </SettingRow>
      </SettingsSection>

      <div className="settings-footer">
        <span className="settings-status" role="status" aria-live="polite">
          {status}
        </span>
        <button type="submit" className="button button-primary button-large" disabled={!dirty || !valid || saving || startupBusy}>
          {saving ? "Saving..." : "Save changes"}
        </button>
      </div>
    </form>
  );
}
