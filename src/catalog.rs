use crate::types::{DeviceKind, LogicalTrigger, TransportType};

#[derive(Debug, Clone, Copy)]
pub struct CatalogEntry {
    pub pid: u16,
    pub name: &'static str,
    pub codename: &'static str,
    pub kind: DeviceKind,
    pub default_transport: Option<TransportType>,
    pub is_receiver: bool,
}

macro_rules! entry {
    ($pid:literal, $name:literal, $code:literal, $kind:ident, $transport:ident) => {
        CatalogEntry {
            pid: $pid,
            name: $name,
            codename: $code,
            kind: DeviceKind::$kind,
            default_transport: Some(TransportType::$transport),
            is_receiver: matches!(DeviceKind::$kind, DeviceKind::Receiver),
        }
    };
}

static CATALOG: &[CatalogEntry] = &[
    entry!(
        0xC52B,
        "Unifying Receiver",
        "UnifyingReceiver",
        Receiver,
        Unifying
    ),
    entry!(
        0xC532,
        "Unifying Receiver",
        "UnifyingReceiver",
        Receiver,
        Unifying
    ),
    entry!(0xC52F, "Nano Receiver", "NanoReceiver", Receiver, Unifying),
    entry!(0xC534, "Nano Receiver", "NanoReceiver", Receiver, Unifying),
    entry!(0xC537, "Nano Receiver", "NanoReceiver", Receiver, Unifying),
    entry!(
        0xC548,
        "Logi Bolt Receiver",
        "LogiBoltReceiver",
        Receiver,
        LogiBolt
    ),
    entry!(
        0xC539,
        "LIGHTSPEED Receiver",
        "LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC53A,
        "LIGHTSPEED Receiver",
        "LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC53D,
        "LIGHTSPEED Receiver",
        "LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC541,
        "LIGHTSPEED Receiver",
        "LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC545,
        "LIGHTSPEED Receiver",
        "LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC53F,
        "G305 LIGHTSPEED Receiver",
        "G305LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC547,
        "G515 / 2:1 LIGHTSPEED Receiver",
        "G51521LIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(
        0xC54D,
        "PRO LIGHTSPEED Receiver",
        "PROLIGHTSPEEDReceiver",
        Receiver,
        Lightspeed
    ),
    entry!(0xB042, "MX Master 4", "MXMaster4", Mouse, BluetoothHid),
    entry!(0x4110, "MX Master 4", "MXMaster4", Mouse, LogiBolt),
    entry!(0x4111, "MX Master 4", "MXMaster4", Mouse, LogiBolt),
    entry!(0xB034, "MX Master 3S", "MXMaster3S", Mouse, BluetoothHid),
    entry!(0x40A3, "MX Master 3S", "MXMaster3S", Mouse, LogiBolt),
    entry!(0xB023, "MX Master 3", "MXMaster3", Mouse, BluetoothHid),
    entry!(0x4082, "MX Master 3", "MXMaster3", Mouse, Unifying),
    entry!(0xB019, "MX Master 2S", "MXMaster2S", Mouse, BluetoothHid),
    entry!(0x4069, "MX Master 2S", "MXMaster2S", Mouse, Unifying),
    entry!(
        0xB037,
        "MX Anywhere 3S",
        "MXAnywhere3S",
        Mouse,
        BluetoothHid
    ),
    entry!(0xB025, "MX Anywhere 3", "MXAnywhere3", Mouse, BluetoothHid),
    entry!(0x4090, "MX Anywhere 3", "MXAnywhere3", Mouse, Unifying),
    entry!(0xB020, "MX Vertical", "MXVertical", Mouse, BluetoothHid),
    entry!(0x407B, "MX Vertical", "MXVertical", Mouse, Unifying),
    entry!(0xB031, "Lift", "Lift", Mouse, BluetoothHid),
    entry!(0xB015, "M720", "M720", Mouse, BluetoothHid),
    entry!(0x405E, "M720", "M720", Mouse, Unifying),
    entry!(
        0x4074,
        "G305 LIGHTSPEED",
        "G305LIGHTSPEED",
        Mouse,
        Lightspeed
    ),
    entry!(0xC088, "G Pro Wireless", "GProWireless", Mouse, UsbWired),
    entry!(0x4079, "G Pro Wireless", "GProWireless", Mouse, Lightspeed),
    entry!(
        0xC094,
        "G Pro X Superlight",
        "GProXSuperlight",
        Mouse,
        UsbWired
    ),
    entry!(
        0x4093,
        "G Pro X Superlight",
        "GProXSuperlight",
        Mouse,
        Lightspeed
    ),
    entry!(
        0xC09B,
        "G Pro X Superlight 2",
        "GProXSuperlight2",
        Mouse,
        UsbWired
    ),
    entry!(
        0x40B0,
        "G Pro X Superlight 2",
        "GProXSuperlight2",
        Mouse,
        Lightspeed
    ),
    entry!(0xC08B, "G502 HERO", "G502HERO", Mouse, UsbWired),
    entry!(0xC08D, "G502 LIGHTSPEED", "G502LIGHTSPEED", Mouse, UsbWired),
    entry!(
        0x407F,
        "G502 LIGHTSPEED",
        "G502LIGHTSPEED",
        Mouse,
        Lightspeed
    ),
    entry!(0xC099, "G502 X", "G502X", Mouse, UsbWired),
    entry!(
        0xC095,
        "G502 X LIGHTSPEED",
        "G502XLIGHTSPEED",
        Mouse,
        UsbWired
    ),
    entry!(
        0x409A,
        "G502 X LIGHTSPEED",
        "G502XLIGHTSPEED",
        Mouse,
        Lightspeed
    ),
    entry!(0x409B, "G502 X PLUS", "G502XPLUS", Mouse, Lightspeed),
    entry!(0xC084, "G203", "G203", Mouse, UsbWired),
    entry!(0xC092, "G203", "G203", Mouse, UsbWired),
    entry!(0xC093, "G303 Shroud", "G303Shroud", Mouse, UsbWired),
    entry!(0x4094, "G303 Shroud", "G303Shroud", Mouse, Lightspeed),
    entry!(0xC090, "G703", "G703", Mouse, UsbWired),
    entry!(0x4086, "G703", "G703", Mouse, Lightspeed),
    entry!(0xC091, "G903", "G903", Mouse, UsbWired),
    entry!(0x4087, "G903", "G903", Mouse, Lightspeed),
    entry!(0xB01D, "MX Ergo", "MXErgo", Trackball, BluetoothHid),
    entry!(0x406F, "MX Ergo", "MXErgo", Trackball, Unifying),
    entry!(
        0xC359,
        "G515 LIGHTSPEED TKL",
        "G515LIGHTSPEEDTKL",
        Keyboard,
        UsbWired
    ),
    entry!(
        0x40AE,
        "G515 LIGHTSPEED TKL",
        "G515LIGHTSPEEDTKL",
        Keyboard,
        Lightspeed
    ),
    entry!(
        0x0840,
        "G515 LIGHTSPEED TKL",
        "G515LIGHTSPEEDTKL",
        Keyboard,
        Lightspeed
    ),
    entry!(
        0x40AF,
        "G515 LIGHTSPEED TKL",
        "G515LIGHTSPEEDTKL",
        Keyboard,
        Lightspeed
    ),
    entry!(
        0xB384,
        "G515 LIGHTSPEED TKL",
        "G515LIGHTSPEEDTKL",
        Keyboard,
        BluetoothHid
    ),
    entry!(
        0xC339,
        "G Pro Mechanical Keyboard",
        "GProMechanicalKeyboard",
        Keyboard,
        UsbWired
    ),
    entry!(0xC343, "G Pro X", "GProX", Keyboard, UsbWired),
    entry!(0xC232, "G Keyboard", "GKeyboard", Keyboard, UsbWired),
    entry!(0xC352, "G Pro X TKL", "GProXTKL", Keyboard, UsbWired),
    entry!(0x40A8, "G Pro X TKL", "GProXTKL", Keyboard, Lightspeed),
    entry!(0xC35A, "G Pro X 60", "GProX60", Keyboard, UsbWired),
    entry!(0xB378, "MX Keys S", "MXKeysS", Keyboard, BluetoothHid),
    entry!(0xB35B, "MX Keys", "MXKeys", Keyboard, BluetoothHid),
    entry!(0x408A, "MX Keys", "MXKeys", Keyboard, Unifying),
    entry!(0xB369, "MX Keys Mini", "MXKeysMini", Keyboard, BluetoothHid),
    entry!(
        0xB366,
        "MX Mechanical",
        "MXMechanical",
        Keyboard,
        BluetoothHid
    ),
    entry!(
        0xB367,
        "MX Mechanical Mini",
        "MXMechanicalMini",
        Keyboard,
        BluetoothHid
    ),
    entry!(0xB350, "Craft", "Craft", Keyboard, BluetoothHid),
    entry!(0x4066, "Craft", "Craft", Keyboard, Unifying),
    entry!(0xB342, "K380", "K380", Keyboard, BluetoothHid),
    entry!(0xB359, "Ergo K860", "ErgoK860", Keyboard, BluetoothHid),
    entry!(0x4088, "Ergo K860", "ErgoK860", Keyboard, Unifying),
    entry!(0xC33E, "G915", "G915", Keyboard, UsbWired),
    entry!(0x407E, "G915", "G915", Keyboard, Lightspeed),
    entry!(0x408E, "G915 TKL", "G915TKL", Keyboard, Lightspeed),
    entry!(0xC35B, "G915 X", "G915X", Keyboard, UsbWired),
    entry!(0xC33F, "G815", "G815", Keyboard, UsbWired),
    entry!(0x409D, "G715", "G715", Keyboard, Lightspeed),
    entry!(0x4065, "G613", "G613", Keyboard, Lightspeed),
];

pub fn lookup_pid(pid: u16) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|entry| entry.pid == pid)
}

pub fn classify_receiver_transport(receiver_pid: u16) -> TransportType {
    // Nano receivers share the legacy receiver path.
    lookup_pid(receiver_pid)
        .filter(|e| e.is_receiver)
        .and_then(|e| e.default_transport)
        .unwrap_or(TransportType::Unifying)
}

pub fn receiver_fallback_device_hint(receiver_pid: u16) -> Option<(&'static str, DeviceKind)> {
    match receiver_pid {
        0xC53F => Some(("G305 LIGHTSPEED", DeviceKind::Mouse)),
        0xC547 => Some(("G515 LIGHTSPEED TKL", DeviceKind::Keyboard)),
        _ => None,
    }
}

pub use receiver_fallback_device_hint as receiver_Fallback_device_hint;

pub fn lookup_cid_name(cid: u16) -> &'static str {
    match cid {
        0x50 => "Left",
        0x51 => "Right",
        0x52 => "Middle",
        0x53 => "Back",
        0x56 => "Forward",
        0xc3 => "Gesture Button",
        0xc4 => "Wheel Mode Shift",
        0xd0..=0xd6 => "Programmable Media Key",
        0xd7 => "Thumb Action Button",
        0xe0..=0xeb => "Programmable Function Key",
        0xfd => "DPI Switch",
        0x1a0..=0x1af => "Haptic Sense Panel",
        0x6e..=0x79 => [
            "G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8", "G9", "G10", "G11", "G12",
        ][(cid - 0x6e) as usize],
        _ => "Custom HID++ Control",
    }
}

pub fn cid_to_logical_trigger(cid: u16) -> Option<LogicalTrigger> {
    use LogicalTrigger::*;
    Some(match cid {
        0 | 0x50 | 0x51 => return None,
        0x52 => MouseMiddle,
        0x53 => MouseBack,
        0x56 => MouseForward,
        0xc3 => GestureButton,
        0xc4 => SmartShiftButton,
        0xd7 => ActionButton,
        0x1a0..=0x1af => HapticPanel,
        0xfd => DpiButton,
        0x6e..=0x79 => GKey((cid - 0x6e + 1) as u8),
        _ => HidppCid(cid),
    })
}

pub fn hidpp_device_type_to_kind(dev_type: u8) -> DeviceKind {
    use DeviceKind::*;
    match dev_type {
        0 => Keyboard,
        2 => Numpad,
        3 => Mouse,
        4 => Touchpad,
        5 => Trackball,
        7 => Receiver,
        8 => Headset,
        // The device model has no separate remote or presenter category.
        _ => Unknown,
    }
}

pub fn silhouette(
    kind: DeviceKind,
    name: &str,
    controls: &[crate::types::ReprogControlInfo],
) -> crate::types::DeviceSilhouette {
    use crate::types::{ControlHotspot, DeviceSilhouette, SilhouetteKind::*};
    let n = name.to_ascii_lowercase();
    let mx = n.contains("master");
    let shape = match kind {
        DeviceKind::Trackball => Trackball,
        DeviceKind::Mouse if n.contains("305") || n.contains("304") => CompactMouse,
        DeviceKind::Mouse
            if n.starts_with('g')
                || n.contains("g pro")
                || n.contains("pro wireless")
                || n.contains("superlight")
                || n.contains("502") =>
        {
            GamingMouse
        }
        DeviceKind::Mouse if mx && n.contains("master 4") => MxMaster4,
        DeviceKind::Mouse => ErgoMouse,
        DeviceKind::Keyboard
            if n.contains("mini") || n.contains("pro x 60") || n.contains("60%") =>
        {
            CompactKeyboard
        }
        DeviceKind::Keyboard if n.contains("tkl") || n.contains("515") || n.contains("g pro") => {
            TklKeyboard
        }
        DeviceKind::Keyboard => FullKeyboard,
        _ => Generic,
    };
    let mut hotspots: Vec<ControlHotspot> = Vec::new();
    let mut add = |cid, x, y| {
        if let Some(trigger) = cid_to_logical_trigger(cid) {
            hotspots.push(ControlHotspot {
                cid,
                x,
                y,
                trigger,
                label: lookup_cid_name(cid).into(),
            });
        }
    };
    if matches!(kind, DeviceKind::Mouse | DeviceKind::Trackball) {
        add(0x52, if mx { 0.60 } else { 0.5 }, 0.21);
        if mx && n.contains("master 4") {
            // MX Master 4 physical left-side order (front to back):
            // Gesture button (in front of Forward) -> Forward -> Back -> Haptic Sense Panel.
            add(0xc4, 0.60, 0.365);
            add(0xc3, 0.175, 0.28);
            add(0x56, 0.155, 0.41);
            add(0x53, 0.145, 0.54);
            add(0x1a0, 0.17, 0.70);
        } else {
            add(0x56, 0.16, 0.41);
            add(0x53, 0.14, 0.55);
            if mx {
                add(0xc4, 0.60, 0.36);
                add(0xc3, 0.11, 0.75);
            }
        }
        if shape == CompactMouse || n.contains("502") {
            add(0xfd, 0.5, 0.37);
        }
    }
    if kind == DeviceKind::Keyboard
        && shape != CompactKeyboard
        && (n.contains("515") || n.contains("g pro") || n.contains("915"))
    {
        let width = if shape == FullKeyboard { 0.042 } else { 0.055 };
        for key in 0..12 {
            add(
                0xe0 + key,
                0.105 + width * key as f32 + 0.025 * (key / 4) as f32,
                0.08,
            );
        }
        for h in &mut hotspots {
            h.label = format!("F{}", h.cid - 0xe0 + 1);
        }
    }
    if n.contains("master") {
        let (tx, y_left, y_right) = if n.contains("master 4") {
            (0.305, 0.39, 0.47)
        } else {
            (0.29, 0.35, 0.45)
        };
        for (trigger, y) in [
            (LogicalTrigger::ThumbwheelLeft, y_left),
            (LogicalTrigger::ThumbwheelRight, y_right),
        ] {
            hotspots.push(ControlHotspot {
                cid: 0,
                x: tx,
                y,
                trigger,
                label: trigger.label().into(),
            });
        }
    }
    for c in controls {
        // HID++ 0x1B04 flags1 bit 7 (0x80) marks virtual controls (such as 0x00D7 Virtual
        // Gesture on MX Master 4), which are firmware targets rather than physical buttons.
        if (c.flags & 0x0080) != 0 || (shape == MxMaster4 && c.cid == 0xd7) {
            continue;
        }
        let Some(trigger) = cid_to_logical_trigger(c.cid) else {
            continue;
        };
        if hotspots.iter().any(|h| h.cid == c.cid || h.trigger == trigger) {
            continue;
        }
        let (x, y) = match c.cid {
            0xe0..=0xeb => (0.11 + 0.055 * (c.cid - 0xe0) as f32, 0.09),
            0xd0..=0xd6 => (0.69 + 0.045 * (c.cid - 0xd0) as f32, 0.18),
            0x6e..=0x79 => (0.035, 0.07 + 0.075 * (c.cid - 0x6e) as f32),
            _ => (0.1 + 0.1 * (hotspots.len() % 9) as f32, 0.88),
        };
        hotspots.push(ControlHotspot {
            cid: c.cid,
            x,
            y,
            trigger,
            label: c.name.clone(),
        });
    }
    DeviceSilhouette {
        kind: shape,
        hotspots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_controls_are_in_bounds() {
        for name in [
            "MX Master 4",
            "MX Master 3S",
            "G305",
            "G502",
            "G Pro X Superlight",
            "G515 LIGHTSPEED TKL",
            "G Pro Mechanical Keyboard",
        ] {
            let kind = if name.contains("TKL") || name.contains("Keyboard") {
                DeviceKind::Keyboard
            } else {
                DeviceKind::Mouse
            };
            let diagram = silhouette(kind, name, &[]);
            assert!(!diagram.hotspots.is_empty());
            assert!(diagram
                .hotspots
                .iter()
                .all(|h| (0.0..=1.0).contains(&h.x) && (0.0..=1.0).contains(&h.y)));
        }
    }
    #[test]
    fn silhouettes_match_layouts() {
        use crate::types::{DeviceKind::*, SilhouetteKind::*};
        for (kind, name, expected) in [
            (Keyboard, "G Pro X 60", CompactKeyboard),
            (Keyboard, "G515 LIGHTSPEED TKL", TklKeyboard),
            (Keyboard, "G Pro Mechanical Keyboard", TklKeyboard),
            (Mouse, "MX Master 3", ErgoMouse),
            (Mouse, "MX Master 3S", ErgoMouse),
            (Mouse, "MX Master 4", MxMaster4),
            (Mouse, "G305", CompactMouse),
            (Mouse, "G502", GamingMouse),
            (Mouse, "Logitech G Pro Wireless", GamingMouse),
            (Mouse, "PRO X SUPERLIGHT", GamingMouse),
        ] {
            let diagram = silhouette(kind, name, &[]);
            assert_eq!(diagram.kind, expected, "{name}");
            if expected == CompactKeyboard {
                assert!(diagram.hotspots.is_empty());
            }
        }
    }
    #[test]
    fn unique_products() {
        assert!(CATALOG.len() >= 80);
        for (i, e) in CATALOG.iter().enumerate() {
            assert!(!CATALOG[..i].iter().any(|p| p.pid == e.pid));
        }
        assert!(lookup_pid(0xffff).is_none());
    }
    #[test]
    fn mx_master_4_gesture_is_in_front_of_forward_and_back() {
        let virtual_d7 = crate::types::ReprogControlInfo {
            cid: 0xd7,
            tid: 0xb4,
            name: "Thumb Action Button".into(),
            flags: 0x03a0, // virtual (0x80) + divertable (0x20)
            divertable: true,
            persist_divertable: false,
            raw_xy_capable: true,
            diverted: false,
        };
        let alias_haptic = crate::types::ReprogControlInfo {
            cid: 0x1af,
            tid: 0x109,
            name: "Haptic Sense Panel".into(),
            flags: 0x0531,
            divertable: true,
            persist_divertable: false,
            raw_xy_capable: true,
            diverted: false,
        };
        let diagram = silhouette(
            DeviceKind::Mouse,
            "MX Master 4",
            &[virtual_d7, alias_haptic],
        );
        let y_of = |t: LogicalTrigger| {
            diagram
                .hotspots
                .iter()
                .find(|h| h.trigger == t)
                .map(|h| h.y)
                .expect("missing MX Master 4 hotspot")
        };
        let gesture_y = y_of(LogicalTrigger::GestureButton);
        let forward_y = y_of(LogicalTrigger::MouseForward);
        let back_y = y_of(LogicalTrigger::MouseBack);
        let haptic_y = y_of(LogicalTrigger::HapticPanel);
        assert!(gesture_y < forward_y, "Gesture must be in front of Forward");
        assert!(forward_y < back_y, "Forward must be in front of Back");
        assert!(back_y < haptic_y, "Haptic Sense Panel sits on thumb rest below side buttons");
        // Virtual 0x00D7 must not spawn a phantom physical button on MX Master 4, and
        // alias HapticPanel CIDs must not duplicate the Haptic Sense Panel hotspot.
        assert!(!diagram.hotspots.iter().any(|h| h.cid == 0xd7));
        assert_eq!(
            diagram
                .hotspots
                .iter()
                .filter(|h| h.trigger == LogicalTrigger::HapticPanel)
                .count(),
            1
        );
    }
    #[test]
    fn products_and_receivers() {
        use DeviceKind::*;
        for (id, name, kind) in [
            (0xb042, "MX Master 4", Mouse),
            (0xc359, "G515", Keyboard),
            (0xc339, "G Pro", Keyboard),
            (0x4074, "G305", Mouse),
            (0xc547, "G515", Receiver),
        ] {
            let entry = lookup_pid(id).unwrap();
            assert!(entry.name.contains(name));
            assert_eq!(entry.kind, kind);
        }
        assert_eq!(classify_receiver_transport(0xc548), TransportType::LogiBolt);
        assert_eq!(
            classify_receiver_transport(0xc547),
            TransportType::Lightspeed
        );
        assert_eq!(
            receiver_fallback_device_hint(0xc547),
            Some(("G515 LIGHTSPEED TKL", Keyboard))
        );
        assert_eq!(
            receiver_fallback_device_hint(0xc53f),
            Some(("G305 LIGHTSPEED", Mouse))
        );
    }
    #[test]
    fn controls() {
        assert_eq!(
            cid_to_logical_trigger(0xd7),
            Some(LogicalTrigger::ActionButton)
        );
        assert_eq!(
            cid_to_logical_trigger(0x1a0),
            Some(LogicalTrigger::HapticPanel)
        );
        for cid in (0xd0..=0xd6).chain(0xe0..=0xeb) {
            assert_eq!(
                cid_to_logical_trigger(cid),
                Some(LogicalTrigger::HidppCid(cid))
            );
        }
        assert_eq!(lookup_cid_name(0x79), "G12");
        assert_eq!(cid_to_logical_trigger(0x6e), Some(LogicalTrigger::GKey(1)));
        assert_eq!(
            cid_to_logical_trigger(0x1af),
            Some(LogicalTrigger::HapticPanel)
        );
        assert_eq!(cid_to_logical_trigger(0x50), None);
    }
}
