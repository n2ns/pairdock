import { useState, type ReactNode } from "react";

import { api, actionFor, isMac, type AppShortcuts, type Config, type Control } from "../api";
import { AppProfiles, chrome, rdm } from "../components/AppProfiles";
import type { SaveAssignment } from "./useAssignments";
import { displayShortcut, ShortcutRecorder } from "../components/ShortcutRecorder";
import { useStrings } from "../i18n";
import { actionKeys, functionKeys, keyboardKeys, K98M } from "../k98m";
import "./keyboard.css";

const profiles = [chrome, rdm];
const symbols = ["○", "◇", "☆"];
const keyLabels = [...functionKeys.map((_, i) => "F" + (i + 4)), ...symbols];
const editingKeys = ["C", "V", "X", "A", "Z", "Y"];
const rows = [
  "` 1 2 3 4 5 6 7 8 9 0 - = Backspace:2",
  "Tab:1.5 Q W E R T Y U I O P [ ] \\:1.5",
  "Caps:1.8 A S D F G H J K L ; ' Enter:2.2",
  "Shift:2.3 Z X C V B N M , . / Shift:1.7 ↑",
  "Ctrl:1.3 Win:1.3 Alt:1.3 _:6.1 Alt Fn Ctrl ← ↓ →",
];

interface Props {
  controls: Control[];
  config: Config;
  save: SaveAssignment;
  saving: boolean;
  resetFeedback: () => void;
  notice: ReactNode;
}

export function KeyboardSettings({ controls, config, save, saving, resetFeedback, notice }: Props) {
  const t = useStrings();
  const enabled = (cid: number) => controls.some((c) => c.cid === cid);
  const [cid, select] = useState(enabled(actionKeys[0]) ? actionKeys[0] : controls[0].cid);
  const [app, setApp] = useState("");
  const [record, setRecord] = useState(false);
  const apps = config.devices[K98M]?.applications ?? {};
  const overrides = apps[app] ?? {};
  const global = (key: number) => actionFor(config, K98M, key);
  const modified = (key: number) => app ? !!overrides[key] : global(key).type !== "default";
  const index = keyboardKeys.indexOf(cid);
  const base = global(cid);
  const keys = app ? overrides[cid] : base.type === "shortcut" ? base.keys : null;
  const mode = record || keys ? "shortcut" : app ? "default" : base.type;
  const profile = profiles.indexOf(app);
  const preset = profile === 0 ? ["Ctrl+Shift+Tab", "Ctrl+Tab"] : ["Ctrl+Left", "Ctrl+Right", "Ctrl+Up"];

  function switchTo(name: string, key: number) {
    if (name !== app || key !== cid) resetFeedback();
    setApp(name);
    select(key);
    setRecord(false);
  }

  async function assign(shortcut?: string) {
    const next = { ...overrides };
    if (shortcut) next[cid] = shortcut;
    else delete next[cid];
    const ok = await save(() => app
      ? api.setApplication(K98M, app, next)
      : api.setButton(K98M, cid, shortcut ? { type: "shortcut", keys: shortcut } : { type: "default" }),
      [cid], app);
    if (ok) setRecord(false);
  }

  async function applyPreset() {
    const next: AppShortcuts = { ...overrides };
    const edited = actionKeys.slice(0, preset.length).filter(enabled);
    for (const key of edited) next[key] = preset[actionKeys.indexOf(key)];
    if (await save(() => api.setApplication(K98M, app, next), edited, app)) {
      select(edited[0]);
      setRecord(false);
    }
  }

  function cap(key: number) {
    const i = keyboardKeys.indexOf(key);
    const action = global(key);
    const binding = (app && overrides[key]) || (action.type === "shortcut" ? action.keys :
      action.type === "disabled" ? t.actionDisabled : t.actionDefault);
    const label = keyLabels[i] + " · " + t.keyNames[i] + " · " + displayShortcut(binding);
    return (
      <button key={key} className="kc" disabled={!enabled(key)} aria-label={label}
        aria-pressed={cid === key} title={label} data-mark={modified(key)}
        onClick={() => switchTo(app, key)}>
        {keyLabels[i]}{i >= 9 && <small>{["End", "PgUp", "PgDn"][i - 9]}</small>}
      </button>
    );
  }

  return (
    <fieldset className="key-workspace" disabled={saving}>
      {navigator.userAgent.includes("Windows") && (
        <AppProfiles apps={apps} app={app} onSelect={(name) => switchTo(name, cid)} />
      )}

      <div className="key-board" role="group" aria-label={t.buttonsTitle}>
        <div className="key-row key-functions">
          <span className="kc">Esc</span>
          <div>{["F1", "F2", "F3"].map((f) => <span className="kc" key={f}>{f}</span>)}{cap(functionKeys[0])}</div>
          <div>{functionKeys.slice(1, 5).map(cap)}</div>
          <div>{functionKeys.slice(5).map(cap)}</div>
          <div><span className="kc">Del</span>{actionKeys.map(cap)}</div>
        </div>
        <div className="key-body" aria-hidden>
          <div className="key-alpha">
            {rows.map((row) => (
              <div className="key-row" key={row}>
                {row.split(" ").map((part, i) => {
                  const [key, width] = part.split(":");
                  return <span className="kc" key={i} style={{ flex: width || 1 }}>{key === "_" ? "" : key}</span>;
                })}
              </div>
            ))}
          </div>
          <div className="key-pad">
            {"Num / * − 7 8 9 + 4 5 6 1 2 3 Enter 0 .".split(" ").map((key) =>
              <span key={key} className="kc" style={{ gridRow: ["+", "Enter"].includes(key) ? "span 2" : undefined,
                gridColumn: key === "0" ? "span 2" : undefined }}>{key}</span>)}
          </div>
        </div>
      </div>
      <div className="key-legend">
        <span>{t.editableKeys}</span><span>{t.assignedKeys}</span>
      </div>

      <div className="key-editor">
        <div className="key-head">
          <b>{keyLabels[index]}</b><h2>{t.keyNames[index]}</h2>
          <div className="key-modes">
            <button aria-pressed={mode === "default"} onClick={() => assign()}>
              {app ? t.inheritButton : t.actionDefault}
            </button>
            <button aria-pressed={mode === "shortcut"} onClick={() => setRecord(true)}>{t.actionShortcut}</button>
            {!app && <button aria-pressed={mode === "disabled"}
              onClick={async () => {
                if (await save(() => api.setButton(K98M, cid, { type: "disabled" }), [cid])) setRecord(false);
              }}>{t.actionDisabled}</button>}
          </div>
        </div>
        {mode === "shortcut" ? <>
          {notice}
          <div className="key-line"><span>{t.actionShortcut}</span>
            <ShortcutRecorder key={app + ":" + cid} value={keys || null} onChange={assign} />
          </div>
          <div className="key-line"><span>{t.presets}</span>
            <div className="key-options">{editingKeys.map((letter, i) => {
              const value = (isMac ? "Cmd+" : "Ctrl+") + letter;
              return <button key={letter} aria-pressed={keys === value} title={value}
                onClick={() => assign(value)}>{t.keyPresets[i]} <small>{value}</small></button>;
            })}</div>
          </div>
        </> : <p className="muted">{app ? t.keyInherit + " " + (base.type === "shortcut" ? displayShortcut(base.keys) :
          base.type === "disabled" ? t.actionDisabled : t.actionDefault) :
          mode === "disabled" ? t.actionDisabledHint : t.keyDefault}</p>}
        {profile >= 0 && preset.some((_, i) => enabled(actionKeys[i])) &&
          <div className="key-preset">
            <span>{preset.map((v, i) => enabled(actionKeys[i]) ? symbols[i] + " " + displayShortcut(v) : "").join("　")}</span>
            <button className="btn" onClick={applyPreset}>{t.keyboardPreset}</button>
          </div>}
        <small className="muted">{t.keyTray}</small>
      </div>
    </fieldset>
  );
}
