//! Commands invoked by the frontend.

use std::{sync::Arc, time::Duration};

use pairdock_core::{
    config::{ButtonAction, Config},
    controls::{K98M, k98m_key},
    inventory::{self, Battery, DeviceDetails, ReceiverSummary},
    keys::{self, parse_shortcut},
    pairing::{BoltPairing, PairingEvent},
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;
use tokio::time::timeout;

use crate::{
    RESTORE_LIMIT,
    update_marker,
    state::{AppState, DiscoveredDevices, PairingSession},
};

/// The event carrying [`PairingEvent`]s to the frontend.
const PAIRING_EVENT: &str = "pairing";

#[tauri::command]
pub async fn list_receivers() -> Result<Vec<ReceiverSummary>, String> {
    inventory::receivers().await
}

#[tauri::command]
pub async fn device_details(receiver_id: String, slot: u8) -> Result<DeviceDetails, String> {
    inventory::device_details(&receiver_id, slot).await
}

#[tauri::command]
pub async fn device_battery(receiver_id: String, slot: u8) -> Result<Option<Battery>, String> {
    inventory::device_battery(&receiver_id, slot).await
}

#[tauri::command]
pub async fn unpair(receiver_id: String, slot: u8, wpid: u16, unit_id: String) -> Result<(), String> {
    let (_chan, bolt) = inventory::open_bolt(&receiver_id).await?;
    unpair_checked(&bolt, slot, wpid, &unit_id).await
}

/// A slot may have been reused while the window was in the tray.
pub(crate) async fn unpair_checked(
    bolt: &hidpp::receiver::bolt::Receiver,
    slot: u8,
    wpid: u16,
    unit_id: &str,
) -> Result<(), String> {
    if !(1..=6).contains(&slot) {
        return Err("Invalid receiver slot".into());
    }
    let limit = Duration::from_secs(2);
    let info = timeout(limit, bolt.get_device_pairing_information(slot))
        .await
        .map_err(|_| "Timed out checking the paired device")?
        .map_err(|e| e.to_string())?;
    if info.wpid != wpid || format!("{:08X}", u32::from_be_bytes(info.unit_id)) != unit_id {
        return Err("Device changed. Refresh the device list.".into());
    }
    timeout(limit, bolt.unpair_device(slot))
        .await
        .map_err(|_| "Timed out removing the paired device")?
        .map_err(|e| e.to_string())
}

/// Starts discovery on a receiver. Progress arrives as `pairing` events.
#[tauri::command]
pub async fn start_pairing(
    app: AppHandle,
    state: State<'_, AppState>,
    receiver_id: String,
) -> Result<(), String> {
    let mut pairing = state.pairing.lock().await;
    if let Some(old) = pairing.take() {
        let _ = old.session.finish().await;
    }

    let (chan, bolt) = inventory::open_bolt(&receiver_id).await?;
    let (session, events) = BoltPairing::start(bolt).await.map_err(|e| e.to_string())?;

    let discovered = DiscoveredDevices::default();
    tauri::async_runtime::spawn({
        let discovered = Arc::clone(&discovered);
        async move {
            // A disconnected receiver stops producing notifications without
            // closing its event stream. Do not forward a previous session's events.
            let state = app.state::<AppState>();
            loop {
                let received = timeout(Duration::from_secs(1), events.recv()).await;
                let mut pairing = state.pairing.lock().await;
                let Some(active) = pairing.as_ref() else { break };
                if !Arc::ptr_eq(&active.discovered, &discovered) {
                    break;
                }
                if active.chan.is_closed() || matches!(received, Ok(Err(_))) {
                    pairing.take();
                    let _ = app.emit(PAIRING_EVENT, PairingEvent::Failed {
                        reason: "The receiver disconnected. Reconnect it and try again.".into(),
                    });
                    break;
                }
                let Ok(Ok(event)) = received else { continue };
                if let PairingEvent::Discovered(device) = &event {
                    discovered
                        .lock()
                        .unwrap()
                        .insert(device.address, device.clone());
                }
                let _ = app.emit(PAIRING_EVENT, &event);
            }
        }
    });

    *pairing = Some(PairingSession {
        session,
        chan,
        discovered,
    });
    Ok(())
}

/// Pairs a device reported by a `discovered` event.
#[tauri::command]
pub async fn pair_device(state: State<'_, AppState>, address: [u8; 6]) -> Result<(), String> {
    let pairing = state.pairing.lock().await;
    let pairing = pairing.as_ref().ok_or("pairing is not running")?;
    let device = pairing
        .discovered
        .lock()
        .unwrap()
        .get(&address)
        .cloned()
        .ok_or("unknown device")?;
    pairing.session.pair(&device).await.map_err(|e| e.to_string())
}

/// Ends the pairing session; also keeps discovery searching otherwise.
#[tauri::command]
pub async fn stop_pairing(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(pairing) = state.pairing.lock().await.take() {
        pairing.session.finish().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Restarts discovery after it timed out, used by the wizard while it waits.
#[tauri::command]
pub async fn rediscover(state: State<'_, AppState>) -> Result<(), String> {
    let pairing = state.pairing.lock().await;
    let pairing = pairing.as_ref().ok_or("pairing is not running")?;
    pairing.session.rediscover().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Config {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
pub async fn verify_reporting(
    state: State<'_, AppState>,
    receiver_id: String,
    slot: u8,
    wpid: u16,
    cids: Vec<u16>,
) -> Result<bool, String> {
    let config = state.config.lock().unwrap().clone();
    inventory::verify_reporting(&receiver_id, slot, wpid, &cids, &config).await
}

/// Assigns an action to a button of a device model and applies it.
#[tauri::command]
pub fn set_button(
    state: State<'_, AppState>,
    wpid: u16,
    cid: u16,
    action: ButtonAction,
) -> Result<Config, String> {
    if wpid == K98M && (k98m_key(cid).is_none() || matches!(action, ButtonAction::Remap { .. })) {
        return Err("Unsupported K98M assignment".into());
    }
    if let ButtonAction::Shortcut { keys } = &action {
        parse_shortcut(keys)?;
    }

    let mut config = state.config.lock().unwrap().clone();
    if let ButtonAction::Remap { to } = &action
        && config.has_override(wpid, cid)
        && pairdock_core::remap::mouse_button(*to).is_none()
    {
        return Err("Remove application shortcuts on this button first".into());
    }
    let buttons = &mut config.devices.entry(wpid).or_default().buttons;
    if action == ButtonAction::Default {
        buttons.remove(&cid);
    } else {
        buttons.insert(cid, action);
    }
    config.prune();

    state.store_config(config.clone())?;
    Ok(config)
}

#[tauri::command]
pub fn set_application(
    state: State<'_, AppState>,
    wpid: u16,
    name: String,
    shortcuts: std::collections::BTreeMap<u16, String>,
) -> Result<Config, String> {
    let mut config = state.config.lock().unwrap().clone();
    config.set_application(wpid, &name, shortcuts)?;
    state.store_config(config.clone())?;
    Ok(config)
}

/// Whether shortcuts can be sent: on macOS PairDock needs the Accessibility
/// permission for that.
#[tauri::command]
pub fn can_send_keys() -> bool {
    keys::can_send_keys()
}

/// Asks the system for the permission to send shortcuts.
#[tauri::command]
pub fn request_send_keys() {
    keys::request_send_keys();
}

/// A newer release, as shown to the user.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
}

/// Asks GitHub for a newer release.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<UpdateInfo>, String> {
    let updater = app
        .updater_builder()
        .on_before_exit({
            let app = app.clone();
            move || set_tray_visible(&app, false)
        })
        .build()
        .map_err(|e| e.to_string())?;
    let update = updater.check().await.map_err(|e| e.to_string())?;
    let info = update.as_ref().map(|update| UpdateInfo {
        version: update.version.clone(),
    });
    *state.update.lock().await = update;
    Ok(info)
}

/// Downloads the update found by [`check_update`], restores the buttons and
/// runs the installer, which restarts PairDock with the user's settings.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let update = state.update.lock().await.clone().ok_or("no update available")?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;

    // Leave the buttons working while PairDock is not running. The settings
    // file is untouched; the new version applies it again when it starts.
    state.shutdown(RESTORE_LIMIT).await;
    let marker = update_marker(&app);
    if let Some(marker) = &marker {
        let _ = marker.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(marker, "");
    }
    // On Windows this exits the app once the installer has started.
    if let Err(err) = update.install(bytes) {
        if let Some(marker) = &marker {
            let _ = std::fs::remove_file(marker);
        }
        set_tray_visible(&app, true);
        state.restart_engine();
        return Err(err.to_string());
    }
    app.restart()
}

/// Hide the icon before exit, but keep its menu and handlers if launching
/// the Windows installer fails after the updater's exit hook.
fn set_tray_visible(app: &AppHandle, visible: bool) {
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let handle = app.clone();
    let queued = app.run_on_main_thread(move || {
        if let Some(tray) = handle.tray_by_id("main")
            && let Err(err) = tray.set_visible(visible)
        {
            tracing::warn!("could not change tray visibility: {err}");
        }
        let _ = done_tx.send(());
    });
    if queued.is_ok() {
        let _ = done_rx.recv_timeout(Duration::from_secs(1));
    }
}

/// The project's home, opened from Settings. Fixed here so that the page can
/// only open this one address.
const REPOSITORY_URL: &str = "https://github.com/n2ns/pairdock";

/// Opens the GitHub repository in the default browser.
#[tauri::command]
pub fn open_repository(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_url(REPOSITORY_URL, None::<&str>)
        .map_err(|e| e.to_string())
}
