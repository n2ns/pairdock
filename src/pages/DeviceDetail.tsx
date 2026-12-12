import { motion } from "motion/react";
import { useCallback, useEffect, useState } from "react";

import {
  actionFor,
  api,
  type AppShortcuts,
  type ButtonAction,
  isMac,
  type Config,
  type Control,
  type DeviceDetails,
  type PairedDevice,
} from "../api";
import { BatteryPill } from "../components/BatteryPill";
import { AppProfiles, chrome, rdm } from "../components/AppProfiles";
import { useAssignments } from "./useAssignments";
import { MouseArt, type MousePart, partForControl } from "../components/MouseArt";
import { MouseSideArt } from "../components/MouseSideArt";
import { displayShortcut, Keys, ShortcutRecorder } from "../components/ShortcutRecorder";
import { type Strings, useStrings } from "../i18n";
import { isK98M, keyboardKeys } from "../k98m";
import { KeyboardSettings } from "./KeyboardSettings";
import presets from "../presets.json";

interface Props {
  receiverId: string;
  device: PairedDevice;
  onBack: () => void;
}

export function DeviceDetail({ receiverId, device, onBack }: Props) {
  const t = useStrings();
  const [details, setDetails] = useState<DeviceDetails | null>(null);
  const [config, setConfig] = useState<Config | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [app, setApp] = useState("");
  const { save, status, resetFeedback, error: saveError } = useAssignments(receiverId, device, setConfig);
  const saving = status === "saving";

  const load = useCallback(() => {
    setError(null);
    setDetails(null);
    Promise.all([api.deviceDetails(receiverId, device.slot), api.getConfig()])
      .then(([d, c]) => {
        setDetails(d);
        setConfig(c);
        setSelected((s) => s ?? d.controls[0]?.cid ?? null);
      })
      .catch((e) => setError(String(e)));
  }, [receiverId, device.slot]);

  useEffect(load, [load]);

  const keyboard = isK98M(device);
  const controls = keyboard
    ? details?.controls.filter((c) => keyboardKeys.includes(c.cid) && c.divertable) ?? []
    : details?.controls ?? [];
  const apps = config?.devices[device.wpid]?.applications ?? {};
  const overrides = apps[app] ?? {};
  const appButtons = controls.filter((c) => c.divertable && macKeys[c.cid]);
  const visible = app ? appButtons : controls;
  const control = visible.find((c) => c.cid === selected) ?? visible[0];
  const presetKeys = app === chrome ? chromeKeys : app === rdm ? macKeys : {};
  const preset = Object.fromEntries(appButtons
    .filter(({ cid }) => presetKeys[cid])
    .map(({ cid }) => [cid, presetKeys[cid]]));
  const presetIds = Object.keys(preset).map(Number);
  const presetActive = presetIds.every((cid) => overrides[cid] === preset[cid]);

  function assignment(cid: number): ButtonAction {
    if (!app) return config ? actionFor(config, device.wpid, cid) : { type: "default" };
    return overrides[cid] ? { type: "shortcut", keys: overrides[cid] } : { type: "default" };
  }

  const partToCid = new Map<MousePart, number>();
  for (const c of visible) {
    const part = partForControl[c.cid];
    if (part) partToCid.set(part, c.cid);
  }

  const selectable = [...partToCid.keys()];
  const selectedPart = control ? (partForControl[control.cid] ?? null) : null;
  const marked = selectable.filter((p) => assignment(partToCid.get(p)!).type !== "default");

  function chooseControl(cid: number) {
    if (cid !== control?.cid) resetFeedback();
    setSelected(cid);
  }

  function selectPart(part: MousePart) {
    const cid = partToCid.get(part);
    if (!saving && cid !== undefined) chooseControl(cid);
  }

  async function apply(action: ButtonAction) {
    if (!control) return;
    const cid = control.cid;
    if (!app) return save(() => api.setButton(device.wpid, cid, action), [cid]);
    const next = { ...overrides };
    if (action.type === "shortcut") next[cid] = action.keys;
    else delete next[cid];
    return save(() => api.setApplication(device.wpid, app, next), [cid], app);
  }

  return (
    <div className={keyboard ? "page keyboard-page" : "page mouse-page"}>
      <header className="keyboard-heading">
        <button className="btn btn-ghost" onClick={onBack} aria-label={t.back}>←</button>
        <h1>{device.name}</h1>
        <span className="muted"><span className={`status-dot ${device.online || details ? "is-online" : ""}`} />
          {device.online || details ? t.online : t.offline}</span>
        {details && <output className="save-state" data-status={status} aria-live="polite">
          {["applied", "onFocus"].includes(status) ? "✓ " : ""}{t[status]}
        </output>}
        {details?.battery && <BatteryPill battery={details.battery} />}
      </header>
      {saveError && <div role="alert" className="notice-card card">{saveError}</div>}

      {error && (
        <div className="card notice-card">
          <p>{device.online ? error : t.deviceAsleep}</p>
          <button className="btn" onClick={load}>
            {t.retry}
          </button>
        </div>
      )}

      {!error && !details && (
        <div className="card stage-center">
          <div className="spinner" />
        </div>
      )}

      {details && controls.length === 0 && (
        <div className="card stage-center">
          <p className="muted">{t.noControls}</p>
        </div>
      )}

      {keyboard && controls.length > 0 && config && (
        <KeyboardSettings controls={controls} config={config} save={save} saving={saving} resetFeedback={resetFeedback}
          notice={<SendKeysNotice />} />
      )}
      {!keyboard && details && controls.length > 0 && config && (
        <div className="buttons-layout">
          <section className="card buttons-stage">
            <MouseArt
              size={150}
              sideLabels={{ back: t.sideBack, forward: t.sideForward }}
              selectable={selectable}
              selected={selectedPart}
              highlight={selectedPart ? [selectedPart] : []}
              marked={marked}
              onSelect={selectPart}
            />
            {(partToCid.has("back") || partToCid.has("forward")) && (
              <div className="side-view">
                <MouseSideArt
                  size={220}
                  labels={{
                    back: t.sideBack,
                    forward: t.sideForward,
                    front: t.sideFront,
                    rear: t.sideRear,
                  }}
                  selectable={selectable}
                  selected={selectedPart}
                  highlight={
                    selectedPart === "back" || selectedPart === "forward" ? [selectedPart] : []
                  }
                  marked={marked}
                  onSelect={selectPart}
                />
              </div>
            )}
            <p className="muted small">{t.buttonsHint}</p>
          </section>

          <fieldset className="card buttons-panel" disabled={saving}>
            {navigator.userAgent.includes("Windows") && appButtons.length > 0 && (
              <AppProfiles apps={apps} app={app} onSelect={(name) => { if (app !== name) resetFeedback(); setApp(name); }}
                tabs={appButtons.some(({ cid }) => chromeKeys[cid])} />
            )}
            {presetIds.length > 0 && <div className="mouse-preset">
              <strong>{app === chrome ? t.presetTabs : t.presetRemote}</strong>
              <button disabled={presetActive && status !== "pending"} onClick={() => save(
                () => api.setApplication(device.wpid, app, { ...overrides, ...preset }), presetIds, app
              )}>{presetActive ? (status === "pending" ? t.retry : "✓ " + t.presetActive) : t.applyPreset}</button>
            </div>}
            <ul className="control-list" aria-label={t.buttonsTitle}>
              {visible.map((c) => (
                <li key={c.cid}>
                  <button aria-pressed={c.cid === control?.cid}
                    className={`control-item ${c.cid === control?.cid ? "is-selected" : ""}`}
                    onClick={() => chooseControl(c.cid)}>
                    <ControlIcon cid={c.cid} />
                    <span className="control-name">{controlLabel(t, c)}</span>
                    {app && !overrides[c.cid] ? <span className="muted">{t.inheritButton}</span> :
                      <ActionSummary t={t} action={assignment(c.cid)} controls={controls} />}
                    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden>
                      <path d="m6 3 5 5-5 5" fill="none" stroke="currentColor" strokeWidth="1.5"/>
                    </svg>
                  </button>
                </li>
              ))}
            </ul>
            {control && <ActionEditor key={app + ":" + control.cid} app={!!app}
              control={control} controls={controls} action={assignment(control.cid)} onApply={apply} />}
          </fieldset>
        </div>
      )}
    </div>
  );
}

function ControlIcon({ cid }: { cid: number }) {
  const part = partForControl[cid];
  return <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor"
    strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {part === "middle" ? <><rect x="6" y="2" width="12" height="20" rx="6"/><path d="M12 3v8"/></>
      : part === "back" ? <path d="M21 12H3m7-7-7 7 7 7"/>
      : part === "forward" ? <path d="M3 12h18m-7-7 7 7-7 7"/>
      : <><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3"/></>}
  </svg>;
}

const chromeKeys: AppShortcuts = {
  0x53: "Ctrl+Shift+Tab",
  0x54: "Ctrl+Shift+Tab",
  0x56: "Ctrl+Tab",
  0x57: "Ctrl+Tab",
};
const macKeys: AppShortcuts = {
  0x52: "Ctrl+Up",
  0x53: "Ctrl+Left",
  0x54: "Ctrl+Left",
  0x56: "Ctrl+Right",
  0x57: "Ctrl+Right",
};

/** Shown while macOS does not let PairDock send shortcuts. Checks again every
 * few seconds, so it goes away once the user turns the permission on. */
function SendKeysNotice() {
  const t = useStrings();
  const [allowed, setAllowed] = useState(true);

  useEffect(() => {
    if (!isMac) return;
    const check = () => api.canSendKeys().then(setAllowed).catch(() => {});
    check();
    const timer = window.setInterval(check, 2000);
    return () => window.clearInterval(timer);
  }, []);

  if (allowed) return null;
  return (
    <div className="card notice-card">
      <div>
        <p>{t.sendKeysTitle}</p>
        <p className="muted small">{t.sendKeysHint}</p>
      </div>
      <button className="btn notice-action" onClick={() => api.requestSendKeys()}>
        {t.sendKeysAllow}
      </button>
    </div>
  );
}

function controlLabel(t: Strings, control: Control | number) {
  const cid = typeof control === "number" ? control : control.cid;
  const fallback = typeof control === "number" ? null : control.name;
  return t.controlNames[cid] ?? fallback ?? `0x${cid.toString(16)}`;
}

function ActionSummary({
  t,
  action,
  controls,
}: {
  t: Strings;
  action: ButtonAction;
  controls: Control[];
}) {
  switch (action.type) {
    case "default":
      return <span className="muted">{t.actionDefault}</span>;
    case "remap":
      return <span className="pill">→ {controlLabel(t, controls.find((c) => c.cid === action.to) ?? action.to)}</span>;
    case "shortcut":
      return <Keys shortcut={action.keys} />;
    case "disabled":
      return <span className="pill pill-muted">{t.actionDisabled}</span>;
  }
}

// The common shortcuts, per platform. src-tauri/tests/presets.rs checks that
// every one parses and has a label.
const PRESETS = [...(isMac ? presets.macos : presets.windows), ...presets.all] as {
  label: keyof Strings;
  keys: string;
}[];

function ActionEditor({
  app,
  control,
  controls,
  action,
  onApply,
}: {
  app: boolean;
  control: Control;
  controls: Control[];
  action: ButtonAction;
  onApply: (action: ButtonAction) => Promise<boolean | undefined>;
}) {
  const t = useStrings();
  const [mode, setMode] = useState<ButtonAction["type"]>(action.type);
  useEffect(() => setMode(action.type), [action.type, control.cid]);

  const options: { type: ButtonAction["type"]; label: string; enabled: boolean }[] = [
    { type: "default", label: app ? t.inheritButton : t.actionDefault, enabled: true },
    { type: "remap", label: t.actionRemap, enabled: !app && control.remappable && control.remapTargets.some((c) => c !== control.cid) },
    { type: "shortcut", label: t.actionShortcut, enabled: control.divertable },
    { type: "disabled", label: t.actionDisabled, enabled: !app && control.divertable },
  ];
  const hints = {
    default: app ? t.keyInherit : t.actionDefaultHint,
    remap: t.actionRemapHint,
    shortcut: t.actionShortcutHint,
    disabled: t.actionDisabledHint,
  };

  const choose = (type: ButtonAction["type"]) => {
    if (type === "default" || type === "disabled") {
      void onApply({ type }).then((ok) => { if (ok) setMode(type); });
    } else setMode(type);
  };

  return (
    <div className="editor">
      <div className="mouse-edit-head">
        <h2>{controlLabel(t, control)}</h2>
        <div className="segmented">
          {options
            .filter((o) => o.enabled)
            .map((o) => (
              <button
                key={o.type}
                aria-pressed={mode === o.type}
                className={mode === o.type ? "is-active" : ""}
                onClick={() => choose(o.type)}
              >
                {mode === o.type && (
                  <motion.span layoutId="segment" className="segment-bg" transition={{ type: "spring", stiffness: 400, damping: 32 }} />
                )}
                <span className="segment-label">{o.label}</span>
              </button>
            ))}
        </div>
      </div>
      {mode !== "shortcut" && <p className="muted small">{hints[mode]}</p>}

      {mode === "remap" && (
        <div className="choice-grid">
          {control.remapTargets
            .filter((cid) => cid !== control.cid)
            .map((cid) => (
              <button
                key={cid}
                className={`choice ${action.type === "remap" && action.to === cid ? "is-active" : ""}`}
                onClick={() => onApply({ type: "remap", to: cid })}
              >
                {controlLabel(t, controls.find((c) => c.cid === cid) ?? cid)}
              </button>
            ))}
        </div>
      )}

      {mode === "shortcut" && (
        <>
          <SendKeysNotice />
          <ShortcutRecorder
            value={action.type === "shortcut" ? action.keys : null}
            onChange={(keys) => onApply({ type: "shortcut", keys })}
          />
          <details className="shortcut-options">
            <summary>{t.commonShortcuts}</summary>
            <div className="choice-grid">
              {PRESETS.map((p) => (
                <button
                  key={p.keys}
                  className={`choice ${action.type === "shortcut" && action.keys === p.keys ? "is-active" : ""}`}
                  onClick={() => onApply({ type: "shortcut", keys: p.keys })}
                  title={displayShortcut(p.keys)}
                >
                  {t[p.label] as string}
                </button>
              ))}
            </div>
          </details>
          <small className="muted">{t.keyTray}</small>
        </>
      )}
    </div>
  );
}
