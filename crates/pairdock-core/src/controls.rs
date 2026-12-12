//! Names of reprogrammable controls (HID++ `0x1b04` control IDs).
//!
//! Values come from Solaar's `special_keys.CONTROL` table and the K98M's
//! reported function-key positions.

pub const K98M: u16 = 0xb38e;

pub fn k98m_key(cid: u16) -> Option<&'static str> {
    Some(match cid {
        0x01a7 => "Backlight",
        0x0103 => "Dictation",
        0x0108 => "Emoji",
        0x010a => "Screenshot",
        0x011c => "Mute Microphone",
        0x00e5 => "Play / Pause",
        0x00e7 => "Mute Sound",
        0x00e8 => "Volume Down",
        0x00e9 => "Volume Up",
        0x01a3 => "Action 1",
        0x01a4 => "Action 2",
        0x01a5 => "Action 3",
        _ => return None,
    })
}

/// Returns a human-readable name for a control ID.
pub fn control_name(cid: u16) -> Option<&'static str> {
    Some(match cid {
        0x50 => "Left Button",
        0x51 => "Right Button",
        0x52 => "Middle Button",
        0x53 => "Back Button",
        0x54 => "Back",
        0x56 => "Forward Button",
        0x57 => "Forward",
        0x59 => "Button 6",
        0x5a => "Left Scroll (Button 7)",
        0x5b => "Left Tilt",
        0x5c => "Right Scroll (Button 8)",
        0x5d => "Right Tilt",
        0x5e => "Button 9",
        0x5f => "Button 10",
        0xc3 => "Gesture Button",
        0xc4 => "SmartShift",
        0xd7 => "Virtual Gesture Button",
        0xfd => "DPI Switch",
        _ => return k98m_key(cid),
    })
}
