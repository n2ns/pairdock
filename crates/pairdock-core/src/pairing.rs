//! Pairing new devices to a Bolt receiver.
//!
//! The flow follows Solaar's implementation:
//!
//! 1. Enable wireless notifications and start device discovery. The receiver
//!    reports each device with a "details" notification and one or more
//!    "name" notifications that share a counter.
//! 2. Pair one of them by its address. The receiver then asks for a passkey:
//!    keyboards type a number, mice click a left/right sequence.
//! 3. A pairing status notification reports the new slot or an error.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use hidpp::{
    protocol::v10::Hidpp10Error,
    receiver::{
        ReceiverError,
        bolt::{self, DeviceKind, Event, PairingPasskeyPressType, PairingState},
    },
};
use serde::Serialize;
use tokio::time::{Instant, timeout, timeout_at};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

async fn request<T>(
    operation: impl Future<Output = Result<T, ReceiverError>>,
) -> Result<T, ReceiverError> {
    timeout(REQUEST_TIMEOUT, operation).await.map_err(|_| ReceiverError::Timeout)?
}

/// Devices handed to [`BoltPairing::pair`], by address. The event translator
/// needs them to tell whether a passkey has to be typed or clicked.
type PairingDevices = Arc<Mutex<HashMap<[u8; 6], Discovered>>>;

/// How long discovery runs before the receiver stops it, in seconds.
pub const DISCOVERY_TIMEOUT_SECS: u8 = 30;

/// A device in pairing mode found during discovery.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovered {
    pub address: [u8; 6],
    pub kind: DeviceKind,
    pub wpid: u16,
    pub authentication: u8,
    pub name: String,
}

impl Discovered {
    /// Keyboards authenticate by typing the passkey, everything else by
    /// clicking it.
    fn types_passkey(&self) -> bool {
        self.authentication & 0x01 != 0
    }

    /// How many bits of passkey the receiver should ask for. Solaar uses 20
    /// for keyboards and 10 for everything else.
    fn entropy(&self) -> u8 {
        if self.kind == DeviceKind::Keyboard { 20 } else { 10 }
    }
}

/// A mouse button to click while entering a passkey.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Click {
    Left,
    Right,
}

/// What the user has to do on the device to confirm pairing.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum PasskeyPrompt {
    /// Type these digits on the keyboard, then press Enter.
    Type(String),

    /// Click these buttons in order, then press left and right together.
    Click(Vec<Click>),
}

/// Progress of a pairing session.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PairingEvent {
    DiscoveryStarted,

    /// A device in pairing mode was found. Every address is reported once.
    Discovered(Discovered),

    /// Discovery ended, either because it timed out, was cancelled or because
    /// pairing started. A non-zero `error` means the receiver aborted it.
    DiscoveryStopped { error: u8 },

    /// The receiver waits for the passkey to be entered on the device.
    Passkey { address: [u8; 6], prompt: PasskeyPrompt },

    /// The user pressed a key while entering the passkey.
    PasskeyProgress { address: [u8; 6], press: PasskeyPress },

    /// The device was paired to `slot`.
    Paired { slot: u8 },

    /// Pairing ended without a new device.
    Failed { reason: String },
}

/// A press reported while the passkey is entered.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PasskeyPress {
    Started,
    Key,
    Submitted,
}

/// A running pairing session on a Bolt receiver.
pub struct BoltPairing {
    receiver: bolt::Receiver,
    notifications_were_on: bool,
    devices: PairingDevices,
}

impl BoltPairing {
    /// Enables notifications, starts discovery and returns the session along
    /// with its event stream.
    pub async fn start(
        receiver: bolt::Receiver,
    ) -> Result<(Self, async_channel::Receiver<PairingEvent>), ReceiverError> {
        let state = request(receiver.get_notification_state()).await?;
        if !state.wireless_notifications
            && let Err(err) = request(receiver.set_notification_state(notification_state(true))).await
        {
            // The write may have taken effect even if its acknowledgement was lost.
            if matches!(err, ReceiverError::Timeout) {
                let _ = request(receiver.set_notification_state(state)).await;
            }
            return Err(err);
        }

        let events = receiver.listen();
        let session = Self {
            receiver,
            notifications_were_on: state.wireless_notifications,
            devices: PairingDevices::default(),
        };
        if let Err(err) = session.rediscover().await {
            if matches!(err, ReceiverError::Timeout) {
                let _ = session.cancel_discovery().await;
            }
            let _ = session.restore_notifications().await;
            return Err(err);
        }
        let (tx, rx) = async_channel::unbounded();
        tokio::spawn(translate_events(events, tx, Arc::clone(&session.devices)));
        Ok((session, rx))
    }

    /// Starts another discovery round, e.g. after the previous one timed out.
    pub async fn rediscover(&self) -> Result<(), ReceiverError> {
        request(self.receiver.discover_devices(Some(DISCOVERY_TIMEOUT_SECS))).await
    }

    async fn cancel_discovery(&self) -> Result<(), ReceiverError> {
        match request(self.receiver.cancel_device_discovery()).await {
            // A receiver can reject cancellation when discovery has already stopped.
            Err(ReceiverError::Protocol(Hidpp10Error::RegisterAccess(_))) => Ok(()),
            result => result,
        }
    }

    /// Stops discovery and starts pairing the given device. Progress is
    /// reported through the event stream.
    pub async fn pair(&self, device: &Discovered) -> Result<(), ReceiverError> {
        self.cancel_discovery().await?;

        self.devices
            .lock()
            .unwrap()
            .insert(device.address, device.clone());

        // Slot 0 lets the receiver pick a free slot.
        request(self.receiver.pair_device(
            0,
            device.address,
            device.authentication,
            device.entropy(),
        )).await
    }

    /// Cancels discovery and restores the receiver's notification setting.
    pub async fn finish(self) -> Result<(), ReceiverError> {
        let cancelled = self.cancel_discovery().await;
        self.restore_notifications().await?;
        cancelled
    }

    async fn restore_notifications(&self) -> Result<(), ReceiverError> {
        if !self.notifications_were_on {
            request(self.receiver.set_notification_state(notification_state(false))).await?;
        }
        Ok(())
    }
}

fn notification_state(wireless: bool) -> bolt::NotificationState {
    bolt::NotificationStateBuilder::default()
        .wireless_notifications(wireless)
        .build()
        .expect("all fields are set")
}

/// Turns raw receiver events into [`PairingEvent`]s until either side closes.
async fn translate_events(
    rx: async_channel::Receiver<Event>,
    tx: async_channel::Sender<PairingEvent>,
    devices: PairingDevices,
) {
    // Discovery details and names arrive separately but share a counter.
    let mut details: HashMap<u16, (DeviceKind, u16, [u8; 6], u8)> = HashMap::new();
    let mut names: HashMap<u16, String> = HashMap::new();
    let mut reported: Vec<[u8; 6]> = Vec::new();

    let mut queued = VecDeque::new();
    loop {
        let event = match queued.pop_front() {
            Some(event) => event,
            None => {
                let Ok(event) = rx.recv().await else { break };
                event
            },
        };
        let out = match event {
            Event::DeviceDiscoveryStatus {
                discovery_enabled,
                error,
            } => Some(if discovery_enabled {
                details.clear();
                names.clear();
                reported.clear();
                PairingEvent::DiscoveryStarted
            } else {
                PairingEvent::DiscoveryStopped { error }
            }),
            Event::DeviceDiscoveryDeviceDetails {
                counter,
                kind,
                wpid,
                address,
                authentication,
            } => {
                details.insert(counter, (kind, wpid, address, authentication));
                complete_discovery(counter, &details, &names, &mut reported)
            },
            Event::DeviceDiscoveryDeviceName { counter, name } => {
                names.insert(counter, name);
                complete_discovery(counter, &details, &names, &mut reported)
            },
            Event::DeviceDiscoveryNameFragment { counter, part: 1, data } => {
                let name = collect_name(counter, data, &rx, &mut queued).await;
                names.insert(counter, name);
                complete_discovery(counter, &details, &names, &mut reported)
            },
            Event::PairingPasskeyRequest {
                device_address,
                passkey,
            } => {
                let device = devices.lock().unwrap().get(&device_address).cloned();
                let types = device.as_ref().is_none_or(Discovered::types_passkey);
                passkey_prompt(&passkey, types).map(|prompt| PairingEvent::Passkey {
                    address: device_address,
                    prompt,
                })
            },
            Event::PairingPasskeyPressed {
                device_address,
                press_type,
            } => Some(PairingEvent::PasskeyProgress {
                address: device_address,
                press: match press_type {
                    PairingPasskeyPressType::Initialization => PasskeyPress::Started,
                    PairingPasskeyPressType::Submit => PasskeyPress::Submitted,
                    _ => PasskeyPress::Key,
                },
            }),
            Event::PairingStatus {
                state,
                pairing_error,
                slot,
                ..
            } => match (state, pairing_error, slot) {
                (_, Some(err), _) => Some(PairingEvent::Failed {
                    reason: format!("{err:?}"),
                }),
                (PairingState::Paired, None, Some(slot)) => Some(PairingEvent::Paired { slot }),
                (PairingState::LockOpen, ..) => None,
                // Observed with an M650 when the final "both buttons" press was
                // reported as an 11th click instead of the submit press.
                _ => Some(PairingEvent::Failed {
                    reason: "the receiver aborted pairing (an extra or missing click?)".into(),
                }),
            },
            _ => None,
        };

        if let Some(out) = out
            && tx.send(out).await.is_err()
        {
            break;
        }
    }
}

/// Keep discovery order (the CLI pairs the first device) while allowing
/// interleaved notifications. Never wait past a discovery round for a tail.
async fn collect_name(
    counter: u16,
    first: [u8; 14],
    rx: &async_channel::Receiver<Event>,
    queued: &mut VecDeque<Event>,
) -> String {
    let length = usize::from(first[0]);
    let mut bytes = first[1..].to_vec();
    let mut next = 2;
    let mut cursor = 0;
    let deadline = Instant::now() + Duration::from_millis(100);
    while bytes.len() < length && Instant::now() < deadline {
        if cursor == queued.len() {
            let Ok(Ok(event)) = timeout_at(deadline, rx.recv()).await else {
                break;
            };
            queued.push_back(event);
        }
        match &queued[cursor] {
            Event::DeviceDiscoveryNameFragment { counter: id, part: 1, data }
                if *id == counter && *data == first =>
            {
                queued.remove(cursor);
            },
            Event::DeviceDiscoveryNameFragment { counter: id, part, data } if *id == counter => {
                if *part != next {
                    break;
                }
                bytes.extend_from_slice(&data[..(length - bytes.len()).min(data.len())]);
                next += 1;
                queued.remove(cursor);
            },
            Event::DeviceConnection(_)
            | Event::DeviceDiscoveryDeviceDetails { .. }
            | Event::DeviceDiscoveryDeviceName { .. }
            | Event::DeviceDiscoveryNameFragment { .. } => cursor += 1,
            _ => break,
        }
    }
    if let Err(err) = str::from_utf8(&bytes)
        && err.error_len().is_none()
    {
        bytes.truncate(err.valid_up_to());
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn complete_discovery(
    counter: u16,
    details: &HashMap<u16, (DeviceKind, u16, [u8; 6], u8)>,
    names: &HashMap<u16, String>,
    reported: &mut Vec<[u8; 6]>,
) -> Option<PairingEvent> {
    let (kind, wpid, address, authentication) = *details.get(&counter)?;
    let name = names.get(&counter)?.clone();
    if reported.contains(&address) {
        return None;
    }
    reported.push(address);

    Some(PairingEvent::Discovered(Discovered {
        address,
        kind,
        wpid,
        authentication,
        name,
    }))
}

/// Builds the prompt for a passkey. Mice receive the passkey as a decimal
/// number whose 10 lowest bits, most significant first, encode the clicks:
/// `1` is right, `0` is left.
fn passkey_prompt(passkey: &str, types: bool) -> Option<PasskeyPrompt> {
    if types {
        return Some(PasskeyPrompt::Type(passkey.to_string()));
    }

    let value: u32 = passkey.trim().parse().ok()?;
    let clicks = (0..10)
        .rev()
        .map(|bit| {
            if value >> bit & 1 == 1 {
                Click::Right
            } else {
                Click::Left
            }
        })
        .collect();
    Some(PasskeyPrompt::Click(clicks))
}

#[cfg(test)]
mod tests {
    use std::{
        error::Error,
        sync::{
            Arc,
            atomic::{AtomicU8, Ordering},
        },
        time::Duration,
    };

    use hidpp::{
        async_trait,
        channel::{HidppChannel, RawHidChannel},
    };

    use super::{
        BoltPairing, Click::*, PairingEvent, PasskeyPrompt, ReceiverError, bolt, passkey_prompt,
    };

    // A Bolt receiver with an independent notification bit already set. It can
    // withhold the discovery acknowledgement or send interleaved reports.
    struct TestReceiver {
        notifications: Arc<AtomicU8>,
        silent_discovery: bool,
        tx: async_channel::Sender<Vec<u8>>,
        rx: async_channel::Receiver<Vec<u8>>,
    }

    #[async_trait]
    impl RawHidChannel for TestReceiver {
        fn vendor_id(&self) -> u16 {
            0x046d
        }

        fn product_id(&self) -> u16 {
            0xc548
        }

        fn supports_short_long_hidpp(&self) -> Option<(bool, bool)> {
            Some((true, true))
        }

        async fn get_report_descriptor(
            &self,
            _: &mut [u8],
        ) -> Result<usize, Box<dyn Error + Sync + Send>> {
            unreachable!()
        }

        async fn write_report(&self, src: &[u8]) -> Result<usize, Box<dyn Error + Sync + Send>> {
            let mut reply = src.to_vec();
            match (src[2], src[3]) {
                (0x81, 0) => reply[5] = self.notifications.load(Ordering::SeqCst),
                (0x80, 0) => self.notifications.store(src[5], Ordering::SeqCst),
                (0x80, 0xc0) if src[5] == 1 => {
                    assert_eq!(self.notifications.load(Ordering::SeqCst), 0x09);
                    if self.silent_discovery {
                        return Ok(src.len());
                    }
                    let first = b"\x11\xff\x4f\x01\x00\x01\x0eAlto Keys K98";
                    let mut tail = vec![0; 20];
                    tail[..7].copy_from_slice(b"\x11\xff\x4f\x01\x00\x02M");
                    for report in [
                        vec![
                            0x11, 0xff, 0x4f, 1, 0, 0, 0, 1, 0x8e, 0xb3, 1, 2, 3, 4, 5, 6, 0, 0, 1, 0,
                        ],
                        first.to_vec(),
                        vec![0x10, 2, 0x41, 0x10, 2, 0x34, 0xb0],
                        first.to_vec(),
                        tail,
                    ] {
                        self.tx.try_send(report).unwrap();
                    }
                },
                _ => {},
            }
            self.tx.try_send(reply).unwrap();
            Ok(src.len())
        }

        async fn read_report(&self, buf: &mut [u8]) -> Result<usize, Box<dyn Error + Sync + Send>> {
            let report = self.rx.recv().await?;
            buf[..report.len()].copy_from_slice(&report);
            Ok(report.len())
        }
    }

    async fn receiver(silent_discovery: bool) -> (bolt::Receiver, Arc<AtomicU8>) {
        let notifications = Arc::new(AtomicU8::new(0x08));
        let (tx, rx) = async_channel::unbounded();
        let channel = HidppChannel::from_raw_channel(TestReceiver {
            notifications: Arc::clone(&notifications),
            silent_discovery,
            tx,
            rx,
        })
        .await
        .unwrap();
        (bolt::Receiver::new(Arc::new(channel)).unwrap(), notifications)
    }

    #[tokio::test]
    async fn discovery_timeout_restores_notifications() {
        let (bolt, notifications) = receiver(true).await;
        let result = tokio::time::timeout(Duration::from_secs(4), BoltPairing::start(bolt))
            .await
            .unwrap();
        assert!(matches!(result, Err(ReceiverError::Timeout)));
        assert_eq!(notifications.load(Ordering::SeqCst), 0x08);
    }

    #[tokio::test]
    async fn k98m_name_survives_mouse_connection_and_duplicate_first_report() {
        let (bolt, notifications) = receiver(false).await;
        let (session, events) = BoltPairing::start(bolt).await.unwrap();
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        let PairingEvent::Discovered(device) = event else {
            panic!("expected keyboard");
        };
        assert_eq!(device.name, "Alto Keys K98M");
        session.finish().await.unwrap();
        assert_eq!(notifications.load(Ordering::SeqCst), 0x08);
    }

    #[tokio::test]
    async fn discovery_joins_utf8_across_reports_without_consuming_other_devices() {
        use super::{Event, collect_name};

        let (input, rx) = async_channel::unbounded();
        let other = Event::DeviceDiscoveryDeviceName {
            counter: 2,
            name: "M650".into(),
        };
        input.try_send(other.clone()).unwrap();
        let mut data = [0; 14];
        data[..2].copy_from_slice(&[0x94, 0xae]);
        input.try_send(Event::DeviceDiscoveryNameFragment {
            counter: 1,
            part: 2,
            data,
        }).unwrap();
        let mut queued = Default::default();
        let first = *b"\x0fAlto Keys K9\xe9";
        assert_eq!(collect_name(1, first, &rx, &mut queued).await, "Alto Keys K9键");
        assert_eq!(queued.pop_front(), Some(other));
    }

    #[tokio::test]
    async fn k98m_discovery_joins_matching_fragments_or_falls_back_to_the_prefix() {
        use super::{DeviceKind, Event, translate_events};

        let (input, rx) = async_channel::unbounded();
        let (tx, events) = async_channel::unbounded();
        let worker = tokio::spawn(translate_events(rx, tx, Default::default()));
        let mut tail = [0; 14];
        tail[0] = b'M';

        // Repeat the first device, then send a mismatched continuation for the second.
        for (counter, continuation) in [(1, 1), (1, 1), (2, 3)] {
            for event in [
                Event::DeviceDiscoveryDeviceDetails {
                    counter,
                    kind: DeviceKind::Keyboard,
                    wpid: crate::controls::K98M,
                    address: [counter as u8; 6],
                    authentication: 1,
                },
                Event::DeviceDiscoveryNameFragment {
                    counter,
                    part: 1,
                    data: *b"\x0eAlto Keys K98",
                },
                Event::DeviceDiscoveryNameFragment {
                    counter: continuation,
                    part: 2,
                    data: tail,
                },
            ] {
                input.try_send(event).unwrap();
            }
        }

        for (address, name) in [([1; 6], "Alto Keys K98M"), ([2; 6], "Alto Keys K98")] {
            let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
                .await
                .unwrap()
                .unwrap();
            let PairingEvent::Discovered(device) = event else {
                panic!("expected discovered keyboard, got {event:?}");
            };
            assert_eq!(device.address, address);
            assert_eq!(device.kind, DeviceKind::Keyboard);
            assert_eq!(device.name, name);
        }
        drop(input);
        worker.await.unwrap();
        assert!(events.is_empty());
    }

    #[test]
    fn keyboard_types_the_passkey() {
        assert_eq!(
            passkey_prompt("123456", true),
            Some(PasskeyPrompt::Type("123456".into()))
        );
    }

    #[test]
    fn mouse_clicks_ten_bits_msb_first() {
        // 645 = 0b1010000101
        assert_eq!(
            passkey_prompt("000645", false),
            Some(PasskeyPrompt::Click(vec![
                Right, Left, Right, Left, Left, Left, Left, Right, Left, Right
            ]))
        );
    }

    #[test]
    fn mouse_ignores_bits_above_ten() {
        // 1024 + 1 only keeps the lowest bit set.
        let Some(PasskeyPrompt::Click(clicks)) = passkey_prompt("001025", false) else {
            panic!("expected clicks");
        };
        assert_eq!(clicks.iter().filter(|c| **c == Right).count(), 1);
        assert_eq!(clicks.last(), Some(&Right));
    }

    #[test]
    fn events_serialize_for_the_frontend() {
        use super::{Click, PairingEvent};
        let event = PairingEvent::Passkey {
            address: [1, 2, 3, 4, 5, 6],
            prompt: PasskeyPrompt::Click(vec![Click::Left, Click::Right]),
        };
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            r#"{"type":"passkey","address":[1,2,3,4,5,6],"prompt":{"kind":"click","value":["left","right"]}}"#
        );
        assert_eq!(
            serde_json::to_string(&PairingEvent::DiscoveryStopped { error: 1 }).unwrap(),
            r#"{"type":"discoveryStopped","error":1}"#
        );
    }

    #[test]
    fn rejects_garbage_mouse_passkey() {
        assert_eq!(passkey_prompt("abc", false), None);
    }
}
