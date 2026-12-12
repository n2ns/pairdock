import { useState } from "react";
import type { AppShortcuts } from "../api";
import { useStrings } from "../i18n";

export const chrome = "chrome.exe";
export const rdm = "remotedesktopmanager.exe";
const labels: Record<string, string> = { [chrome]: "Chrome", [rdm]: "RDM" };

export function AppProfiles({ apps, app, onSelect, tabs = true }: {
  apps: Record<string, AppShortcuts>;
  app: string;
  onSelect: (name: string) => void;
  tabs?: boolean;
}) {
  const t = useStrings();
  const [adding, setAdding] = useState(false);
  const names = new Set([...(tabs ? [chrome] : []), rdm, ...Object.keys(apps), app]);
  function select(name: string) {
    setAdding(false);
    onSelect(name);
  }

  return (
    <div className="key-profiles" role="group" aria-label={t.appShortcuts}>
      <button aria-pressed={!app} onClick={() => select("")}>
        <svg width="16" height="16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden>
          <circle cx="10" cy="10" r="8"/><ellipse cx="10" cy="10" rx="3.6" ry="8"/><path d="M2 10h16"/>
        </svg>{t.generalKeys}
      </button>
      {[...names].filter(Boolean).map((name) => (
        <button key={name} title={name} aria-pressed={app === name} onClick={() => select(name)}>
          {name === chrome && <i className="chrome-dot" />}
          {name === rdm && <svg width="17" height="17" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
            <rect x="2" y="3" width="16" height="11" rx="2"/><path d="M10 14v3M6 17h8"/>
          </svg>}
          {labels[name] ?? name}
        </button>
      ))}
      {adding ? (
        <form onSubmit={(e) => {
          e.preventDefault();
          const input = e.currentTarget.elements.namedItem("app") as HTMLInputElement;
          const name = input.value.trim().toLowerCase();
          if (/^[^/\\:]+\.exe$/.test(name)) select(name);
          else {
            input.setCustomValidity(t.exeName);
            input.reportValidity();
          }
        }}>
          <input name="app" aria-label={t.exeName} placeholder={t.exeName} autoFocus required
            onInput={(e) => e.currentTarget.setCustomValidity("")}
            onKeyDown={(e) => { if (e.key === "Escape") setAdding(false); }} />
          <button aria-label={t.addApp}>✓</button>
          <button type="button" aria-label={t.cancel} onClick={() => setAdding(false)}>×</button>
        </form>
      ) : <button onClick={() => setAdding(true)}>＋ {t.addApp}</button>}
    </div>
  );
}
