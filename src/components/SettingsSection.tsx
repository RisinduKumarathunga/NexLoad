import type { ReactNode } from "react";

export function SettingsSection({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="settings-section" aria-labelledby={id}>
      <h2 id={id} className="settings-section-title">
        {title}
      </h2>
      <div className="settings-rows">{children}</div>
    </section>
  );
}

interface SettingRowProps {
  label: string;
  htmlFor: string;
  hint?: string;
  error?: string | null;
  children: ReactNode;
}

export function SettingRow({ label, htmlFor, hint, error, children }: SettingRowProps) {
  return (
    <div className="setting-row">
      <div className="setting-text">
        <label htmlFor={htmlFor} className="setting-label">
          {label}
        </label>
        {hint && <span className="setting-hint">{hint}</span>}
        {error && (
          <span className="field-error" role="alert">
            {error}
          </span>
        )}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}
