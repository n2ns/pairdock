//! The resident engine that applies button assignments and turns diverted
//! button presses into keyboard or mouse input.
//!
//! Diversion and remapping are not persistent on most devices: they reset
//! when the device reconnects (wakes up, is switched off and on, ...). The
//! engine therefore listens for connection notifications and re-applies the
//! configuration every time a device comes online.

use std::{
    collections::HashMap,
    sync::Arc,
    time::Duration,
};

use enigo::{Button, Direction, Enigo, Mouse, Settings};
use hidapi::HidApi;
use hidpp::{
    channel::HidppChannel,
    device::Device,
    feature::{
        EmittingFeature,
        reprog_controls::{ControlFlags, ControlInfo, ReprogControlsEvent, ReprogControlsFeature},
    },
    receiver::{Receiver, bolt},
};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{Instant, timeout},
};

use crate::{
    config::{ButtonAction, Config},
    controls::{K98M, k98m_key},
    enumerate::{ChannelRole, list_receivers, open_receiver},
    keys::{self, Shortcut, parse_shortcut},
};

/// How often the engine looks for newly plugged-in receivers.
const RESCAN_INTERVAL: Duration = Duration::from_secs(3);

/// How often a receiver task checks whether its receiver is still there.
const LIVENESS_INTERVAL: Duration = Duration::from_secs(1);

/// Upper bound for a single request to a device. Devices that go to sleep in
/// the middle of a request never answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// The running engine. Dropping it without [`RemapEngine::stop`] leaves
/// diverted buttons diverted until the device reconnects.
pub struct RemapEngine {
    config: watch::Sender<Config>,
    stop: watch::Sender<bool>,
    task: JoinHandle<bool>,
}

impl RemapEngine {
    /// Starts the engine on the current tokio runtime.
    pub fn start(config: Config) -> Self {
        let (config_tx, config_rx) = watch::channel(config);
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run(config_rx, stop_rx, Injector::spawn()));
        Self {
            config: config_tx,
            stop: stop_tx,
            task,
        }
    }

    /// Applies a new configuration to all connected devices.
    pub fn set_config(&self, config: Config) {
        self.config.send_replace(config);
    }

    /// Restores every touched button to its default behavior and stops.
    ///
    /// Gives up after `limit` so that shutting down never hangs on a device
    /// that does not answer. Returns whether every device was restored.
    pub async fn stop(self, limit: Duration) -> bool {
        self.stop.send_replace(true);
        match timeout(limit, self.task).await {
            Ok(Ok(restored)) => restored,
            Ok(Err(_)) => false,
            Err(_) => {
                tracing::warn!("remap engine did not stop within {limit:?}");
                false
            },
        }
    }
}

/// Returns whether every device was restored.
async fn run(config: watch::Receiver<Config>, mut stop: watch::Receiver<bool>, injector: Injector) -> bool {
    let mut receivers: HashMap<String, (watch::Sender<bool>, JoinHandle<bool>)> = HashMap::new();

    loop {
        match HidApi::new() {
            Ok(api) => {
                let present = list_receivers(&api);

                // Stop tasks whose receiver disappeared or whose task ended.
                receivers.retain(|key, (stop, task)| {
                    let keep = !task.is_finished()
                        && present.iter().any(|iface| iface.id() == *key);
                    if !keep {
                        stop.send_replace(true);
                    }
                    keep
                });

                for iface in present {
                    let key = iface.id();
                    if receivers.contains_key(&key) {
                        continue;
                    }
                    match open_receiver(&api, &iface, ChannelRole::Engine).await {
                        Ok((chan, Receiver::Bolt(bolt))) => {
                            let (stop_tx, stop_rx) = watch::channel(false);
                            let task = tokio::spawn(run_bolt(
                                chan,
                                bolt,
                                config.clone(),
                                stop_rx,
                                injector.clone(),
                            ));
                            receivers.insert(key, (stop_tx, task));
                        },
                        Ok(_) => tracing::debug!("skipping unsupported receiver {key}"),
                        Err(err) => tracing::warn!("could not open receiver {key}: {err}"),
                    }
                }
            },
            Err(err) => tracing::warn!("could not enumerate HID devices: {err}"),
        }

        tokio::select! {
            _ = tokio::time::sleep(RESCAN_INTERVAL) => {},
            _ = stopped(&mut stop) => break,
        }
    }

    // Stop all receivers first so that they restore their devices in parallel.
    let tasks: Vec<_> = receivers
        .into_values()
        .map(|(stop, task)| {
            stop.send_replace(true);
            task
        })
        .collect();
    futures::future::join_all(tasks)
        .await
        .into_iter()
        .all(|restored| restored.unwrap_or(false))
}

/// Serves one Bolt receiver until it is unplugged or the engine stops.
/// Returns whether its devices were restored.
async fn run_bolt(
    chan: Arc<HidppChannel>,
    bolt: bolt::Receiver,
    mut config: watch::Receiver<Config>,
    mut stop: watch::Receiver<bool>,
    injector: Injector,
) -> bool {
    let events = bolt.listen();
    let notifications = bolt::NotificationStateBuilder::default()
        .wireless_notifications(true)
        .build()
        .expect("all fields are set");
    if let Err(err) = with_timeout(bolt.set_notification_state(notifications)).await {
        tracing::warn!("could not enable receiver notifications: {err}");
    }

    let mut devices: HashMap<u8, LiveDevice> = HashMap::new();
    // Slots that were announced online but did not finish initialization.
    // Keep the model and next attempt until they respond or go offline.
    let mut unreached: HashMap<u8, (u16, Instant)> = HashMap::new();

    // The receiver announces every paired device with a connection
    // notification, which the loop below handles like any other.
    if let Err(err) = with_timeout(bolt.trigger_device_arrival()).await {
        tracing::warn!("could not list paired devices: {err}");
    }

    let mut liveness = tokio::time::interval(LIVENESS_INTERVAL);
    let focus = Arc::new(tokio::sync::Notify::new());
    #[cfg(windows)]
    let mut listener = None;
    loop {
        #[cfg(windows)]
        {
            let active = devices.values().any(|d| d.wpid == K98M)
                && config
                    .borrow()
                    .devices
                    .get(&K98M)
                    .is_some_and(|d| !d.applications.is_empty());
            if !active {
                listener = None;
            } else if listener.is_none() {
                listener = crate::foreground::Changes::start(focus.clone());
            }
        }
        tokio::select! {
            _ = focus.notified() => {
                let app = crate::foreground::executable();
                let current = config.borrow().clone();
                for device in devices.values().filter(|d| d.wpid == K98M) {
                    device.apply_keyboard(&current, app.as_deref()).await;
                }
            },
            // A receiver that is unplugged and plugged back in between two
            // scans keeps its id, so the engine only reopens it once this task
            // ends. The event stream never closes on its own.
            _ = liveness.tick() => {
                if chan.is_closed() {
                    tracing::info!("receiver disconnected");
                    return true;
                }
                // Retry uncertain writes and recover missed foreground notifications.
                for device in devices.values().filter(|d| d.wpid == K98M) {
                    let current = config.borrow().clone();
                    device.apply(&current).await;
                }
                // Retry one slot per tick so a silent device cannot monopolize the receiver.
                if let Some((&index, &(wpid, due))) = unreached.iter().min_by_key(|(_, (_, due))| *due)
                    && due <= Instant::now()
                    && events.is_empty()
                    && !*stop.borrow()
                {
                    let applied = tokio::select! {
                        biased;
                        _ = stopped(&mut stop) => break,
                        result = attach(&chan, &mut devices, index, wpid, &config, &injector) => result,
                    };
                    if applied {
                        unreached.remove(&index);
                    } else {
                        unreached.insert(index, (wpid, Instant::now() + RESCAN_INTERVAL));
                    }
                }
            },
            event = events.recv() => {
                let Ok(event) = event else { break };
                if let bolt::Event::DeviceConnection(conn) = event {
                    devices.remove(&conn.index);
                    if conn.online {
                        if attach(&chan, &mut devices, conn.index, conn.wpid, &config, &injector).await {
                            unreached.remove(&conn.index);
                        } else {
                            unreached.insert(conn.index, (conn.wpid, Instant::now() + RESCAN_INTERVAL));
                        }
                    } else {
                        unreached.remove(&conn.index);
                    }
                }
            },
            changed = config.changed() => {
                if changed.is_err() { break; }
                let current = config.borrow_and_update().clone();
                for device in devices.values() {
                    if device.apply(&current).await {
                        unreached.remove(&device.index);
                    }
                }
            },
            _ = stopped(&mut stop) => break,
        }
    }

    // Open devices are restored below even if their first assignment failed.
    unreached.retain(|index, _| !devices.contains_key(index));
    // Devices announced but not handled yet were not restored either.
    while let Ok(event) = events.try_recv() {
        if let bolt::Event::DeviceConnection(conn) = event {
            if conn.online {
                unreached.insert(conn.index, (conn.wpid, Instant::now()));
            } else {
                unreached.remove(&conn.index);
            }
        }
    }

    restore(devices.values()).await && unreached.is_empty()
}

/// Returns every control of `devices` to its default behavior.
/// Devices are restored concurrently so that one that does not answer cannot
/// use up the time the others need.
/// Returns whether all of them answered.
async fn restore(devices: impl IntoIterator<Item = &LiveDevice>) -> bool {
    let defaults = Config::default();
    futures::future::join_all(devices.into_iter().map(|device| device.apply(&defaults)))
        .await
        .into_iter()
        .all(|answered| answered)
}

/// Initialize a new connection or retry its first assignment using the same listener.
async fn attach(
    chan: &Arc<HidppChannel>,
    devices: &mut HashMap<u8, LiveDevice>,
    index: u8,
    wpid: u16,
    config: &watch::Receiver<Config>,
    injector: &Injector,
) -> bool {
    if let std::collections::hash_map::Entry::Vacant(entry) = devices.entry(index) {
        match LiveDevice::open(Arc::clone(chan), index, wpid, config.clone(), injector.clone()).await {
            Ok(Some(device)) => {
                // Keep the device available to restore if a retry is interrupted.
                entry.insert(device);
            },
            Ok(None) => {
                tracing::debug!("device {index} has no reprogrammable controls");
                return true;
            },
            Err(err) => {
                tracing::warn!("could not initialize device {index}: {err}");
                return false;
            },
        }
    }
    let current = config.borrow().clone();
    let applied = devices[&index].apply(&current).await;
    // The normal liveness tick already retries individual keyboard writes.
    applied || wpid == K98M
}

/// A connected device with reprogrammable controls.
struct LiveDevice {
    index: u8,
    wpid: u16,
    reprog: Arc<ReprogControlsFeature>,
    controls: Vec<ControlInfo>,
    keyboard_state: watch::Sender<HashMap<u16, bool>>,
    listener: JoinHandle<()>,
}

impl Drop for LiveDevice {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

impl LiveDevice {
    async fn open(
        chan: Arc<HidppChannel>,
        index: u8,
        wpid: u16,
        config: watch::Receiver<Config>,
        injector: Injector,
    ) -> Result<Option<Self>, String> {
        let mut device = with_timeout(Device::new(chan, index)).await?;
        with_timeout(device.enumerate_features()).await?;
        let Some(reprog) = device.get_feature::<ReprogControlsFeature>() else {
            return Ok(None);
        };

        let count = with_timeout(reprog.get_count()).await?;
        let mut controls = Vec::with_capacity(count as usize);
        for i in 0..count {
            controls.push(with_timeout(reprog.get_control_info(i)).await?);
        }

        let (keyboard_state, keyboard_rx) = watch::channel(HashMap::new());
        let listener = tokio::spawn(handle_presses(
            reprog.listen(),
            wpid,
            config,
            injector,
            keyboard_rx,
        ));
        Ok(Some(Self {
            index,
            wpid,
            reprog,
            controls,
            keyboard_state,
            listener,
        }))
    }

    // Backlight and other firmware actions cannot be synthesized by the OS.
    // Return unassigned keys to the keyboard as soon as the app loses focus.
    async fn apply_keyboard(&self, config: &Config, app: Option<&str>) -> bool {
        let mut answered = true;
        let overrides = app.and_then(|name| config.devices.get(&K98M)?.applications.get(name));
        for control in &self.controls {
            let cid = control.cid;
            if k98m_key(cid).is_none() || !control.flags.has(ControlFlags::DIVERTABLE) {
                continue;
            }
            let divert = config.action(K98M, cid).needs_divert()
                || overrides.is_some_and(|keys| keys.contains_key(&cid));
            if self.keyboard_state.borrow().get(&cid) == Some(&divert) {
                continue;
            }
            // No target group is available on the K98M. Only set the diversion flag.
            let request = self
                .reprog
                .set_reporting(cid, Some(divert), None, None, None);
            match timeout(REQUEST_TIMEOUT, request).await {
                Ok(Ok(())) => self.keyboard_state.send_modify(|state| {
                    state.insert(cid, divert);
                }),
                failure => {
                    // A lost reply does not tell us whether the keyboard changed state.
                    self.keyboard_state.send_modify(|state| {
                        state.remove(&cid);
                    });
                    answered = false;
                    if let Ok(Err(err)) = failure {
                        tracing::warn!("K98M rejected {cid:#06x}: {err}");
                    } else {
                        tracing::warn!("K98M timed out on {cid:#06x}");
                        return false;
                    }
                },
            }
        }
        answered
    }

    /// Brings every control's reporting in line with `config`. Returns false
    /// if the device rejected a request or stopped answering.
    async fn apply(&self, config: &Config) -> bool {
        if self.wpid == K98M {
            let app = config
                .devices
                .get(&K98M)
                .filter(|d| !d.applications.is_empty())
                .and_then(|_| crate::foreground::executable());
            return self.apply_keyboard(config, app.as_deref()).await;
        }
        let mut applied = true;
        for control in &self.controls {
            let action = config.action(self.wpid, control.cid);
            let divertable = control.flags.has(ControlFlags::DIVERTABLE);
            let remappable = control.flags.has(ControlFlags::REPROGRAMMABLE);

            let (divert, remap) = match &action {
                _ if cfg!(windows) && divertable && config.has_override(self.wpid, control.cid) => {
                    (Some(true), remappable.then_some(control.cid))
                },
                ButtonAction::Default => (
                    divertable.then_some(false),
                    remappable.then_some(control.cid),
                ),
                ButtonAction::Remap { to } if remappable => {
                    (divertable.then_some(false), Some(*to))
                },
                action if action.needs_divert() && divertable => (Some(true), None),
                _ => {
                    tracing::warn!(
                        "device {} cannot use {action:?} on control {:#06x}",
                        self.index,
                        control.cid
                    );
                    continue;
                },
            };
            if divert.is_none() && remap.is_none() {
                continue;
            }

            let request = self.reprog.set_reporting(control.cid, divert, None, None, remap);
            match timeout(REQUEST_TIMEOUT, request).await {
                Ok(Ok(())) => {},
                Ok(Err(err)) => {
                    applied = false;
                    tracing::warn!(
                        "device {}: could not configure control {:#06x}: {err}",
                        self.index,
                        control.cid
                    );
                },
                // An asleep device would let every remaining control time out
                // as well; it is configured again when it comes back online.
                Err(_) => {
                    tracing::warn!("device {} did not answer", self.index);
                    return false;
                },
            }
        }
        applied
    }
}

pub fn mouse_button(cid: u16) -> Option<Button> {
    Some(match cid {
        0x50 => Button::Left,
        0x51 => Button::Right,
        0x52 => Button::Middle,
        0x53 | 0x54 => Button::Back,
        0x56 | 0x57 => Button::Forward,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Output {
    Keys(Shortcut),
    Mouse(Button),
    Disabled,
}

fn resolve(config: &Config, wpid: u16, cid: u16, executable: Option<&str>) -> Output {
    let keys =
        executable.and_then(|name| config.devices.get(&wpid)?.applications.get(name)?.get(&cid));
    let action = keys.map_or_else(
        || config.action(wpid, cid),
        |keys| ButtonAction::Shortcut { keys: keys.clone() },
    );
    match action {
        ButtonAction::Shortcut { keys } => match parse_shortcut(&keys) {
            Ok(shortcut) => Output::Keys(shortcut),
            Err(err) => {
                tracing::warn!("invalid shortcut {keys:?}: {err}");
                Output::Disabled
            },
        },
        ButtonAction::Default => mouse_button(cid).map_or(Output::Disabled, Output::Mouse),
        ButtonAction::Remap { to } => mouse_button(to).map_or(Output::Disabled, Output::Mouse),
        ButtonAction::Disabled => Output::Disabled,
    }
}

/// Resolve on the injector thread, after queuing and initializing Enigo.
/// The matching release always uses the same output, even across focus changes.
struct Press {
    config: watch::Receiver<Config>,
    wpid: u16,
    cid: u16,
    output: std::sync::OnceLock<Output>,
}

impl Press {
    fn output(&self, foreground: impl FnOnce() -> Option<String>) -> &Output {
        self.output.get_or_init(|| {
            let config = self.config.borrow();
            let app = config.has_override(self.wpid, self.cid).then(foreground).flatten();
            resolve(&config, self.wpid, self.cid, app.as_deref())
        })
    }
}

/// Turns diverted button events into paired presses and releases.
async fn handle_presses(
    events: async_channel::Receiver<ReprogControlsEvent>,
    wpid: u16,
    config: watch::Receiver<Config>,
    injector: Injector,
    mut keyboard: watch::Receiver<HashMap<u16, bool>>,
) {
    // Outputs currently held down, by control. Releases use the shortcut
    // or mouse button that was pressed even if the configuration changed in between.
    let mut held = HeldOutputs {
        keys: HashMap::new(),
        injector: injector.clone(),
    };
    let held = &mut held.keys;

    loop {
        let event = tokio::select! {
            changed = keyboard.changed(), if wpid == K98M => {
                if changed.is_err() { break; }
                // Firmware may no longer report key-up after diversion ends.
                let state = keyboard.borrow_and_update();
                held.retain(|cid, press| {
                    if state.get(cid) != Some(&true) {
                        injector.release(press.clone());
                        return false;
                    }
                    true
                });
                continue;
            },
            event = events.recv() => match event {
                Ok(event) => event,
                Err(_) => break,
            },
        };
        let ReprogControlsEvent::DivertedButtons(pressed) = event else {
            continue;
        };

        let released: Vec<u16> = held.keys().filter(|c| !pressed.contains(c)).copied().collect();
        for cid in released {
            if let Some(shortcut) = held.remove(&cid) {
                injector.release(shortcut);
            }
        }

        for cid in pressed {
            if held.contains_key(&cid)
                || (wpid == K98M && keyboard.borrow().get(&cid) == Some(&false))
            {
                continue;
            }
            held.insert(cid, injector.press(config.clone(), wpid, cid));
        }
    }
}

/// Releases the inputs still held down when the listener ends, including
/// when it is aborted because the device went away.
struct HeldOutputs {
    keys: HashMap<u16, Arc<Press>>,
    injector: Injector,
}

impl Drop for HeldOutputs {
    fn drop(&mut self) {
        for (_, shortcut) in self.keys.drain() {
            self.injector.release(shortcut);
        }
    }
}

/// Resolves once `stop` is set. Unlike `wait_for` it holds no borrow of the
/// value, so it can sit in a `select!` next to branches that await.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|stop| *stop).await;
}

async fn with_timeout<T, E: std::fmt::Display>(
    fut: impl Future<Output = Result<T, E>>,
) -> Result<T, String> {
    match timeout(REQUEST_TIMEOUT, fut).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err("the device did not answer".into()),
    }
}

/// Sends synthesized input from a dedicated thread; `enigo` handles are
/// not meant to be shared across threads.
#[derive(Clone)]
struct Injector(std::sync::mpsc::Sender<(Arc<Press>, Direction)>);

impl Injector {
    fn spawn() -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<(Arc<Press>, Direction)>();
        std::thread::spawn(move || {
            // Without the permission to send keys (Accessibility on macOS),
            // creating `Enigo` fails; it is tried again with every press, so
            // shortcuts start working as soon as the user grants it. Asking
            // for the permission is left to the UI.
            let settings = Settings {
                open_prompt_to_get_permissions: false,
                ..Settings::default()
            };
            let mut enigo = None;
            let mut warned = false;
            while let Ok((press, direction)) = rx.recv() {
                if direction == Direction::Release && press.output.get().is_none() {
                    continue;
                }
                if enigo.is_none() {
                    match Enigo::new(&settings) {
                        Ok(created) => enigo = Some(created),
                        Err(err) if !warned => {
                            tracing::error!("cannot synthesize input: {err}");
                            warned = true;
                        },
                        Err(_) => {},
                    }
                }
                let Some(enigo) = enigo.as_mut() else {
                    continue;
                };
                match press.output(crate::foreground::executable) {
                    Output::Keys(keys) => keys::send(enigo, keys, direction),
                    Output::Mouse(button) => {
                        if let Err(err) = enigo.button(*button, direction) {
                            tracing::warn!("cannot send mouse button: {err}");
                        }
                    },
                    Output::Disabled => {},
                }
            }
        });
        Self(tx)
    }

    fn press(&self, config: watch::Receiver<Config>, wpid: u16, cid: u16) -> Arc<Press> {
        let press = Arc::new(Press { config, wpid, cid, output: Default::default() });
        let _ = self.0.send((press.clone(), Direction::Press));
        press
    }

    fn release(&self, press: Arc<Press>) {
        let _ = self.0.send((press, Direction::Release));
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        error::Error,
        sync::{
            Arc, Condvar, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    use enigo::Direction;
    use hidpp::{
        async_trait,
        channel::{HidppChannel, RawHidChannel},
        feature::{
            CreatableFeature,
            reprog_controls::{ControlFlags, ControlInfo, ReprogControlsEvent, ReprogControlsFeature},
        },
        receiver::{Receiver, detect},
    };
    use tokio::sync::watch;

    use super::{Injector, LiveDevice, RemapEngine, handle_presses, restore, run_bolt};
    use crate::config::{ButtonAction, Config};

    fn rdm_config() -> Config {
        let mut config = Config::default();
        config.set_application(1, "RemoteDesktopManager.exe", [
            (0x53, "Ctrl+Left".into()),
            (0x56, "Ctrl+Right".into()),
            (0x52, "Ctrl+Up".into()),
        ].into()).unwrap();
        config
    }

    #[test]
    fn queued_press_uses_foreground_at_injection() {
        let config = rdm_config();
        let (tx, rx) = std::sync::mpsc::channel();
        let injector = Injector(tx);
        let held = injector.press(watch::channel(config).1, 1, 0x53);
        // Another window is active by the time the injector receives the press.
        let (press, _) = rx.recv().unwrap();
        let back = super::Output::Mouse(enigo::Button::Back);
        assert_eq!(press.output(|| Some("other.exe".into())), &back);
        injector.release(held);
        let (release, _) = rx.recv().unwrap();
        assert_eq!(release.output(|| Some("remotedesktopmanager.exe".into())), &back);
    }

    #[test]
    fn application_shortcuts_override_only_the_matching_model_and_app() {
        use super::{Output, resolve};
        let json = serde_json::to_string(&rdm_config()).unwrap();
        let mut config: Config = serde_json::from_str(&json).unwrap();
        let rdm = Some("remotedesktopmanager.exe");
        for (cid, keys, button) in [
            (0x53, "Ctrl+Left", enigo::Button::Back),
            (0x56, "Ctrl+Right", enigo::Button::Forward),
            (0x52, "Ctrl+Up", enigo::Button::Middle),
        ] {
            assert_eq!(resolve(&config, 1, cid, rdm), Output::Keys(super::parse_shortcut(keys).unwrap()));
            assert_eq!(resolve(&config, 1, cid, None), Output::Mouse(button));
            assert_eq!(resolve(&config, 2, cid, rdm), Output::Mouse(button));
        }
        let buttons = &mut config.devices.get_mut(&1).unwrap().buttons;
        buttons.insert(0x53, ButtonAction::Remap { to: 0x52 });
        buttons.insert(0x56, ButtonAction::Disabled);
        buttons.insert(0x52, ButtonAction::Shortcut { keys: "Ctrl+C".into() });
        let other = Some("other.exe");
        assert_eq!(resolve(&config, 1, 0x53, other), Output::Mouse(enigo::Button::Middle));
        assert_eq!(resolve(&config, 1, 0x56, other), Output::Disabled);
        assert_eq!(resolve(&config, 1, 0x52, other), Output::Keys(super::parse_shortcut("Ctrl+C").unwrap()));
        config.set_application(1, "RemoteDesktopManager.exe", Default::default()).unwrap();
        assert!(!config.has_override(1, 0x53));
        assert_eq!(resolve(&config, 1, 0x53, rdm), Output::Mouse(enigo::Button::Middle));
    }

    /// A Bolt receiver that answers its own requests and those of the devices
    /// in `answering` by echoing them, and records every report it is sent.
    /// Triggering device arrival announces the devices in `online`.
    struct ScriptedReceiver {
        reject_once: std::sync::atomic::AtomicBool,
        skip_first_ping: AtomicBool,
        answering: Vec<u8>,
        online: Vec<u8>,
        sent: Arc<Mutex<Vec<Vec<u8>>>>,
        inbox: (Mutex<VecDeque<Vec<u8>>>, Condvar),
    }

    impl ScriptedReceiver {
        fn new(answering: Vec<u8>, online: Vec<u8>) -> (Self, Arc<Mutex<Vec<Vec<u8>>>>) {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let receiver = Self {
                reject_once: false.into(),
                skip_first_ping: false.into(),
                answering,
                online,
                sent: Arc::clone(&sent),
                inbox: Default::default(),
            };
            (receiver, sent)
        }
    }

    #[async_trait]
    impl RawHidChannel for ScriptedReceiver {
        fn vendor_id(&self) -> u16 {
            0x046d
        }

        fn product_id(&self) -> u16 {
            0xc548
        }

        async fn write_report(&self, src: &[u8]) -> Result<usize, Box<dyn Error + Sync + Send>> {
            self.sent.lock().unwrap().push(src.to_vec());
            if src[1] != 0xff && self.skip_first_ping.swap(false, Ordering::SeqCst) {
                return Ok(src.len());
            }
            let (queue, ready) = &self.inbox;
            let mut queue = queue.lock().unwrap();
            if src[1] == 0xff && src[2] == 0x80 && src[3] == 0x02 {
                // Device arrival: one "mouse B02A online" notification each.
                for &index in &self.online {
                    queue.push_back(vec![0x10, index, 0x41, 0x04, 0x02, 0x2a, 0xb0]);
                }
            }
            if self.reject_once.swap(false, Ordering::SeqCst) {
                queue.push_back(vec![0x10, src[1], 0xff, src[2], src[3], 4, 0]);
            } else if src[1] == 0xff || self.answering.contains(&src[1]) {
                queue.push_back(src.to_vec());
            }
            ready.notify_all();
            Ok(src.len())
        }

        async fn read_report(&self, buf: &mut [u8]) -> Result<usize, Box<dyn Error + Sync + Send>> {
            let (queue, ready) = &self.inbox;
            let mut queue = queue.lock().unwrap();
            if queue.is_empty() {
                queue = ready.wait_timeout(queue, Duration::from_millis(50)).unwrap().0;
            }
            match queue.pop_front() {
                Some(report) => {
                    buf[..report.len()].copy_from_slice(&report);
                    Ok(report.len())
                },
                None => Ok(0),
            }
        }

        fn supports_short_long_hidpp(&self) -> Option<(bool, bool)> {
            Some((true, true))
        }

        async fn get_report_descriptor(
            &self,
            _buf: &mut [u8],
        ) -> Result<usize, Box<dyn Error + Sync + Send>> {
            unreachable!()
        }
    }

    fn sent_to(sent: &Mutex<Vec<Vec<u8>>>, index: u8) -> usize {
        sent.lock().unwrap().iter().filter(|r| r[1] == index).count()
    }

    /// A device with `controls` divertable controls.
    fn live_device(chan: &Arc<HidppChannel>, index: u8, controls: u16) -> LiveDevice {
        LiveDevice {
            index,
            wpid: 0xb02a,
            reprog: Arc::new(ReprogControlsFeature::new(Arc::clone(chan), index, 0x08)),
            controls: (0..controls)
                .map(|i| ControlInfo {
                    cid: 0x53 + i,
                    task_id: 0,
                    flags: ControlFlags(ControlFlags::DIVERTABLE),
                    position: 0,
                    group: 0,
                    group_mask: 0,
                })
                .collect(),
            keyboard_state: watch::channel(Default::default()).0,
            listener: tokio::spawn(async {}),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mouse_retries_rejected_assignment_without_reopening_the_slot() {
        let (receiver, sent) = ScriptedReceiver::new(vec![1], vec![]);
        receiver.reject_once.store(true, Ordering::SeqCst);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let mouse = live_device(&chan, 1, 1);
        let listener = mouse.listener.id();
        let mut devices = [(1, mouse)].into();
        let (_, config) = watch::channel(Config::default());
        let injector = Injector(std::sync::mpsc::channel().0);
        for expected in [false, true] {
            assert_eq!(
                super::attach(&chan, &mut devices, 1, 0xb02a, &config, &injector).await,
                expected
            );
            assert_eq!(devices[&1].listener.id(), listener);
        }
        assert_eq!(sent_to(&sent, 1), 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mouse_restore_reports_rejection_and_continues() {
        let (receiver, sent) = ScriptedReceiver::new(vec![1], vec![]);
        receiver.reject_once.store(true, Ordering::SeqCst);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let mouse = live_device(&chan, 1, 2);
        assert!(!restore([&mouse]).await);
        assert_eq!(sent_to(&sent, 1), 2);
        assert!(restore([&mouse]).await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn k98m_retries_uncertain_keys_and_continues_after_a_rejection() {
        let (receiver, sent) = ScriptedReceiver::new(vec![1], vec![]);
        receiver.reject_once.store(true, Ordering::SeqCst);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let mut device = live_device(&chan, 1, 2);
        device.wpid = super::K98M;
        device.controls[0].cid = 0x1a3;
        device.controls[1].cid = 0x1a4;
        device
            .keyboard_state
            .send_replace([(0x1a3, false), (0x1a4, false)].into());
        let mut config = Config::default();
        config
            .set_application(
                super::K98M,
                "Chrome.exe",
                [(0x1a3, "Ctrl+Shift+Tab".into()), (0x1a4, "Ctrl+Tab".into())].into(),
            )
            .unwrap();
        assert!(!device.apply_keyboard(&config, Some("chrome.exe")).await);
        let after_error = (
            sent_to(&sent, 1),
            device.keyboard_state.borrow().contains_key(&0x1a3),
        );
        assert!(restore([&device]).await);
        assert_eq!((after_error, sent_to(&sent, 1)), ((2, false), 4));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn k98m_returns_unassigned_keys_to_firmware_outside_the_app() {
        use super::{K98M, Output, resolve};

        let (receiver, sent) = ScriptedReceiver::new(vec![1], vec![]);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let mut device = live_device(&chan, 1, 12);
        device.wpid = K98M;
        let keys = [
            0x1a7, 0x103, 0x108, 0x10a, 0x11c, 0xe5, 0xe7, 0xe8, 0xe9, 0x1a3, 0x1a4, 0x1a5,
        ];
        for (control, cid) in device.controls.iter_mut().zip(keys) {
            control.cid = cid;
            control.flags = ControlFlags(0x430);
        }
        let mut config = Config::default();
        let overrides = keys
            .into_iter()
            .map(|cid| (cid, "Ctrl+Tab".into()))
            .collect();
        config
            .set_application(K98M, "Chrome.exe", overrides)
            .unwrap();
        let buttons = &mut config.devices.get_mut(&K98M).unwrap().buttons;
        buttons.insert(0x1a3, ButtonAction::Disabled);
        buttons.insert(
            0x1a4,
            ButtonAction::Shortcut {
                keys: "Ctrl+C".into(),
            },
        );
        let chrome = Some("chrome.exe");
        assert!(device.apply_keyboard(&config, chrome).await);
        assert!(device.apply_keyboard(&config, chrome).await);
        assert_eq!(sent_to(&sent, 1), 12);
        assert!(sent.lock().unwrap().iter().all(|r| r[6..9] == [3, 0, 0]));
        assert_eq!(
            resolve(&config, K98M, 0x1a3, chrome),
            Output::Keys(super::parse_shortcut("Ctrl+Tab").unwrap())
        );

        assert!(device.apply_keyboard(&config, None).await);
        assert_eq!(sent_to(&sent, 1), 22);
        assert!(
            sent.lock().unwrap()[12..]
                .iter()
                .all(|r| r[6..9] == [2, 0, 0])
        );
        assert_eq!(resolve(&config, K98M, 0x1a3, None), Output::Disabled);
        assert_eq!(
            resolve(&config, K98M, 0x1a4, None),
            Output::Keys(super::parse_shortcut("Ctrl+C").unwrap())
        );
        assert!(restore([&device]).await);
        assert_eq!(sent_to(&sent, 1), 24);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn k98m_releases_held_shortcuts_when_diversion_ends() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = Config::default();
        config
            .devices
            .entry(super::K98M)
            .or_default()
            .buttons
            .insert(
                0x1a3,
                ButtonAction::Shortcut {
                    keys: "Ctrl+C".into(),
                },
            );
        let (_, config_rx) = watch::channel(config);
        let (events_tx, events_rx) = async_channel::unbounded();
        let (state, keyboard) = watch::channel([(0x1a3, true)].into());
        let listener = tokio::spawn(handle_presses(
            events_rx,
            super::K98M,
            config_rx,
            Injector(tx),
            keyboard,
        ));
        events_tx
            .send(ReprogControlsEvent::DivertedButtons(vec![0x1a3]))
            .await
            .unwrap();
        let (press, direction) = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(direction, Direction::Press);
        state.send_replace([(0x1a3, false)].into());
        let (release, direction) = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(direction, Direction::Release);
        assert!(Arc::ptr_eq(&press, &release));
        drop(events_tx);
        listener.await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_the_listener_releases_held_shortcuts() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = Config::default();
        config.devices.entry(0xb02a).or_default().buttons.insert(0x53, ButtonAction::Shortcut {
            keys: "Ctrl+C".into(),
        });
        let (_config_tx, config_rx) = watch::channel(config);
        let (events_tx, events_rx) = async_channel::unbounded();
        let listener = tokio::spawn(handle_presses(
            events_rx,
            0xb02a,
            config_rx,
            Injector(tx),
            watch::channel(Default::default()).1,
        ));

        events_tx.send(ReprogControlsEvent::DivertedButtons(vec![0x53])).await.unwrap();
        let (_, direction) = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(direction, Direction::Press);

        // The device goes offline while the button is held down.
        listener.abort();
        let _ = listener.await;
        let (_, direction) = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("the held shortcut was never released");
        assert_eq!(direction, Direction::Release);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_silent_device_does_not_hold_up_restoring_the_others() {
        let (receiver, sent) = ScriptedReceiver::new(vec![2], vec![]);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let asleep = live_device(&chan, 1, 3);
        let awake = live_device(&chan, 2, 1);

        let started = Instant::now();
        let finished = tokio::time::timeout(Duration::from_secs(3), restore([&asleep, &awake])).await;

        assert_eq!(sent_to(&sent, 2), 1, "the awake device was not restored");
        let restored = finished.unwrap_or_else(|_| panic!("restoring took {:?}", started.elapsed()));
        assert!(!restored, "the asleep device was reported as restored");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_interrupts_a_retry_without_reporting_the_silent_device_as_restored() {
        let (receiver, sent) = ScriptedReceiver::new(vec![], vec![1]);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let Some(Receiver::Bolt(bolt)) = detect(Arc::clone(&chan)) else {
            panic!("not detected as a Bolt receiver");
        };

        let (_config_tx, config_rx) = watch::channel(Config::default());
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run_bolt(chan, bolt, config_rx, stop_rx, Injector::spawn()));

        // Stop during the retry, before its two-second request timeout.
        tokio::time::timeout(Duration::from_secs(9), async {
            while sent_to(&sent, 1) < 2 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.expect("missing retry");
        stop_tx.send_replace(true);
        let restored = tokio::time::timeout(Duration::from_secs(1), task).await.unwrap().unwrap();
        assert!(!restored, "a device that was never reached was reported as restored");
    }

    #[tokio::test]
    async fn stop_reports_devices_that_were_not_restored() {
        let engine = RemapEngine {
            config: watch::channel(Config::default()).0,
            stop: watch::channel(false).0,
            task: tokio::spawn(async { false }),
        };
        assert!(!engine.stop(Duration::from_secs(1)).await);
    }

    #[tokio::test]
    async fn stop_reports_restoring_that_did_not_finish() {
        let engine = RemapEngine {
            config: watch::channel(Config::default()).0,
            stop: watch::channel(false).0,
            task: tokio::spawn(std::future::pending()),
        };
        assert!(!engine.stop(Duration::from_millis(10)).await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_device_that_misses_its_first_ping_is_retried_without_reconnecting() {
        let (receiver, sent) = ScriptedReceiver::new(vec![1], vec![1]);
        receiver.skip_first_ping.store(true, Ordering::SeqCst);
        let chan = Arc::new(HidppChannel::from_raw_channel(receiver).await.unwrap());
        let Some(Receiver::Bolt(bolt)) = detect(Arc::clone(&chan)) else {
            panic!("not detected as a Bolt receiver");
        };

        let (_config_tx, config_rx) = watch::channel(Config::default());
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run_bolt(chan, bolt, config_rx, stop_rx, Injector::spawn()));

        // Only one attempt until the first timeout and the retry delay have elapsed.
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(sent_to(&sent, 1), 1);
        tokio::time::timeout(Duration::from_secs(6), async {
            while sent_to(&sent, 1) < 3 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.expect("expected another ping followed by feature discovery");
        stop_tx.send_replace(true);
        assert!(task.await.unwrap());
    }

    /// A Bolt receiver that never answers and can be "unplugged", after which
    /// every read fails like a vanished HID handle.
    struct FakeReceiver {
        unplugged: Arc<AtomicBool>,
    }

    #[async_trait]
    impl RawHidChannel for FakeReceiver {
        fn vendor_id(&self) -> u16 {
            0x046d
        }

        fn product_id(&self) -> u16 {
            0xc548
        }

        async fn write_report(&self, src: &[u8]) -> Result<usize, Box<dyn Error + Sync + Send>> {
            Ok(src.len())
        }

        async fn read_report(&self, _buf: &mut [u8]) -> Result<usize, Box<dyn Error + Sync + Send>> {
            if self.unplugged.load(Ordering::SeqCst) {
                return Err("device disconnected".into());
            }
            std::thread::sleep(Duration::from_millis(20));
            Ok(0)
        }

        fn supports_short_long_hidpp(&self) -> Option<(bool, bool)> {
            Some((true, true))
        }

        async fn get_report_descriptor(
            &self,
            _buf: &mut [u8],
        ) -> Result<usize, Box<dyn Error + Sync + Send>> {
            unreachable!()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn receiver_task_ends_when_the_receiver_is_unplugged() {
        let unplugged = Arc::new(AtomicBool::new(false));
        let chan = Arc::new(
            HidppChannel::from_raw_channel(FakeReceiver {
                unplugged: Arc::clone(&unplugged),
            })
            .await
            .unwrap(),
        );
        let Some(Receiver::Bolt(bolt)) = detect(Arc::clone(&chan)) else {
            panic!("not detected as a Bolt receiver");
        };

        let (_config_tx, config_rx) = watch::channel(Config::default());
        let (_stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run_bolt(chan, bolt, config_rx, stop_rx, Injector::spawn()));

        // Startup requests time out (nobody answers), then the task waits for
        // events. Unplug the receiver while it waits.
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(!task.is_finished());
        unplugged.store(true, Ordering::SeqCst);

        // The engine only reopens receivers whose task ended, so it must end.
        tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .expect("the receiver task kept running on an unplugged receiver")
            .unwrap();
    }
}
