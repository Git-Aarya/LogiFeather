mod audio_viz;
pub mod ble_gatt;
pub mod features;
pub mod protocol;
pub mod win_hid;

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use crate::catalog::{
    classify_receiver_transport, lookup_cid_name, lookup_pid, receiver_fallback_device_hint,
};
use crate::config::SavedDeviceSettings;
use crate::hid::ble_gatt::{enumerate_logitech_ble_devices, BleGattChannel, DiscoveredBleDevice};
use crate::hid::features::{battery, haptic, keyboard, mouse, onboard, pairing, reprog, root};
use crate::hid::protocol::{
    FeatureCache, HidppChannel, HidppError, HidppPacket, DEVICE_INDEX_DIRECT,
};
use crate::hid::win_hid::{enumerate_logitech_hidpp_groups, DiscoveredHidGroup, WinHidChannel};
use crate::types::*;

struct ActiveDeviceNode {
    snapshot: DeviceSnapshot,
    channel_idx: Option<usize>,
    cache: Option<FeatureCache>,
}

enum Playback {
    Audio(audio_viz::Loopback, AudioVisualizerConfig),
    Animation(RgbAnimation, usize),
}
struct Player {
    playback: Playback,
    due: Instant,
    brightness: u8,
    last_base: Option<[u8; 3]>,
    previous: Vec<[u8; 3]>,
    changed: Vec<u8>,
}

fn advance(animation: &RgbAnimation, index: &mut usize) -> Option<Duration> {
    let delay = animation.frames.get(*index)?.duration_ms.max(1);
    *index += 1;
    if *index == animation.frames.len() {
        if !animation.loop_frames {
            return None;
        }
        *index = 0;
    }
    Some(Duration::from_millis(delay.into()))
}

impl Player {
    fn tick(
        &mut self,
        d: &mut ActiveDeviceNode,
        ch: &mut dyn HidppChannel,
    ) -> Result<bool, HidppError> {
        let cache = d.cache.as_mut().ok_or(HidppError::DeviceOffline)?;
        let keys = d
            .snapshot
            .per_key_lighting
            .as_ref()
            .map_or(&[][..], |k| k.supported_keys.as_slice());
        let started = Instant::now();
        let generated;
        let (effect, base, colors, delay) = match &mut self.playback {
            Playback::Audio(stream, config) => {
                stream.sample().map_err(|e| HidppError::Io(e.to_string()))?;
                generated = stream.frame(config, keys);
                (
                    RgbEffectKind::AudioVisualizer,
                    generated.0,
                    &generated.1,
                    Some(Duration::from_millis(50)),
                )
            }
            Playback::Animation(animation, index) => {
                let frame = animation
                    .frames
                    .get(*index)
                    .ok_or_else(|| HidppError::Io("Empty animation".into()))?;
                (
                    RgbEffectKind::CustomAnimation,
                    frame.base_rgb,
                    &frame.keys,
                    advance(animation, index),
                )
            }
        };
        let brightness = self.brightness;
        // Claim software control once, then send just the changed LEDs. A silent
        // stream still drains WASAPI but generates no repeated black HID frames.
        let protocol =
            if self.last_base.is_none() || (keys.is_empty() && self.last_base != Some(base)) {
                Some(keyboard::set_lighting(
                    ch,
                    cache,
                    RgbEffectKind::Static,
                    base,
                    brightness,
                    5,
                )?)
            } else {
                None
            };
        self.changed.clear();
        for (index, &key) in keys.iter().enumerate() {
            let rgb = colors.get(&key).copied().unwrap_or(base);
            if self.previous.get(index) != Some(&rgb) {
                self.changed.push(key);
                if index == self.previous.len() {
                    self.previous.push(rgb)
                } else {
                    self.previous[index] = rgb
                }
            }
        }
        if !self.changed.is_empty() {
            let idx = cache
                .get_index(0x8081)
                .ok_or(HidppError::FeatureNotSupported(0x8081))?;
            keyboard::write_keys(ch, cache, idx, &self.changed, colors, base, brightness)?;
        }
        if let Some(protocol) = protocol {
            d.snapshot.lighting = Some(LightingState {
                protocol,
                effect,
                rgb: base,
                brightness,
                speed: 5,
                software_control: true,
            });
            if let Some(profile) = &mut d.snapshot.onboard_profiles {
                profile.mode = OnboardMode::SoftwareControl;
            }
        }
        self.last_base = Some(base);
        if let Some(delay) = delay {
            self.due = (started + delay).max(Instant::now() + Duration::from_millis(1));
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

fn idle_level(settings: &SavedDeviceSettings, seconds: u32, brightness: u8) -> Option<u8> {
    let reached = |limit: Option<u16>| limit.is_some_and(|s| s > 0 && seconds >= u32::from(s));
    if reached(settings.inactivity_sleep_secs) {
        Some(0)
    } else if reached(settings.inactivity_dim_secs) {
        Some(brightness.min(15))
    } else {
        None
    }
}
fn idle_seconds() -> Option<u32> {
    use windows::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        GetLastInputInfo(&mut info)
            .as_bool()
            .then(|| GetTickCount().wrapping_sub(info.dwTime) / 1000)
    }
}

pub struct HardwareEngine {
    idle_levels: HashMap<String, u8>,
    temporary_game: HashMap<String, bool>,
    players: HashMap<String, Player>,
    channels: Vec<Box<dyn HidppChannel>>,
    devices: Vec<ActiveDeviceNode>,
    receivers: HashMap<usize, pairing::ReceiverState>,
    pending: Vec<DeviceEvent>,
    saved_map: HashMap<String, SavedDeviceSettings>,
    wanted_cids: Vec<u16>,
    triggers: HashMap<String, HapticTriggerConfig>,
    sampled: Option<[u8; 3]>,
    last_sample: Instant,
    cached_by_slot: HashMap<(u16, u8), DeviceSnapshot>,
}

fn ping_with_wake_retry(
    ch: &mut dyn HidppChannel,
    device_index: u8,
) -> Result<(u8, u8), HidppError> {
    match root::ping_protocol(ch, device_index, 2200) {
        Ok(proto) => Ok(proto),
        Err(HidppError::Timeout) => root::ping_protocol(ch, device_index, 2000),
        Err(other) => Err(other),
    }
}

impl HardwareEngine {
    pub fn new() -> Self {
        Self {
            idle_levels: HashMap::new(),
            temporary_game: HashMap::new(),
            players: HashMap::new(),
            channels: Vec::new(),
            devices: Vec::new(),
            receivers: HashMap::new(),
            pending: vec![],
            saved_map: HashMap::new(),
            wanted_cids: Vec::new(),
            triggers: HashMap::new(),
            sampled: None,
            last_sample: Instant::now(),
            cached_by_slot: HashMap::new(),
        }
    }

    pub fn snapshots(&self) -> Vec<DeviceSnapshot> {
        self.devices.iter().map(|d| d.snapshot.clone()).collect()
    }

    /// Discovers and hydrates all connected (and paired receiver-slot) Logitech peripherals across USB, LIGHTSPEED, Bolt, Unifying, and BLE GATT.
    pub fn refresh_all(&mut self, saved_settings: &HashMap<String, SavedDeviceSettings>) {
        self.saved_map.clone_from(saved_settings);
        self.rediscover();
    }

    fn rediscover(&mut self) {
        self.players.clear();
        self.idle_levels.clear();
        self.temporary_game.clear();
        for dev in &self.devices {
            if dev.snapshot.online || dev.snapshot.battery.is_some() {
                self.cached_by_slot.insert(
                    (dev.snapshot.product_id, dev.snapshot.device_index),
                    dev.snapshot.clone(),
                );
            }
        }
        self.undivert_all();
        self.devices.clear();
        self.receivers.clear();
        self.channels.clear();
        self.triggers.clear();
        self.sampled = None;

        // 1. Enumerate USB / Receiver / Bluetooth HOGP HID++ collections
        let hid_groups = enumerate_logitech_hidpp_groups();
        for group in &hid_groups {
            self.discover_win_hid_group(group);
        }

        // 2. Enumerate Bluetooth Low Energy Direct GATT (`00010000-0000-1000-8000-011f2000046d`) devices (e.g. MX Master 4 `0xB042`)
        let ble_devices = enumerate_logitech_ble_devices();
        for ble in &ble_devices {
            // Skip if this exact device PID is already online (either via Bluetooth HOGP or via Logi Bolt / LIGHTSPEED WPID!)
            let already_active = self.devices.iter().any(|d| {
                d.snapshot.online
                    && (d.snapshot.product_id == ble.product_id
                        || d.snapshot.wpid == Some(ble.product_id))
            });
            if !already_active {
                self.discover_ble_device(ble);
            }
        }

        // Sort: Online devices first, Mice & Keyboards before Receivers/Unknown, stable by name
        self.devices.sort_by(|a, b| {
            b.snapshot
                .online
                .cmp(&a.snapshot.online)
                .then_with(|| {
                    device_kind_rank(a.snapshot.kind).cmp(&device_kind_rank(b.snapshot.kind))
                })
                .then_with(|| a.snapshot.name.cmp(&b.snapshot.name))
        });

        // Re-apply any user-saved settings to newly discovered online devices
        let ids: Vec<String> = self
            .devices
            .iter()
            .filter(|d| d.snapshot.online)
            .map(|d| d.snapshot.id.clone())
            .collect();
        for id in ids {
            self.restore_settings(&id);
        }
        if !self.wanted_cids.is_empty() {
            for i in 0..self.devices.len() {
                self.sync_device_cids(i);
            }
        }
    }

    fn restore_settings(&mut self, id: &str) {
        if let Some(saved) = self.saved_map.remove(id) {
            self.apply_saved_settings(id, &saved);
            self.saved_map.insert(id.to_owned(), saved);
        }
    }

    fn discover_win_hid_group(&mut self, group: &DiscoveredHidGroup) {
        let cat_entry = lookup_pid(group.product_id);
        let is_receiver = cat_entry
            .map(|e| e.is_receiver)
            .unwrap_or_else(|| matches!(group.product_id, 0xC500..=0xC5FF));

        let mut ch = match WinHidChannel::open(group) {
            Ok(c) => c,
            Err(HidppError::SharingViolation(msg)) => {
                let name = cat_entry
                    .map(|e| e.name.to_string())
                    .or_else(|| group.product_string.clone())
                    .unwrap_or_else(|| format!("Logitech Device (0x{:04X})", group.product_id));
                let kind = cat_entry.map(|e| e.kind).unwrap_or(DeviceKind::Unknown);
                let transport = if is_receiver {
                    classify_receiver_transport(group.product_id)
                } else if group.usage_page == 0xFF43 && group.product_id >= 0xB000 {
                    TransportType::BluetoothHid
                } else {
                    TransportType::UsbWired
                };
                self.devices.push(ActiveDeviceNode {
                    snapshot: DeviceSnapshot {
                        id: format!("conflict:{:04x}:{}", group.product_id, group.group_key),
                        name,
                        codename: cat_entry.map(|e| e.codename.to_string()),
                        vendor_id: group.vendor_id,
                        product_id: group.product_id,
                        wpid: None,
                        serial: group.serial_string.clone(),
                        kind,
                        transport,
                        device_index: DEVICE_INDEX_DIRECT,
                        online: false,
                        sharing_conflict: Some(msg),
                        firmware_version: None,
                        protocol_version: None,
                        supported_features: Vec::new(),
                        battery: None,
                        dpi: None,
                        report_rate: None,
                        smartshift: None,
                        hires_scroll: None,
                        thumbwheel: None,
                        haptic: None,
                        lighting: None,
                        onboard_profiles: None,
                        keyboard_features: None,
                        host_switch: None,
                        controls: Vec::new(),
                        ..Default::default()
                    },
                    channel_idx: None,
                    cache: None,
                });
                return;
            }
            Err(_) => return,
        };

        if is_receiver {
            let transport = classify_receiver_transport(group.product_id);
            let is_bolt = transport == TransportType::LogiBolt;
            root::enable_receiver_notifications(&mut ch);
            let paired_slots = root::query_receiver_paired_slots(&mut ch, is_bolt);

            let candidate_slots: Vec<u8> = if !paired_slots.is_empty() {
                paired_slots.iter().map(|s| s.slot).collect()
            } else if transport == TransportType::Lightspeed {
                vec![1, 2]
            } else {
                (1..=6).collect()
            };

            let ch_idx = self.channels.len();
            if let Some(mut rx) = pairing::ReceiverState::new(group.product_id, &group.group_key) {
                rx.info.slots = paired_slots
                    .iter()
                    .filter(|m| m.slot <= rx.info.max_slots)
                    .map(|m| ReceiverSlotInfo {
                        slot: m.slot,
                        wpid: m.wpid,
                        kind: m.kind,
                        device_name: m.name.clone().unwrap_or_else(|| format!("Slot {}", m.slot)),
                        online: m.link_online.unwrap_or(false),
                        serial: None,
                        device_id: None,
                    })
                    .collect();
                self.receivers.insert(ch_idx, rx);
            }
            self.channels.push(Box::new(ch));

            let mut found_any_for_receiver = false;
            for slot in candidate_slots {
                let slot_meta = paired_slots.iter().find(|s| s.slot == slot);
                match ping_with_wake_retry(&mut *self.channels[ch_idx], slot) {
                    Ok(proto) => {
                        let node = self.hydrate_online_device(
                            ch_idx,
                            slot,
                            proto,
                            group.product_id,
                            slot_meta.and_then(|m| m.wpid),
                            slot_meta.and_then(|m| m.name.clone()),
                            slot_meta.map(|m| m.kind),
                            group.serial_string.clone(),
                            transport,
                            None,
                        );
                        self.cached_by_slot
                            .insert((group.product_id, slot), node.snapshot.clone());
                        self.devices.push(node);
                        found_any_for_receiver = true;
                    }
                    Err(HidppError::DeviceOffline | HidppError::Timeout) => {
                        if let Some(meta) = slot_meta {
                            if let Some(mut prev) =
                                self.cached_by_slot.get(&(group.product_id, slot)).cloned()
                            {
                                prev.online = false;
                                self.devices.push(ActiveDeviceNode {
                                    snapshot: prev,
                                    channel_idx: Some(ch_idx),
                                    cache: None,
                                });
                                found_any_for_receiver = true;
                                continue;
                            }
                            let wpid_cat = meta.wpid.and_then(lookup_pid);
                            let name = meta
                                .name
                                .clone()
                                .or_else(|| wpid_cat.map(|c| c.name.to_string()))
                                .or_else(|| {
                                    receiver_fallback_device_hint(group.product_id)
                                        .map(|(n, _)| n.to_string())
                                })
                                .unwrap_or_else(|| {
                                    format!(
                                        "Paired {} Device (Slot {})",
                                        transport.badge_label(),
                                        slot
                                    )
                                });
                            let kind = if meta.kind != DeviceKind::Unknown {
                                meta.kind
                            } else {
                                wpid_cat
                                    .map(|c| c.kind)
                                    .or_else(|| {
                                        receiver_fallback_device_hint(group.product_id)
                                            .map(|(_, k)| k)
                                    })
                                    .unwrap_or(DeviceKind::Unknown)
                            };
                            let id = format!(
                                "rx:{:04x}:slot{}:{:04x}",
                                group.product_id,
                                slot,
                                meta.wpid.unwrap_or(0)
                            );
                            self.devices.push(ActiveDeviceNode {
                                snapshot: DeviceSnapshot {
                                    id,
                                    name,
                                    codename: wpid_cat.map(|c| c.codename.to_string()),
                                    vendor_id: LOGITECH_VID,
                                    product_id: group.product_id,
                                    wpid: meta.wpid,
                                    serial: None,
                                    kind,
                                    transport,
                                    device_index: slot,
                                    online: false,
                                    sharing_conflict: None,
                                    firmware_version: None,
                                    protocol_version: None,
                                    supported_features: Vec::new(),
                                    battery: None,
                                    dpi: None,
                                    report_rate: None,
                                    smartshift: None,
                                    hires_scroll: None,
                                    thumbwheel: None,
                                    haptic: None,
                                    lighting: None,
                                    onboard_profiles: None,
                                    keyboard_features: None,
                                    host_switch: None,
                                    controls: Vec::new(),
                                    ..Default::default()
                                },
                                channel_idx: Some(ch_idx),
                                cache: None,
                            });
                            found_any_for_receiver = true;
                        }
                    }
                    Err(_) => {}
                }
            }

            // If a dedicated LIGHTSPEED receiver (like G305 `0xC53F` or G515 `0xC547`) is plugged in
            // and its paired mouse/keyboard is currently powered off & didn't answer `0xB5`, still show a clean sleeping card!
            if !found_any_for_receiver {
                if let Some((hint_name, hint_kind)) =
                    receiver_fallback_device_hint(group.product_id)
                {
                    self.devices.push(ActiveDeviceNode {
                        snapshot: DeviceSnapshot {
                            id: format!("rx:{:04x}:slot1:hint", group.product_id),
                            name: hint_name.to_string(),
                            codename: cat_entry.map(|c| c.codename.to_string()),
                            vendor_id: LOGITECH_VID,
                            product_id: group.product_id,
                            wpid: None,
                            serial: group.serial_string.clone(),
                            kind: hint_kind,
                            transport,
                            device_index: 1,
                            online: false,
                            sharing_conflict: None,
                            firmware_version: None,
                            protocol_version: None,
                            supported_features: Vec::new(),
                            battery: None,
                            dpi: None,
                            report_rate: None,
                            smartshift: None,
                            hires_scroll: None,
                            thumbwheel: None,
                            haptic: None,
                            lighting: None,
                            onboard_profiles: None,
                            keyboard_features: None,
                            host_switch: None,
                            controls: Vec::new(),
                            ..Default::default()
                        },
                        channel_idx: Some(ch_idx),
                        cache: None,
                    });
                }
            }
        } else {
            // Direct USB Wired or Bluetooth HOGP HID++ device
            let transport = if (0xB000..=0xBFFF).contains(&group.product_id) {
                TransportType::BluetoothHid
            } else {
                cat_entry
                    .and_then(|c| c.default_transport)
                    .unwrap_or(TransportType::UsbWired)
            };

            let probe = root::ping_protocol(&mut ch, DEVICE_INDEX_DIRECT, 260)
                .map(|p| (DEVICE_INDEX_DIRECT, p))
                .or_else(|_| root::ping_protocol(&mut ch, 0x01, 220).map(|p| (0x01, p)));

            if let Ok((dev_idx, proto)) = probe {
                let ch_idx = self.channels.len();
                self.channels.push(Box::new(ch));
                let node = self.hydrate_online_device(
                    ch_idx,
                    dev_idx,
                    proto,
                    group.product_id,
                    None,
                    group.product_string.clone(),
                    cat_entry.map(|c| c.kind),
                    group.serial_string.clone(),
                    transport,
                    None,
                );
                self.devices.push(node);
            }
        }
    }

    fn discover_ble_device(&mut self, ble: &DiscoveredBleDevice) {
        let cat_entry = lookup_pid(ble.product_id);
        let fallback_kind = cat_entry.map(|c| c.kind).unwrap_or_else(|| {
            let lower = ble.name.to_ascii_lowercase();
            if lower.contains("key")
                || lower.contains("craft")
                || lower.contains("k380")
                || lower.contains("g515")
            {
                DeviceKind::Keyboard
            } else if lower.contains("ergo") {
                DeviceKind::Trackball
            } else {
                DeviceKind::Mouse
            }
        });
        let clean_name = cat_entry
            .map(|c| c.name.to_string())
            .unwrap_or_else(|| ble.name.clone());

        if !ble.connected {
            self.devices.push(ActiveDeviceNode {
                snapshot: DeviceSnapshot {
                    id: format!("ble:{:012x}", ble.ble_address),
                    name: clean_name,
                    codename: cat_entry.map(|c| c.codename.to_string()),
                    vendor_id: ble.vendor_id,
                    product_id: ble.product_id,
                    wpid: None,
                    serial: Some(format!("{:012X}", ble.ble_address)),
                    kind: fallback_kind,
                    transport: TransportType::BluetoothLeGatt,
                    device_index: DEVICE_INDEX_DIRECT,
                    online: false,
                    sharing_conflict: None,
                    firmware_version: None,
                    protocol_version: None,
                    supported_features: Vec::new(),
                    battery: ble.fallback_battery.clone(),
                    dpi: None,
                    report_rate: None,
                    smartshift: None,
                    hires_scroll: None,
                    thumbwheel: None,
                    haptic: None,
                    lighting: None,
                    onboard_profiles: None,
                    keyboard_features: None,
                    host_switch: None,
                    controls: Vec::new(),
                    ..Default::default()
                },
                channel_idx: None,
                cache: None,
            });
            return;
        }

        match BleGattChannel::open(ble) {
            Ok(mut ble_ch) => {
                let probe = root::ping_protocol(&mut ble_ch, DEVICE_INDEX_DIRECT, 420)
                    .map(|p| (DEVICE_INDEX_DIRECT, p))
                    .or_else(|_| root::ping_protocol(&mut ble_ch, 0x01, 300).map(|p| (0x01, p)));

                let ch_idx = self.channels.len();
                self.channels.push(Box::new(ble_ch));

                if let Ok((dev_idx, proto)) = probe {
                    let mut node = self.hydrate_online_device(
                        ch_idx,
                        dev_idx,
                        proto,
                        ble.product_id,
                        None,
                        Some(clean_name),
                        Some(fallback_kind),
                        Some(format!("{:012X}", ble.ble_address)),
                        TransportType::BluetoothLeGatt,
                        ble.fallback_battery.clone(),
                    );
                    node.snapshot.id = format!("ble:{:012x}", ble.ble_address);
                    self.devices.push(node);
                } else {
                    // Connected over BLE with standard Battery Service `0x180F` even if HID++ GATT is still waking
                    self.devices.push(ActiveDeviceNode {
                        snapshot: DeviceSnapshot {
                            id: format!("ble:{:012x}", ble.ble_address),
                            name: clean_name,
                            codename: cat_entry.map(|c| c.codename.to_string()),
                            vendor_id: ble.vendor_id,
                            product_id: ble.product_id,
                            wpid: None,
                            serial: Some(format!("{:012X}", ble.ble_address)),
                            kind: fallback_kind,
                            transport: TransportType::BluetoothLeGatt,
                            device_index: DEVICE_INDEX_DIRECT,
                            online: true,
                            sharing_conflict: None,
                            firmware_version: None,
                            protocol_version: None,
                            supported_features: Vec::new(),
                            battery: ble.fallback_battery.clone(),
                            dpi: None,
                            report_rate: None,
                            smartshift: None,
                            hires_scroll: None,
                            thumbwheel: None,
                            haptic: None,
                            lighting: None,
                            onboard_profiles: None,
                            keyboard_features: None,
                            host_switch: None,
                            controls: Vec::new(),
                            ..Default::default()
                        },
                        channel_idx: Some(ch_idx),
                        cache: None,
                    });
                }
            }
            Err(_) => {
                // Still show BLE connected device with standard GATT battery if GATT HID++ open failed
                self.devices.push(ActiveDeviceNode {
                    snapshot: DeviceSnapshot {
                        id: format!("ble:{:012x}", ble.ble_address),
                        name: clean_name,
                        codename: cat_entry.map(|c| c.codename.to_string()),
                        vendor_id: ble.vendor_id,
                        product_id: ble.product_id,
                        wpid: None,
                        serial: Some(format!("{:012X}", ble.ble_address)),
                        kind: fallback_kind,
                        transport: TransportType::BluetoothLeGatt,
                        device_index: DEVICE_INDEX_DIRECT,
                        online: ble.connected,
                        sharing_conflict: None,
                        firmware_version: None,
                        protocol_version: None,
                        supported_features: Vec::new(),
                        battery: ble.fallback_battery.clone(),
                        dpi: None,
                        report_rate: None,
                        smartshift: None,
                        hires_scroll: None,
                        thumbwheel: None,
                        haptic: None,
                        lighting: None,
                        onboard_profiles: None,
                        keyboard_features: None,
                        host_switch: None,
                        controls: Vec::new(),
                        ..Default::default()
                    },
                    channel_idx: None,
                    cache: None,
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn hydrate_online_device(
        &mut self,
        ch_idx: usize,
        device_index: u8,
        protocol: (u8, u8),
        product_id: u16,
        wpid: Option<u16>,
        fallback_name: Option<String>,
        fallback_kind: Option<DeviceKind>,
        fallback_serial: Option<String>,
        transport: TransportType,
        fallback_battery: Option<crate::types::BatteryInfo>,
    ) -> ActiveDeviceNode {
        let mut cache = FeatureCache::new(device_index, protocol);
        let ch = &mut *self.channels[ch_idx];

        if protocol.0 >= 2 {
            root::populate_feature_set(ch, &mut cache);
        }

        let (hidpp_name, hidpp_kind) = root::query_device_name_and_kind(ch, &mut cache);
        let (fw_ver, unit_serial) = root::query_firmware_and_serial(ch, &mut cache);

        let effective_pid = wpid.unwrap_or(product_id);
        let cat = lookup_pid(effective_pid).or_else(|| lookup_pid(product_id));

        let name = hidpp_name
            .or_else(|| cat.filter(|c| !c.is_receiver).map(|c| c.name.to_string()))
            .or(fallback_name)
            .or_else(|| receiver_fallback_device_hint(product_id).map(|(n, _)| n.to_string()))
            .unwrap_or_else(|| format!("Logitech Peripheral (0x{effective_pid:04X})"));

        let kind = hidpp_kind
            .filter(|&k| k != DeviceKind::Unknown)
            .or_else(|| cat.filter(|c| !c.is_receiver).map(|c| c.kind))
            .or(fallback_kind.filter(|&k| k != DeviceKind::Unknown && k != DeviceKind::Receiver))
            .or_else(|| receiver_fallback_device_hint(product_id).map(|(_, k)| k))
            .unwrap_or(DeviceKind::Mouse);

        let serial = unit_serial.or(fallback_serial);
        let id = if let Some(ref s) = serial {
            format!(
                "{}:{:04x}:{}",
                transport
                    .badge_label()
                    .to_ascii_lowercase()
                    .replace(' ', "_"),
                effective_pid,
                s
            )
        } else {
            format!(
                "{}:{:04x}:slot{}",
                transport
                    .badge_label()
                    .to_ascii_lowercase()
                    .replace(' ', "_"),
                product_id,
                device_index
            )
        };

        let battery = battery::query_battery(ch, &mut cache).or(fallback_battery);
        let dpi = mouse::query_dpi(ch, &mut cache);
        let report_rate = mouse::query_report_rate(ch, &mut cache);
        let smartshift = mouse::query_smartshift(ch, &mut cache);
        let hires_scroll = mouse::query_hires_scroll(ch, &mut cache);
        let thumbwheel = mouse::query_thumbwheel(ch, &mut cache);
        let haptic = haptic::query_haptic(ch, &mut cache);
        let lighting = keyboard::query_lighting(ch, &mut cache);
        let onboard_profiles = keyboard::query_onboard_profiles(ch, &mut cache);
        let keyboard_features = keyboard::query_keyboard_features(ch, &mut cache);
        let host_switch = reprog::query_host_switch(ch, &mut cache);
        let controls = reprog::query_reprog_controls(ch, &mut cache, |cid| {
            let label = lookup_cid_name(cid);
            if label == "Custom HID++ Control" {
                format!("Control 0x{cid:04X}")
            } else {
                label.to_string()
            }
        });

        let sensor = mouse::query_sensor(ch, &mut cache);
        let dpi_profile = dpi
            .as_ref()
            .map(|st| DpiProfile::from_presets(&st.presets, Some(st.current_dpi)));
        let per_key_lighting = keyboard::key_map(ch, &mut cache);
        let disabled_keys = keyboard::disabled_keys(ch, &mut cache);
        let silhouette = Some(crate::catalog::silhouette(kind, &name, &controls));
        let supported_features = cache.all_sorted();

        ActiveDeviceNode {
            snapshot: DeviceSnapshot {
                id,
                name,
                codename: cat
                    .filter(|c| !c.is_receiver)
                    .map(|c| c.codename.to_string()),
                vendor_id: LOGITECH_VID,
                product_id,
                wpid,
                serial,
                kind,
                transport,
                device_index,
                online: true,
                sharing_conflict: None,
                firmware_version: fw_ver,
                protocol_version: Some(protocol),
                supported_features,
                battery,
                dpi,
                report_rate,
                smartshift,
                hires_scroll,
                thumbwheel,
                haptic,
                lighting,
                onboard_profiles,
                keyboard_features,
                host_switch,
                controls,
                sensor,
                dpi_profile,
                per_key_lighting,
                disabled_keys,
                silhouette,
                onboard_memory: None,
            },
            channel_idx: Some(ch_idx),
            cache: Some(cache),
        }
    }

    pub fn apply_saved_settings(&mut self, device_id: &str, saved: &SavedDeviceSettings) {
        // Restore silently, including when reapplying a single device after wake.
        self.triggers.remove(device_id);
        let id = device_id.to_string();
        if let Some(profile) = saved.effective_dpi_profile() {
            let _ = self.handle_command(HardwareCommand::SetDpiProfile {
                device_id: id.clone(),
                profile,
            });
        } else if let Some(dpi) = saved.dpi {
            let _ = self.handle_command(HardwareCommand::SetDpi {
                device_id: id.clone(),
                dpi,
            });
        }
        if saved.sensor != SensorSettings::default() {
            let _ = self.handle_command(HardwareCommand::SetSensorSettings {
                device_id: id.clone(),
                settings: saved.sensor.clone(),
            });
        }
        if !saved.onboard_slots.is_empty() {
            if let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == id) {
                let mut slots = saved.onboard_slots.clone();
                for slot in &mut slots {
                    slot.hardware_writable = false
                }
                dev.snapshot.onboard_memory = Some(OnboardMemoryState {
                    host_mode: true,
                    active_slot: 1,
                    slots,
                });
            }
        }
        if let Some(mode) = saved.power_mode {
            let _ = self.handle_command(HardwareCommand::SetPowerMode {
                device_id: id.clone(),
                mode,
            });
        } else if let Some(hz) = saved.report_rate_hz {
            let _ = self.handle_command(HardwareCommand::SetReportRate {
                device_id: device_id.to_string(),
                hz,
            });
        }
        if let (Some(mode), Some(auto), Some(thresh)) = (
            saved.smartshift_mode,
            saved.smartshift_auto,
            saved.smartshift_threshold,
        ) {
            let _ = self.handle_command(HardwareCommand::SetSmartShift {
                device_id: device_id.to_string(),
                mode,
                auto_disengage: auto,
                threshold: thresh,
            });
        }
        if saved.hires_scroll.is_some() || saved.invert_vertical_scroll.is_some() {
            let cur = self
                .devices
                .iter()
                .find(|d| d.snapshot.id == device_id)
                .and_then(|d| d.snapshot.hires_scroll.clone());
            if let Some(c) = cur {
                let _ = self.handle_command(HardwareCommand::SetHiResScroll {
                    device_id: device_id.to_string(),
                    hires_enabled: saved.hires_scroll.unwrap_or(c.hires_enabled),
                    inverted: saved.invert_vertical_scroll.unwrap_or(c.inverted),
                });
            }
        }
        if let Some(inv_tw) = saved.invert_thumbwheel {
            let div = self
                .devices
                .iter()
                .find(|d| d.snapshot.id == device_id)
                .and_then(|d| d.snapshot.thumbwheel.as_ref())
                .map(|t| t.diverted)
                .unwrap_or(false);
            let _ = self.handle_command(HardwareCommand::SetThumbwheel {
                device_id: device_id.to_string(),
                inverted: inv_tw,
                diverted: div,
            });
        }
        if let (Some(en), Some(lvl)) = (saved.haptic_enabled, saved.haptic_level) {
            let _ = self.handle_command(HardwareCommand::SetHaptic {
                device_id: device_id.to_string(),
                enabled: en,
                level: lvl,
            });
        }
        if let Some(command) = saved.lighting_command(device_id) {
            let _ = self.handle_command(command);
        } else if saved.lighting_effect == Some(RgbEffectKind::PerKey) {
            // Older profiles can store the key map without a base colour.
            let _ = self.handle_command(HardwareCommand::SetPerKeyLighting {
                device_id: id.clone(),
                colors: saved.per_key_colors.clone(),
                base_rgb: [0; 3],
                brightness: saved.lighting_brightness.unwrap_or(100),
            });
        }
        if let Some(fn_inv) = saved.fn_inverted {
            let _ = self.handle_command(HardwareCommand::SetFnInversion {
                device_id: device_id.to_string(),
                inverted: fn_inv,
            });
        }
        if let Some(keys) = saved
            .game_mode_disabled_keys
            .as_ref()
            .filter(|k| !k.is_empty() && saved.game_mode != Some(false))
        {
            let _ = self.handle_command(HardwareCommand::SetGameModeDisabledKeys {
                device_id: id.clone(),
                keys: keys.clone(),
            });
        } else if let Some(enabled) = saved.game_mode {
            let _ = self.handle_command(HardwareCommand::SetGameMode {
                device_id: id.clone(),
                enabled,
            });
        }
        self.triggers.insert(id, saved.haptic_triggers.clone());
    }

    /// Configures runtime HID++ `0x1B04` diversion on gesture / haptic / custom CIDs so hardware special buttons emit events.
    pub fn sync_diverted_cids(&mut self, wanted_cids: &[u16]) {
        self.wanted_cids.clear();
        self.wanted_cids.extend_from_slice(wanted_cids);
        for i in 0..self.devices.len() {
            self.sync_device_cids(i);
        }
    }

    fn sync_device_cids(&mut self, i: usize) {
        let dev = &mut self.devices[i];
        let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
            return;
        };
        let ch = &mut *self.channels[ch_idx];
        for ctrl in &mut dev.snapshot.controls {
            if !ctrl.divertable || ctrl.cid == 0x0050 || ctrl.cid == 0x0051 {
                continue;
            }
            let should_divert = self.wanted_cids.contains(&ctrl.cid);
            if ctrl.diverted != should_divert
                && reprog::set_control_divert(
                    ch,
                    cache,
                    ctrl.cid,
                    should_divert,
                    ctrl.raw_xy_capable,
                )
                .is_ok()
            {
                ctrl.diverted = should_divert;
            }
        }
    }

    pub fn any_diverted(&self) -> bool {
        self.devices.iter().any(|d| {
            d.snapshot.online
                && (d.snapshot.thumbwheel.as_ref().is_some_and(|t| t.diverted)
                    || d.snapshot.controls.iter().any(|c| c.diverted))
        })
    }

    pub fn undivert_all(&mut self) {
        for dev in &mut self.devices {
            let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                continue;
            };
            let ch = &mut *self.channels[ch_idx];
            if let Some(wheel) = &mut dev.snapshot.thumbwheel {
                if wheel.diverted && mouse::set_thumbwheel(ch, cache, wheel.inverted, false).is_ok()
                {
                    wheel.diverted = false;
                }
            }
            for ctrl in &mut dev.snapshot.controls {
                if ctrl.diverted {
                    let _ =
                        reprog::set_control_divert(ch, cache, ctrl.cid, false, ctrl.raw_xy_capable);
                    ctrl.diverted = false;
                }
            }
        }
    }

    fn try_wake_slot(&mut self, idx: usize, ch_idx: usize) -> bool {
        let snap = &self.devices[idx].snapshot;
        let slot = snap.device_index;
        let Ok(proto) = ping_with_wake_retry(&mut *self.channels[ch_idx], slot) else {
            return false;
        };
        let hydrated = self.hydrate_online_device(
            ch_idx,
            slot,
            proto,
            snap.product_id,
            snap.wpid,
            Some(snap.name.clone()),
            Some(snap.kind),
            snap.serial.clone(),
            snap.transport,
            snap.battery.clone(),
        );
        self.devices[idx] = hydrated;
        self.restore_woken_device(idx);
        true
    }

    fn restore_woken_device(&mut self, idx: usize) {
        // Look up the resolved identity, never a sleeping receiver placeholder.
        let id = self.devices[idx].snapshot.id.clone();
        self.restore_settings(&id);
        self.sync_device_cids(idx);
        let snap = &self.devices[idx].snapshot;
        self.cached_by_slot
            .insert((snap.product_id, snap.device_index), snap.clone());
    }

    /// Retry sleeping slots at the battery interval in case a link report was lost.
    pub fn poll_batteries(&mut self) -> Vec<DeviceEvent> {
        let mut events = Vec::new();
        let mut any_changed = false;

        for idx in 0..self.devices.len() {
            if self.devices[idx].cache.is_none() {
                if let Some(ch_idx) = self.devices[idx].channel_idx {
                    any_changed |= self.try_wake_slot(idx, ch_idx);
                }
                continue;
            }
            let (Some(ch_idx), Some(cache)) = (
                self.devices[idx].channel_idx,
                self.devices[idx].cache.as_mut(),
            ) else {
                continue;
            };
            let ch = &mut *self.channels[ch_idx];
            if let Some(new_bat) = battery::query_battery(ch, cache) {
                if self.devices[idx].snapshot.battery.as_ref() != Some(&new_bat) {
                    self.devices[idx].snapshot.battery = Some(new_bat.clone());
                    any_changed = true;
                    events.push(DeviceEvent::BatteryChanged {
                        device_id: self.devices[idx].snapshot.id.clone(),
                        device_name: self.devices[idx].snapshot.name.clone(),
                        battery: new_bat,
                    });
                }
            }
        }

        if any_changed {
            events.push(DeviceEvent::SnapshotsUpdated(self.snapshots()));
        }
        events
    }

    /// Drains asynchronous HID++ notifications (`sw_id == 0`) from all open channels without blocking.
    pub fn drain_async_events(&mut self) -> Vec<DeviceEvent> {
        let mut events = std::mem::take(&mut self.pending);
        if !self.idle_levels.is_empty()
            || self
                .saved_map
                .values()
                .any(|s| s.inactivity_dim_secs.is_some() || s.inactivity_sleep_secs.is_some())
        {
            if let Some(seconds) = idle_seconds() {
                self.apply_idle(seconds)
            }
        }
        self.sample();
        self.players.retain(|id, player| {
            let Some(d) = self
                .devices
                .iter_mut()
                .find(|d| d.snapshot.id == *id && d.snapshot.online)
            else {
                return false;
            };
            if self.idle_levels.get(id) == Some(&0) {
                player.due = Instant::now() + Duration::from_millis(100);
                return true;
            }
            if player.due > Instant::now() {
                return true;
            }
            let Some(i) = d.channel_idx else { return false };
            let original = d.snapshot.lighting.as_ref().map(|l| l.brightness);
            let result = player.tick(d, &mut *self.channels[i]);
            if let (Some(level), Some(light)) = (original, &mut d.snapshot.lighting) {
                light.brightness = level;
            }
            match result {
                Ok(keep) => keep,
                Err(e) => {
                    events.push(DeviceEvent::StatusBanner(e.to_string()));
                    false
                }
            }
        });
        for (i, r) in &mut self.receivers {
            if r.deadline.is_some_and(|t| t <= Instant::now()) {
                let _ = r.command(
                    &mut *self.channels[*i],
                    &HardwareCommand::CancelPairing {
                        receiver_id: r.info.receiver_id.clone(),
                    },
                );
                r.deadline = None;
                r.info.pairing_status = PairingStatus::Failed("Pairing timed out".into());
                events.push(r.event());
            }
        }
        let mut snapshots_dirty = false;

        for ch_idx in 0..self.channels.len() {
            let packets = self.channels[ch_idx].drain_notifications();
            for pkt in packets {
                if let Some(r) = self.receivers.get_mut(&ch_idx) {
                    if r.notify(&mut *self.channels[ch_idx], &pkt) {
                        events.push(r.event());
                        events.push(self.receiver_event());
                    }
                }
                self.process_notification_packet(ch_idx, &pkt, &mut events, &mut snapshots_dirty);
            }
        }

        if snapshots_dirty {
            events.push(DeviceEvent::SnapshotsUpdated(self.snapshots()));
        }
        events
    }

    fn process_notification_packet(
        &mut self,
        ch_idx: usize,
        pkt: &HidppPacket,
        events: &mut Vec<DeviceEvent>,
        snapshots_dirty: &mut bool,
    ) {
        // HID++ 1.0 wireless receiver connect/disconnect broadcast (`sub_id == 0x41` or `0x42`)
        if (pkt.sub_id == 0x41 || pkt.sub_id == 0x42) && !pkt.payload.is_empty() {
            let link_sleep = (pkt.payload[0] & 0x40) != 0;
            if let Some(dev_pos) = self.devices.iter().position(|d| {
                d.channel_idx == Some(ch_idx) && d.snapshot.device_index == pkt.device_index
            }) {
                let new_online = !link_sleep;
                if new_online && self.devices[dev_pos].cache.is_none() {
                    *snapshots_dirty |= self.try_wake_slot(dev_pos, ch_idx);
                    return;
                }
                if self.devices[dev_pos].snapshot.online != new_online {
                    self.devices[dev_pos].snapshot.online = new_online;
                    if !new_online {
                        self.devices[dev_pos].cache = None;
                    }
                    *snapshots_dirty = true;
                }
            }
            return;
        }

        let Some(dev) = self.devices.iter_mut().find(|d| {
            d.channel_idx == Some(ch_idx)
                && (d.snapshot.device_index == pkt.device_index
                    || d.snapshot.device_index == DEVICE_INDEX_DIRECT)
        }) else {
            return;
        };

        let Some(cache) = dev.cache.as_ref() else {
            return;
        };
        let Some(feature_id) = cache.get_feature_id(pkt.sub_id) else {
            return;
        };

        match feature_id {
            reprog::FEAT_CHANGE_HOST if pkt.function_id() == 0 => {
                if let (Some(hs), Some(&host_index)) =
                    (&mut dev.snapshot.host_switch, pkt.payload.first())
                {
                    if host_index < hs.num_hosts && hs.current_host != host_index {
                        hs.current_host = host_index;
                        events.push(DeviceEvent::HostSwitched {
                            device_id: dev.snapshot.id.clone(),
                            host_index,
                        });
                        *snapshots_dirty = true;
                    }
                }
            }
            battery::FEAT_UNIFIED_BATTERY
            | battery::FEAT_BATTERY_STATUS
            | battery::FEAT_BATTERY_VOLTAGE
            | battery::FEAT_ADC_MEASUREMENT => {
                if let Some(bat) = battery::decode_battery_notification(feature_id, &pkt.payload) {
                    if dev.snapshot.battery.as_ref() != Some(&bat) {
                        dev.snapshot.battery = Some(bat.clone());
                        *snapshots_dirty = true;
                        events.push(DeviceEvent::BatteryChanged {
                            device_id: dev.snapshot.id.clone(),
                            device_name: dev.snapshot.name.clone(),
                            battery: bat,
                        });
                    }
                }
            }
            reprog::FEAT_REPROG_CONTROLS_V4 => {
                if let Some((cids_opt, xy_opt)) =
                    reprog::decode_reprog_notification(pkt.function_id(), &pkt.payload)
                {
                    events.push(DeviceEvent::DivertedControlEvent {
                        device_id: dev.snapshot.id.clone(),
                        pressed_cids: cids_opt.unwrap_or_default(),
                        raw_xy: xy_opt,
                    });
                }
            }
            mouse::FEAT_THUMBWHEEL if pkt.function_id() == 0x00 && pkt.payload.len() >= 2 => {
                let rot = i16::from_be_bytes([pkt.payload[0], pkt.payload[1]]);
                if rot != 0 {
                    events.push(DeviceEvent::ThumbwheelEvent {
                        device_id: dev.snapshot.id.clone(),
                        rotation: rot,
                    });
                }
            }
            _ => {}
        }
    }

    // This is a temporary hardware override. Never persist it into the snapshot.
    fn apply_idle(&mut self, seconds: u32) {
        for d in &mut self.devices {
            if !d.snapshot.online || !d.snapshot.is_keyboard() {
                continue;
            }
            let id = &d.snapshot.id;
            let (Some(light), Some(cache), Some(i)) =
                (&d.snapshot.lighting, &mut d.cache, d.channel_idx)
            else {
                continue;
            };
            let saved = self.saved_map.get(id);
            let target = saved.and_then(|s| idle_level(s, seconds, light.brightness));
            if self.idle_levels.get(id).copied() == target {
                continue;
            }
            let brightness = target.unwrap_or(light.brightness);
            let ch = &mut *self.channels[i];
            let result = if brightness == 0 {
                keyboard::set_lighting(ch, cache, RgbEffectKind::Off, [0; 3], 0, 5).map(|_| ())
            } else if let Some(player) = self.players.get_mut(id) {
                player.previous.clear();
                player.last_base = None;
                player.brightness = brightness;
                player.due = Instant::now();
                Ok(())
            } else if light.effect == RgbEffectKind::ScreenSampler {
                self.sampled = None;
                self.last_sample = Instant::now() - Duration::from_secs(1);
                Ok(())
            } else {
                let last_frame = saved
                    .filter(|_| light.effect == RgbEffectKind::CustomAnimation)
                    .and_then(|s| s.custom_animation.frames.last());
                let base = last_frame.map_or(light.rgb, |frame| frame.base_rgb);
                let per_key = d.snapshot.per_key_lighting.as_ref();
                let colors = last_frame.map(|frame| &frame.keys).or_else(|| {
                    per_key?
                        .colors
                        .as_ref()
                        .filter(|_| light.effect == RgbEffectKind::PerKey)
                });
                if let (Some(keys), Some(colors)) = (per_key, colors) {
                    keyboard::paint(ch, cache, &keys.supported_keys, colors, base, brightness)
                        .map(|_| ())
                } else {
                    keyboard::set_lighting(ch, cache, light.effect, base, brightness, light.speed)
                        .map(|_| ())
                }
            };
            if result.is_ok() {
                if let Some(level) = target {
                    self.idle_levels.insert(id.clone(), level);
                } else {
                    self.idle_levels.remove(id);
                }
            }
        }
    }
    // Keep temporary profile/fullscreen state out of persisted snapshots.
    fn game_override(&mut self, profile: Option<bool>, fullscreen: bool) {
        for d in &mut self.devices {
            let id = &d.snapshot.id;
            if !d.snapshot.online || !d.snapshot.is_keyboard() || d.snapshot.disabled_keys.is_none()
            {
                continue;
            }
            let settings = self.saved_map.get(id);
            let base = d
                .snapshot
                .keyboard_features
                .as_ref()
                .and_then(|f| f.game_mode_enabled)
                .or_else(|| settings?.game_mode)
                .unwrap_or(false);
            let active = profile.unwrap_or_else(|| {
                base || fullscreen && settings.is_some_and(|s| s.game_mode_auto_fullscreen)
            });
            if active == self.temporary_game.get(id).copied().unwrap_or(base) {
                continue;
            }
            let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                continue;
            };
            let selection = settings
                .and_then(|s| s.game_mode_disabled_keys.as_deref())
                .filter(|k| !k.is_empty())
                .or_else(|| {
                    d.snapshot
                        .disabled_keys
                        .as_ref()
                        .map(|k| k.disabled.as_slice())
                        .filter(|k| !k.is_empty())
                });
            let ch = &mut *self.channels[i];
            let result = match (active, selection) {
                (true, Some(keys)) => keyboard::replace_keys(ch, cache, keys).map(|_| ()),
                _ => keyboard::set_game_mode(ch, cache, active),
            };
            if let Err(e) = result {
                self.pending.push(DeviceEvent::StatusBanner(e.to_string()));
            }
            // Retry only on a new transition, never on each hardware poll.
            if active == base {
                self.temporary_game.remove(id);
            } else {
                self.temporary_game.insert(id.clone(), active);
            }
        }
    }
    fn pulse(&mut self, id: &str, event: HapticEvent) {
        if self
            .devices
            .iter()
            .find(|d| d.snapshot.online && d.snapshot.haptic.as_ref().is_some_and(|h| h.supported))
            .is_some_and(|d| {
                let threshold = self
                    .saved_map
                    .get(&d.snapshot.id)
                    .map_or(0, |s| s.haptic_battery_saver_pct);
                threshold > 0
                    && d.snapshot
                        .battery
                        .as_ref()
                        .is_some_and(|b| b.percentage <= threshold)
            })
        {
            return;
        }
        if let Some(waveform) = self.triggers.get(id).and_then(|t| t.waveform_for(event)) {
            let _ = self.handle_command(HardwareCommand::PlayHapticWaveform {
                device_id: None,
                waveform,
            });
        }
    }
    fn sampling(&self) -> bool {
        self.devices.iter().any(|d| {
            d.snapshot.online
                && d.snapshot
                    .lighting
                    .as_ref()
                    .is_some_and(|l| l.effect == RgbEffectKind::ScreenSampler)
        })
    }
    fn sample(&mut self) {
        if self.last_sample.elapsed() < Duration::from_millis(500) || !self.sampling() {
            return;
        }
        self.last_sample = Instant::now();
        let Some(rgb) = keyboard::screen_color() else {
            return;
        };
        if self.sampled == Some(rgb) {
            return;
        }
        self.sampled = Some(rgb);
        for d in &mut self.devices {
            if let (true, Some(l), Some(i), Some(cache)) = (
                d.snapshot.online,
                &d.snapshot.lighting,
                d.channel_idx,
                &mut d.cache,
            ) {
                let level = self
                    .idle_levels
                    .get(&d.snapshot.id)
                    .copied()
                    .unwrap_or(l.brightness);
                if l.effect == RgbEffectKind::ScreenSampler
                    && level > 0
                    && keyboard::set_lighting(
                        &mut *self.channels[i],
                        cache,
                        RgbEffectKind::Static,
                        rgb,
                        level,
                        l.speed,
                    )
                    .is_err()
                {
                    self.sampled = None;
                }
            }
        }
    }
    fn receiver_event(&self) -> DeviceEvent {
        DeviceEvent::ReceiversUpdated(self.receiver_info())
    }

    fn receiver_info(&self) -> Vec<ReceiverInfo> {
        let mut all = Vec::new();
        for (i, r) in &self.receivers {
            let mut rx = r.info.clone();
            for slot in &mut rx.slots {
                if let Some(d) = self.devices.iter().find(|d| {
                    d.channel_idx == Some(*i)
                        && d.snapshot.device_index == slot.slot
                        && d.snapshot.wpid == slot.wpid
                }) {
                    slot.online = d.snapshot.online;
                    slot.device_name = d.snapshot.name.clone();
                    slot.serial = d.snapshot.serial.clone();
                    slot.device_id = Some(d.snapshot.id.clone());
                }
            }
            all.push(rx)
        }
        all.sort_by(|a, b| a.receiver_id.cmp(&b.receiver_id));
        all
    }

    fn play(&mut self, id: String, playback: Playback, brightness: u8) -> Result<bool, HidppError> {
        self.idle_levels.remove(&id);
        self.players.remove(&id);
        let d = self
            .devices
            .iter_mut()
            .find(|d| d.snapshot.id == id && d.snapshot.online)
            .ok_or(HidppError::DeviceOffline)?;
        let i = d.channel_idx.ok_or(HidppError::DeviceOffline)?;
        let mut player = Player {
            playback,
            due: Instant::now(),
            brightness: brightness.min(100),
            last_base: None,
            previous: Vec::new(),
            changed: Vec::new(),
        };
        if player.tick(d, &mut *self.channels[i])? {
            self.players.insert(id, player);
        }
        Ok(true)
    }
    pub fn handle_command(&mut self, cmd: HardwareCommand) -> Result<bool, HidppError> {
        // Presets and synchronized lighting use the generic effect command.
        if let HardwareCommand::SetLighting {
            device_id,
            effect,
            brightness,
            ..
        } = &cmd
        {
            let saved = self.saved_map.get(device_id);
            match effect {
                RgbEffectKind::AudioVisualizer => {
                    return self.handle_command(HardwareCommand::SetAudioVisualizer {
                        device_id: device_id.clone(),
                        config: saved
                            .map(|s| s.audio_visualizer.clone())
                            .unwrap_or_default(),
                        brightness: *brightness,
                    })
                }
                RgbEffectKind::CustomAnimation => {
                    return self.handle_command(HardwareCommand::SetCustomAnimation {
                        device_id: device_id.clone(),
                        animation: saved
                            .map(|s| s.custom_animation.clone())
                            .unwrap_or_default(),
                        brightness: *brightness,
                    })
                }
                _ => {}
            }
        }
        match &cmd {
            HardwareCommand::SetLighting { device_id, .. }
            | HardwareCommand::SetPerKeyLighting { device_id, .. }
            | HardwareCommand::SetOnboardMode {
                device_id,
                mode: OnboardMode::OnboardMemory,
                ..
            } => {
                self.idle_levels.remove(device_id);
                self.players.remove(device_id);
            }
            _ => {}
        }
        match cmd {
            HardwareCommand::SetDpi { device_id, dpi } => {
                let mut profile = self
                    .devices
                    .iter()
                    .find(|d| d.snapshot.id == device_id)
                    .and_then(|d| d.snapshot.dpi_profile.clone())
                    .ok_or(HidppError::FeatureNotSupported(0x2201))?;
                if let Some(i) = profile.stages.iter().position(|s| s.dpi_x == dpi) {
                    profile.active_stage = i
                } else if let Some(stage) = profile.stages.get_mut(profile.active_stage) {
                    stage.dpi_x = dpi;
                }
                self.handle_command(HardwareCommand::SetDpiProfile { device_id, profile })
            }
            HardwareCommand::SetDpiPresets {
                device_id,
                presets,
                active_stage,
            } => {
                let mut profile = DpiProfile::from_presets(&presets, None);
                profile.active_stage = active_stage;
                self.handle_command(HardwareCommand::SetDpiProfile { device_id, profile })
            }
            HardwareCommand::CycleDpiStage { device_id } => {
                self.handle_command(HardwareCommand::StepDpiStage {
                    device_id,
                    delta: 1,
                })
            }
            HardwareCommand::SetDpiProfile {
                device_id,
                mut profile,
            } => {
                let d = self
                    .devices
                    .iter_mut()
                    .find(|d| d.snapshot.id == device_id)
                    .ok_or(HidppError::DeviceOffline)?;
                let st = d
                    .snapshot
                    .dpi
                    .as_mut()
                    .ok_or(HidppError::FeatureNotSupported(0x2201))?;
                profile.normalize();
                let clamp = |v: u16| {
                    let step = st.step_dpi.max(1);
                    st.min_dpi + (v.clamp(st.min_dpi, st.max_dpi) - st.min_dpi) / step * step
                };
                for stage in &mut profile.stages {
                    stage.dpi_x = clamp(stage.dpi_x);
                    stage.dpi_y = stage.dpi_y.map(clamp);
                }
                let Some(stage) = profile.active() else {
                    return Ok(false);
                };
                let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_stage(&mut *self.channels[i], cache, stage)?;
                st.current_dpi = stage.dpi_x;
                st.active_stage = profile.active_stage;
                st.presets = profile.presets();
                d.snapshot.dpi_profile = Some(profile);
                self.pulse(&device_id, HapticEvent::DpiChange);
                Ok(true)
            }
            HardwareCommand::StepDpiStage { ref device_id, .. }
            | HardwareCommand::SetDpiShift { ref device_id, .. } => {
                let Some(d) = self.devices.iter_mut().find(|d| {
                    d.snapshot.online
                        && d.snapshot.dpi_profile.is_some()
                        && device_id.as_ref().is_none_or(|id| id == &d.snapshot.id)
                }) else {
                    return Ok(false);
                };
                let mut profile = d.snapshot.dpi_profile.clone().unwrap();
                if profile.stages.is_empty() {
                    return Ok(false);
                }
                if let HardwareCommand::StepDpiStage { delta, .. } = cmd {
                    profile.active_stage = (profile.active_stage as isize + delta as isize)
                        .rem_euclid(profile.stages.len() as isize)
                        as usize;
                    let device_id = d.snapshot.id.clone();
                    return self
                        .handle_command(HardwareCommand::SetDpiProfile { device_id, profile });
                }
                let Some(shift) = profile.shift_stage else {
                    return Ok(false);
                };
                let stage = if matches!(cmd, HardwareCommand::SetDpiShift { held: true, .. }) {
                    shift
                } else {
                    profile.active_stage
                };
                let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_stage(&mut *self.channels[i], cache, &profile.stages[stage])?;
                Ok(false)
            }
            HardwareCommand::SetSensorSettings {
                device_id,
                settings,
            } => {
                let d = self
                    .devices
                    .iter_mut()
                    .find(|d| d.snapshot.id == device_id)
                    .ok_or(HidppError::DeviceOffline)?;
                let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_sensor(&mut *self.channels[i], cache, &settings)?;
                d.snapshot.sensor = mouse::query_sensor(&mut *self.channels[i], cache);
                Ok(true)
            }
            HardwareCommand::SetReportRate { device_id, hz } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_report_rate(&mut *self.channels[ch_idx], cache, hz)?;
                if let Some(rr) = &mut dev.snapshot.report_rate {
                    rr.current_hz = hz;
                }
                Ok(true)
            }
            HardwareCommand::SetSmartShift {
                device_id,
                mode,
                auto_disengage,
                threshold,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_smartshift(
                    &mut *self.channels[ch_idx],
                    cache,
                    mode,
                    auto_disengage,
                    threshold,
                )?;
                if let Some(ss) = &mut dev.snapshot.smartshift {
                    ss.wheel_mode = mode;
                    ss.auto_disengage = auto_disengage;
                    ss.threshold = threshold.clamp(1, 50);
                }
                self.pulse(&device_id, HapticEvent::SmartShiftToggle);
                Ok(true)
            }
            HardwareCommand::ToggleSmartShiftMode { device_id } => {
                let target = device_id.or_else(|| {
                    self.devices
                        .iter()
                        .find(|d| d.snapshot.online && d.snapshot.smartshift.is_some())
                        .map(|d| d.snapshot.id.clone())
                });
                let Some(id) = target else {
                    return Ok(false);
                };
                let next = self
                    .devices
                    .iter()
                    .find(|d| d.snapshot.id == id)
                    .and_then(|d| d.snapshot.smartshift.as_ref())
                    .map(|ss| {
                        let new_mode = match ss.wheel_mode {
                            WheelMode::Ratchet => WheelMode::FreeSpin,
                            WheelMode::FreeSpin => WheelMode::Ratchet,
                        };
                        (new_mode, ss.auto_disengage, ss.threshold)
                    });
                if let Some((mode, auto, thresh)) = next {
                    return self.handle_command(HardwareCommand::SetSmartShift {
                        device_id: id,
                        mode,
                        auto_disengage: auto,
                        threshold: thresh,
                    });
                }
                Ok(false)
            }
            HardwareCommand::SetHiResScroll {
                device_id,
                hires_enabled,
                inverted,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_hires_scroll(
                    &mut *self.channels[ch_idx],
                    cache,
                    hires_enabled,
                    inverted,
                )?;
                if let Some(hr) = &mut dev.snapshot.hires_scroll {
                    hr.hires_enabled = hires_enabled;
                    hr.inverted = inverted;
                }
                Ok(true)
            }
            HardwareCommand::SetThumbwheel {
                device_id,
                inverted,
                diverted,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                mouse::set_thumbwheel(&mut *self.channels[ch_idx], cache, inverted, diverted)?;
                if let Some(tw) = &mut dev.snapshot.thumbwheel {
                    tw.inverted = inverted;
                    tw.diverted = diverted;
                }
                Ok(true)
            }
            HardwareCommand::SetHaptic {
                device_id,
                enabled,
                level,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                haptic::set_haptic_level(&mut *self.channels[ch_idx], cache, enabled, level)?;
                if let Some(hp) = &mut dev.snapshot.haptic {
                    hp.enabled = enabled;
                    hp.level = level.clamp(0, 100);
                }
                Ok(true)
            }
            HardwareCommand::PlayHapticWaveform {
                device_id,
                waveform,
            } => {
                let target = device_id.or_else(|| {
                    self.devices
                        .iter()
                        .find(|d| d.snapshot.online && d.snapshot.haptic.is_some())
                        .map(|d| d.snapshot.id.clone())
                });
                let Some(id) = target else {
                    return Ok(false);
                };
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                haptic::play_haptic_waveform(&mut *self.channels[ch_idx], cache, waveform)?;
                Ok(false)
            }
            HardwareCommand::SetLighting {
                device_id,
                effect,
                rgb,
                brightness,
                speed,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                if effect == RgbEffectKind::ScreenSampler {
                    self.sampled = None
                }
                let proto = keyboard::set_lighting(
                    &mut *self.channels[ch_idx],
                    cache,
                    effect,
                    rgb,
                    brightness,
                    speed,
                )?;
                dev.snapshot.lighting = Some(LightingState {
                    protocol: proto,
                    effect,
                    rgb,
                    brightness: brightness.clamp(0, 100),
                    speed: speed.clamp(1, 10),
                    software_control: true,
                });
                // When software RGB is claimed, reflect SoftwareControl mode on onboard profiles if present
                if let Some(op) = &mut dev.snapshot.onboard_profiles {
                    op.mode = OnboardMode::SoftwareControl;
                }
                Ok(true)
            }
            HardwareCommand::SetOnboardMode {
                device_id,
                mode,
                slot,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                let op = dev
                    .snapshot
                    .onboard_profiles
                    .as_ref()
                    .ok_or(HidppError::FeatureNotSupported(0x8100))?;
                if !(1..=op.slot_count).contains(&slot) {
                    return Err(HidppError::Io("Invalid profile slot".into()));
                }
                keyboard::set_onboard_mode_and_slot(
                    &mut *self.channels[ch_idx],
                    cache,
                    mode,
                    slot,
                )?;
                if let Some(op) = &mut dev.snapshot.onboard_profiles {
                    if let Some(mem) = &mut dev.snapshot.onboard_memory {
                        mem.host_mode = mode == OnboardMode::SoftwareControl;
                        if !mem.host_mode {
                            mem.active_slot = slot;
                        }
                    }
                    op.mode = mode;
                    if mode == OnboardMode::OnboardMemory {
                        op.active_slot = slot;
                    }
                }
                Ok(true)
            }
            HardwareCommand::SetFnInversion {
                device_id,
                inverted,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                keyboard::set_fn_inversion(&mut *self.channels[ch_idx], cache, inverted)?;
                if let Some(kf) = &mut dev.snapshot.keyboard_features {
                    kf.fn_inverted = Some(inverted);
                }
                Ok(true)
            }
            HardwareCommand::SetGameMode { device_id, enabled } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                self.temporary_game.remove(&device_id);
                let selection = self
                    .saved_map
                    .get(&device_id)
                    .and_then(|s| s.game_mode_disabled_keys.as_ref())
                    .filter(|keys| !keys.is_empty())
                    .cloned()
                    .or_else(|| {
                        dev.snapshot
                            .disabled_keys
                            .as_ref()
                            .map(|s| s.disabled.clone())
                            .filter(|k| !k.is_empty())
                    });
                if let Some(keys) = selection.as_ref().filter(|_| enabled) {
                    dev.snapshot.disabled_keys = Some(keyboard::replace_keys(
                        &mut *self.channels[ch_idx],
                        cache,
                        keys,
                    )?);
                } else {
                    keyboard::set_game_mode(&mut *self.channels[ch_idx], cache, enabled)?;
                    if let Some(keys) = &mut dev.snapshot.disabled_keys {
                        if keys.selectable.is_some() {
                            dev.snapshot.disabled_keys =
                                keyboard::disabled_keys(&mut *self.channels[ch_idx], cache);
                        } else if enabled {
                            keys.disabled = vec![0xe3, 0xe7, 0x65];
                        }
                    }
                    if !enabled {
                        if let (Some(saved), Some(state)) =
                            (selection, &mut dev.snapshot.disabled_keys)
                        {
                            state.disabled = saved
                        }
                    }
                }
                if let Some(kf) = &mut dev.snapshot.keyboard_features {
                    kf.game_mode_enabled = Some(enabled);
                }
                Ok(true)
            }
            HardwareCommand::SwitchHost {
                device_id,
                host_index,
            } => {
                let target = device_id.or_else(|| {
                    self.devices
                        .iter()
                        .find(|d| d.snapshot.online && d.snapshot.host_switch.is_some())
                        .map(|d| d.snapshot.id.clone())
                });
                let Some(id) = target else {
                    return Ok(false);
                };
                let Some(pos) = self.devices.iter().position(|d| d.snapshot.id == id) else {
                    return Ok(false);
                };
                let dev = &self.devices[pos];
                if !dev.snapshot.online || dev.channel_idx.is_none() || dev.cache.is_none() {
                    return Err(HidppError::DeviceOffline);
                }
                let Some(hs) = dev
                    .snapshot
                    .host_switch
                    .as_ref()
                    .filter(|h| host_index < h.num_hosts)
                else {
                    return Err(HidppError::Io("Invalid host".into()));
                };
                if hs.current_host == host_index {
                    return Ok(false);
                }
                // The old host loses its transport as soon as the switch succeeds.
                self.pulse(&id, HapticEvent::HostSwitch);
                let dev = &mut self.devices[pos];
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                reprog::switch_host(&mut *self.channels[ch_idx], cache, host_index)?;
                if let Some(hs) = &mut dev.snapshot.host_switch {
                    hs.current_host = host_index;
                }
                Ok(true)
            }
            HardwareCommand::SetControlDivert {
                device_id,
                cid,
                diverted,
            } => {
                let Some(dev) = self.devices.iter_mut().find(|d| d.snapshot.id == device_id) else {
                    return Ok(false);
                };
                let (Some(ch_idx), Some(cache)) = (dev.channel_idx, dev.cache.as_mut()) else {
                    return Err(HidppError::DeviceOffline);
                };
                let raw_xy = dev
                    .snapshot
                    .controls
                    .iter()
                    .find(|c| c.cid == cid)
                    .map(|c| c.raw_xy_capable)
                    .unwrap_or(false);
                reprog::set_control_divert(
                    &mut *self.channels[ch_idx],
                    cache,
                    cid,
                    diverted,
                    raw_xy,
                )?;
                if let Some(ctrl) = dev.snapshot.controls.iter_mut().find(|c| c.cid == cid) {
                    ctrl.diverted = diverted;
                }
                Ok(true)
            }
            HardwareCommand::SyncDivertCids { wanted_cids } => {
                self.sync_diverted_cids(&wanted_cids);
                Ok(false)
            }
            HardwareCommand::SyncSettings { .. }
            | HardwareCommand::RefreshAll
            | HardwareCommand::PollBatteries
            | HardwareCommand::Shutdown => Ok(false),

            HardwareCommand::ReadOnboardMemory { ref device_id }
            | HardwareCommand::WriteOnboardSlot { ref device_id, .. }
            | HardwareCommand::SetOnboardSlotEnabled { ref device_id, .. }
            | HardwareCommand::CopyOnboardSlot { ref device_id, .. }
            | HardwareCommand::ResetOnboardSlot { ref device_id, .. } => {
                let d = self
                    .devices
                    .iter_mut()
                    .find(|d| &d.snapshot.id == device_id)
                    .ok_or(HidppError::DeviceOffline)?;
                let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                    return Err(HidppError::DeviceOffline);
                };
                let state = match onboard::access(
                    &mut *self.channels[i],
                    cache,
                    &cmd,
                    d.snapshot.onboard_memory.as_ref(),
                ) {
                    Ok(state) => state,
                    Err(HidppError::FeatureNotSupported(_))
                        if matches!(cmd, HardwareCommand::ReadOnboardMemory { .. }) =>
                    {
                        let op = d
                            .snapshot
                            .onboard_profiles
                            .as_ref()
                            .ok_or(HidppError::FeatureNotSupported(0x8100))?;
                        d.snapshot
                            .onboard_memory
                            .clone()
                            .unwrap_or_else(|| OnboardMemoryState {
                                host_mode: op.mode == OnboardMode::SoftwareControl,
                                active_slot: op.active_slot,
                                slots: (1..=op.slot_count)
                                    .map(|slot_index| OnboardSlotProfile {
                                        slot_index,
                                        hardware_writable: false,
                                        ..Default::default()
                                    })
                                    .collect(),
                            })
                    }
                    Err(e) => return Err(e),
                };
                if let Some(op) = &mut d.snapshot.onboard_profiles {
                    op.active_slot = state.active_slot;
                    op.mode = if state.host_mode {
                        OnboardMode::SoftwareControl
                    } else {
                        OnboardMode::OnboardMemory
                    };
                }
                d.snapshot.onboard_memory = Some(state);
                Ok(true)
            }
            HardwareCommand::SetPerKeyLighting {
                device_id,
                colors,
                base_rgb,
                brightness,
            } => {
                let d = self
                    .devices
                    .iter_mut()
                    .find(|d| d.snapshot.id == device_id)
                    .ok_or(HidppError::DeviceOffline)?;
                let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                    return Err(HidppError::DeviceOffline);
                };
                let keys = d
                    .snapshot
                    .per_key_lighting
                    .as_mut()
                    .ok_or(HidppError::FeatureNotSupported(0x8081))?;
                let protocol = keyboard::paint(
                    &mut *self.channels[i],
                    cache,
                    &keys.supported_keys,
                    &colors,
                    base_rgb,
                    brightness,
                )?;
                keys.colors = Some(colors);
                d.snapshot.lighting = Some(LightingState {
                    protocol,
                    effect: RgbEffectKind::PerKey,
                    rgb: base_rgb,
                    brightness,
                    speed: 5,
                    software_control: true,
                });
                Ok(true)
            }
            HardwareCommand::SetGameModeDisabledKeys { device_id, keys } => {
                let d = self
                    .devices
                    .iter_mut()
                    .find(|d| d.snapshot.id == device_id)
                    .ok_or(HidppError::DeviceOffline)?;
                let (Some(i), Some(cache)) = (d.channel_idx, &mut d.cache) else {
                    return Err(HidppError::DeviceOffline);
                };
                self.temporary_game.remove(&device_id);
                d.snapshot.disabled_keys = Some(keyboard::replace_keys(
                    &mut *self.channels[i],
                    cache,
                    &keys,
                )?);
                if let Some(kf) = &mut d.snapshot.keyboard_features {
                    kf.game_mode_enabled = Some(!keys.is_empty());
                }
                Ok(true)
            }
            HardwareCommand::SyncLighting {
                effect,
                rgb,
                brightness,
                speed,
            } => {
                let ids: Vec<_> = self
                    .devices
                    .iter()
                    .filter(|d| d.snapshot.online && d.snapshot.lighting.is_some())
                    .map(|d| d.snapshot.id.clone())
                    .collect();
                for device_id in ids {
                    if let Err(e) = self.handle_command(HardwareCommand::SetLighting {
                        device_id,
                        effect,
                        rgb,
                        brightness,
                        speed,
                    }) {
                        self.pending.push(DeviceEvent::StatusBanner(e.to_string()));
                    }
                }
                Ok(true)
            }
            HardwareCommand::SwitchLinkedHosts {
                mut device_ids,
                host_index,
            } => {
                device_ids.sort();
                device_ids.dedup();
                for id in device_ids {
                    if let Err(e) = self.handle_command(HardwareCommand::SwitchHost {
                        device_id: Some(id),
                        host_index,
                    }) {
                        self.pending.push(DeviceEvent::StatusBanner(e.to_string()));
                    }
                }
                Ok(true)
            }
            HardwareCommand::RefreshReceivers => {
                for (i, r) in &mut self.receivers {
                    r.refresh(&mut *self.channels[*i]);
                }
                self.pending.push(self.receiver_event());
                Ok(false)
            }
            HardwareCommand::StartPairing {
                ref receiver_id, ..
            }
            | HardwareCommand::CancelPairing { ref receiver_id }
            | HardwareCommand::UnpairSlot {
                ref receiver_id, ..
            } => {
                let (i, r) = self
                    .receivers
                    .iter_mut()
                    .find(|(_, r)| &r.info.receiver_id == receiver_id)
                    .ok_or(HidppError::DeviceOffline)?;
                r.command(&mut *self.channels[*i], &cmd)?;
                self.pending.push(r.event());
                self.pending.push(self.receiver_event());
                Ok(false)
            }
            HardwareCommand::SetAudioVisualizer {
                device_id,
                config,
                brightness,
            } => {
                let stream =
                    audio_viz::Loopback::start().map_err(|e| HidppError::Io(e.to_string()))?;
                self.play(device_id, Playback::Audio(stream, config), brightness)
            }
            HardwareCommand::SetCustomAnimation {
                device_id,
                animation,
                brightness,
            } => self.play(device_id, Playback::Animation(animation, 0), brightness),
            HardwareCommand::SetPowerMode { device_id, mode } => {
                let rates = self
                    .devices
                    .iter()
                    .find(|d| d.snapshot.id == device_id && d.snapshot.online)
                    .and_then(|d| d.snapshot.report_rate.as_ref())
                    .ok_or(HidppError::FeatureNotSupported(0x8060))?;
                let hz = mouse::power_rate(mode, &rates.supported_hz)
                    .ok_or_else(|| HidppError::Io("Unsupported report rate".into()))?;
                self.handle_command(HardwareCommand::SetReportRate { device_id, hz })
            }
        }
    }
}

impl Default for HardwareEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HardwareEngine {
    fn drop(&mut self) {
        if !self.temporary_game.is_empty() {
            self.game_override(None, false);
        }
        if !self.idle_levels.is_empty() {
            self.apply_idle(0);
        }
        self.undivert_all();
    }
}

fn device_kind_rank(kind: DeviceKind) -> u8 {
    match kind {
        DeviceKind::Mouse | DeviceKind::Trackball => 0,
        DeviceKind::Keyboard | DeviceKind::Numpad => 1,
        DeviceKind::Headset | DeviceKind::Touchpad => 2,
        DeviceKind::Unknown => 3,
        DeviceKind::Receiver => 4,
    }
}

/// Performs a one-shot hardware discovery scan (initializing WinRT MTA COM on the current thread if needed).
pub fn probe_connected_devices_once() -> Vec<DeviceSnapshot> {
    probe_inventory_once().0
}

/// Collect device and receiver data during the same discovery pass.
pub fn probe_inventory_once() -> (Vec<DeviceSnapshot>, Vec<ReceiverInfo>) {
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let mut engine = HardwareEngine::new();
    engine.refresh_all(&HashMap::new());
    let out = (engine.snapshots(), engine.receiver_info());
    // A one-shot query owns no diversions and must leave other clients alone.
    engine.devices.clear();
    drop(engine);
    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }
    out
}

pub struct HidWorkerHandle {
    game_profile: Arc<AtomicU8>,
    pub cmd_tx: Sender<HardwareCommand>,
    join_handle: Option<JoinHandle<()>>,
}

impl HidWorkerHandle {
    /// Spawns the low-overhead event-driven HID++/BLE background thread.
    /// When `wakeup_callback` is provided, it is invoked after emitting events so a Win32 message loop wakes immediately (`PostMessageW`).
    pub fn spawn<F>(
        event_tx: Sender<DeviceEvent>,
        initial_saved: HashMap<String, SavedDeviceSettings>,
        initial_divert_cids: Vec<u16>,
        poll_interval_secs: u64,
        wakeup_callback: F,
    ) -> Self
    where
        F: Fn() + Send + 'static,
    {
        let (cmd_tx, cmd_rx): (Sender<HardwareCommand>, Receiver<HardwareCommand>) =
            mpsc::channel();
        let game_profile = Arc::new(AtomicU8::new(0));
        let profile = game_profile.clone();
        let join_handle = thread::Builder::new()
            .name("logifeather-hid".into())
            .stack_size(256 * 1024) // Slim 256 KB thread stack to minimize private memory footprint!
            .spawn(move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
                run_worker_loop(
                    cmd_rx,
                    profile,
                    event_tx,
                    initial_saved,
                    initial_divert_cids,
                    poll_interval_secs.max(30),
                    wakeup_callback,
                );
                if com_ok {
                    unsafe {
                        CoUninitialize();
                    }
                }
            })
            .expect("spawn hid worker");

        Self {
            game_profile,
            cmd_tx,
            join_handle: Some(join_handle),
        }
    }

    pub fn set_game_override(&self, value: Option<bool>) {
        self.game_profile.store(
            match value {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            },
            Ordering::Relaxed,
        );
    }
    pub fn send(&self, cmd: HardwareCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(HardwareCommand::Shutdown);
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.join();
        }
    }
}

impl Drop for HidWorkerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_worker_loop<F>(
    cmd_rx: Receiver<HardwareCommand>,
    profile: Arc<AtomicU8>,
    event_tx: Sender<DeviceEvent>,
    saved_map: HashMap<String, SavedDeviceSettings>,
    divert_cids: Vec<u16>,
    poll_interval_secs: u64,
    wakeup: F,
) where
    F: Fn(),
{
    let mut engine = HardwareEngine::new();
    engine.saved_map = saved_map;
    engine.wanted_cids = divert_cids;
    engine.rediscover();
    let _ = event_tx.send(engine.receiver_event());
    let _ = event_tx.send(DeviceEvent::SnapshotsUpdated(engine.snapshots()));
    wakeup();

    let mut poll_duration = Duration::from_secs(poll_interval_secs.max(30));
    let mut last_battery_poll = Instant::now();

    loop {
        let wait_step =
            if engine.any_diverted() || engine.receivers.values().any(|r| r.deadline.is_some()) {
                Duration::from_millis(25)
            } else {
                if engine.sampling() {
                    Duration::from_millis(500)
                } else {
                    Duration::from_millis(1200)
                }
            };

        let wait_step = if engine.idle_levels.is_empty() {
            wait_step
        } else {
            wait_step.min(Duration::from_millis(100))
        };
        let wait_step = engine.players.values().fold(wait_step, |wait, p| {
            wait.min(p.due.saturating_duration_since(Instant::now()))
        });
        match cmd_rx.recv_timeout(wait_step) {
            Ok(HardwareCommand::SyncSettings {
                devices,
                poll_interval_secs,
            }) => {
                poll_duration = Duration::from_secs(poll_interval_secs.max(30));
                engine.saved_map = devices.into_iter().collect();
                engine.triggers = engine
                    .saved_map
                    .iter()
                    .map(|(id, s)| (id.clone(), s.haptic_triggers.clone()))
                    .collect();
                for d in &mut engine.devices {
                    if d.snapshot
                        .onboard_memory
                        .as_ref()
                        .is_some_and(|m| m.slots.iter().any(|s| s.hardware_writable))
                    {
                        continue;
                    }
                    if let Some(saved) = engine
                        .saved_map
                        .get(&d.snapshot.id)
                        .filter(|s| !s.onboard_slots.is_empty())
                    {
                        let mut slots = saved.onboard_slots.clone();
                        for slot in &mut slots {
                            slot.hardware_writable = false;
                        }
                        let op = d.snapshot.onboard_profiles.as_ref();
                        d.snapshot.onboard_memory = Some(OnboardMemoryState {
                            host_mode: op.is_none_or(|p| p.mode == OnboardMode::SoftwareControl),
                            active_slot: op.map_or(1, |p| p.active_slot),
                            slots,
                        });
                    }
                }
            }
            Ok(HardwareCommand::Shutdown) => {
                engine.undivert_all();
                break;
            }
            Ok(HardwareCommand::RefreshAll) => {
                engine.rediscover();
                let _ = event_tx.send(engine.receiver_event());
                let _ = event_tx.send(DeviceEvent::SnapshotsUpdated(engine.snapshots()));
                wakeup();
                last_battery_poll = Instant::now();
            }
            Ok(HardwareCommand::SyncDivertCids { wanted_cids }) => {
                engine.sync_diverted_cids(&wanted_cids);
            }
            Ok(HardwareCommand::PollBatteries) => {
                let evs = engine.poll_batteries();
                if !evs.is_empty() {
                    for ev in evs {
                        let _ = event_tx.send(ev);
                    }
                    wakeup();
                }
                last_battery_poll = Instant::now();
            }
            Ok(cmd) => match engine.handle_command(cmd) {
                Ok(true) => {
                    let snaps = engine.snapshots();
                    for s in &snaps {
                        if s.online {
                            engine
                                .saved_map
                                .entry(s.id.clone())
                                .or_default()
                                .apply_from_snapshot(s);
                        }
                    }
                    let _ = event_tx.send(DeviceEvent::SnapshotsUpdated(snaps));
                    wakeup();
                }
                Ok(false) => {}
                Err(err) => {
                    let _ = event_tx.send(DeviceEvent::StatusBanner(err.to_string()));
                    wakeup();
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        let game = match profile.load(Ordering::Relaxed) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        let automatic = engine
            .saved_map
            .values()
            .any(|s| s.game_mode_auto_fullscreen);
        if game.is_some() || automatic || !engine.temporary_game.is_empty() {
            engine.game_override(game, automatic && crate::remap::fullscreen());
        }
        let async_evs = engine.drain_async_events();
        if !async_evs.is_empty() {
            for ev in async_evs {
                let _ = event_tx.send(ev);
            }
            wakeup();
        }

        if last_battery_poll.elapsed() >= poll_duration {
            let bat_evs = engine.poll_batteries();
            if !bat_evs.is_empty() {
                for ev in bat_evs {
                    let _ = event_tx.send(ev);
                }
                wakeup();
            }
            last_battery_poll = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Mock(Arc<Mutex<Vec<HidppPacket>>>);
    impl HidppChannel for Mock {
        fn channel_id(&self) -> &str {
            "test"
        }
        fn supports_short_reports(&self) -> bool {
            true
        }
        fn drain_notifications(&mut self) -> Vec<HidppPacket> {
            vec![]
        }
        fn transact(&mut self, req: &HidppPacket, _: u32) -> Result<HidppPacket, HidppError> {
            self.0.lock().unwrap().push(req.clone());
            Ok(req.clone())
        }
    }
    #[test]
    #[ignore = "requires connected hardware"]
    fn inspect_lighting_and_thumbwheel() {
        for d in probe_connected_devices_once() {
            println!(
                "{} online={} 8081={} keys={:?} wheel={:?}",
                d.name,
                d.online,
                d.supported_features.iter().any(|f| f.0 == 0x8081),
                d.per_key_lighting.map(|s| s.supported_keys),
                d.thumbwheel
            );
        }
    }
    #[test]
    fn pairing_packets_and_passkey() {
        let mut mock = Mock::default();
        for pid in [0xc548, 0xc52b, 0xc547, 0xc545, 0xc53f] {
            let mut rx = pairing::ReceiverState::new(pid, "test").unwrap();
            let id = rx.info.receiver_id.clone();
            rx.command(
                &mut mock,
                &HardwareCommand::StartPairing {
                    receiver_id: id.clone(),
                    timeout_secs: 25,
                },
            )
            .unwrap();
            let request = mock.0.lock().unwrap().last().unwrap().clone();
            if pid == 0xc548 {
                assert_eq!(request.address, 0xc0);
                assert_eq!(&request.payload[..2], &[25, 1]);
                let pkt = HidppPacket::new_long(255, 0x4d, 1, b"001234");
                assert!(pkt.is_notification());
                assert!(rx.notify(&mut mock, &pkt));
                assert_eq!(
                    rx.info.pairing_status,
                    PairingStatus::PasskeyRequired {
                        passkey: "001234".into()
                    }
                );
            } else {
                assert_eq!(request.address, 0xb2);
                assert_eq!(request.payload, [1, 0, 25]);
            }
            rx.command(
                &mut mock,
                &HardwareCommand::CancelPairing {
                    receiver_id: id.clone(),
                },
            )
            .unwrap();
            assert_eq!(rx.info.pairing_status, PairingStatus::Idle);
            assert!(rx
                .command(
                    &mut mock,
                    &HardwareCommand::UnpairSlot {
                        receiver_id: id,
                        slot: 0
                    }
                )
                .is_err());
        }
    }
    #[test]
    fn dpi_shift_is_transient_and_cycle_wraps() {
        let mut e = HardwareEngine::new();
        let mock = Mock::default();
        let log = mock.0.clone();
        e.channels.push(Box::new(mock));
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(0x2201, 3);
        let mut profile = DpiProfile::from_presets(&[400, 800, 1600], Some(800));
        profile.shift_stage = Some(0);
        e.devices.push(ActiveDeviceNode {
            channel_idx: Some(0),
            cache: Some(cache),
            snapshot: DeviceSnapshot {
                online: true,
                dpi_profile: Some(profile),
                dpi: Some(DpiState {
                    current_dpi: 800,
                    default_dpi: 800,
                    min_dpi: 100,
                    max_dpi: 8000,
                    step_dpi: 50,
                    presets: vec![400, 800, 1600],
                    active_stage: 1,
                    sensor_index: 0,
                }),
                ..Default::default()
            },
        });
        for held in [true, false] {
            assert!(!e
                .handle_command(HardwareCommand::SetDpiShift {
                    device_id: None,
                    held
                })
                .unwrap());
            assert_eq!(e.devices[0].snapshot.dpi.as_ref().unwrap().current_dpi, 800);
        }
        assert!(e
            .handle_command(HardwareCommand::StepDpiStage {
                device_id: None,
                delta: -2
            })
            .unwrap());
        let writes: Vec<_> = log
            .lock()
            .unwrap()
            .iter()
            .map(|p| u16::from_be_bytes([p.payload[1], p.payload[2]]))
            .collect();
        assert_eq!(writes, [400, 800, 1600]);
        assert_eq!(
            e.devices[0]
                .snapshot
                .dpi_profile
                .as_ref()
                .unwrap()
                .active_stage,
            2
        );
    }
    #[test]
    fn wake_restores_saved_settings_before_caching() {
        let mut e = HardwareEngine::new();
        let mock = Mock::default();
        let log = mock.0.clone();
        e.channels.push(Box::new(mock));
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(0x2201, 3);
        cache.insert(0x1b04, 7);
        let id = "wake-test".to_string();
        e.devices.push(ActiveDeviceNode {
            channel_idx: Some(0),
            cache: Some(cache),
            snapshot: DeviceSnapshot {
                id: id.clone(),
                device_index: 1,
                product_id: 0xc548,
                online: true,
                controls: vec![ReprogControlInfo {
                    cid: 0x53,
                    tid: 0,
                    name: String::new(),
                    flags: 0,
                    divertable: true,
                    persist_divertable: false,
                    raw_xy_capable: false,
                    diverted: false,
                }],
                dpi_profile: Some(DpiProfile::from_presets(&[400, 800], Some(400))),
                dpi: Some(DpiState {
                    current_dpi: 400,
                    default_dpi: 400,
                    min_dpi: 100,
                    max_dpi: 8000,
                    step_dpi: 50,
                    presets: vec![400, 800],
                    active_stage: 0,
                    sensor_index: 0,
                }),
                ..Default::default()
            },
        });
        let mut saved = SavedDeviceSettings {
            dpi: Some(800),
            ..Default::default()
        };
        saved.haptic_triggers.dpi_change.enabled = true;
        e.triggers.insert(id.clone(), saved.haptic_triggers.clone());
        e.saved_map.insert(id.clone(), saved);
        e.wanted_cids.push(0x53);
        e.restore_woken_device(0);
        let snap = &e.cached_by_slot[&(0xc548, 1)];
        assert_eq!(snap.dpi.as_ref().unwrap().current_dpi, 800);
        assert!(snap.controls[0].diverted);
        assert_eq!(snap, &e.snapshots()[0]);
        assert!(e.saved_map.contains_key(&id));
        assert_eq!(
            log.lock()
                .unwrap()
                .iter()
                .map(|r| r.sub_id)
                .collect::<Vec<_>>(),
            [3, 7]
        );
    }
    #[test]
    fn host_pulse_precedes_disconnect() {
        let mut engine = HardwareEngine::new();
        let mock = Mock::default();
        let log = mock.0.clone();
        engine.channels.push(Box::new(mock));
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(haptic::FEAT_HAPTIC, 4);
        cache.insert(reprog::FEAT_CHANGE_HOST, 5);
        engine.devices.push(ActiveDeviceNode {
            channel_idx: Some(0),
            cache: Some(cache),
            snapshot: DeviceSnapshot {
                online: true,
                haptic: Some(HapticState {
                    enabled: true,
                    supported: true,
                    level: 60,
                }),
                host_switch: Some(HostSwitchState {
                    num_hosts: 3,
                    current_host: 0,
                    host_names: vec![],
                }),
                ..Default::default()
            },
        });
        let mut triggers = HapticTriggerConfig::default();
        triggers.host_switch.enabled = true;
        engine.triggers.insert(String::new(), triggers);
        for host_index in [0, 1, 1] {
            engine
                .handle_command(HardwareCommand::SwitchHost {
                    device_id: None,
                    host_index,
                })
                .unwrap();
        }
        assert_eq!(
            log.lock()
                .unwrap()
                .iter()
                .map(|p| (p.sub_id, p.function_id()))
                .collect::<Vec<_>>(),
            [(4, 4), (5, 1)]
        );
    }
    #[test]
    fn animation_stops_on_static_and_power_updates_the_device() {
        let mut e = HardwareEngine::new();
        let mock = Mock::default();
        let log = mock.0.clone();
        e.channels.push(Box::new(mock));
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(0x8071, 4);
        cache.insert(0x8061, 6);
        cache.lighting_effects = vec![vec![0, 1]];
        e.devices.push(ActiveDeviceNode {
            channel_idx: Some(0),
            cache: Some(cache),
            snapshot: DeviceSnapshot {
                online: true,
                id: "test".into(),
                report_rate: Some(ReportRateState {
                    current_hz: 500,
                    supported_hz: vec![125, 500, 1000],
                    extended: true,
                }),
                ..Default::default()
            },
        });
        e.handle_command(HardwareCommand::SetCustomAnimation {
            device_id: "test".into(),
            animation: RgbAnimation::default(),
            brightness: 80,
        })
        .unwrap();
        assert_eq!(
            e.devices[0].snapshot.lighting.as_ref().unwrap().effect,
            RgbEffectKind::CustomAnimation
        );
        assert!(e.players.contains_key("test"));
        e.handle_command(HardwareCommand::SetLighting {
            device_id: "test".into(),
            effect: RgbEffectKind::Static,
            rgb: [1, 2, 3],
            brightness: 40,
            speed: 3,
        })
        .unwrap();
        assert!(e.players.is_empty());
        for (mode, hz, code) in [
            (PowerPerformanceMode::Endurance, 125, 0),
            (PowerPerformanceMode::Performance, 1000, 3),
        ] {
            e.handle_command(HardwareCommand::SetPowerMode {
                device_id: "test".into(),
                mode,
            })
            .unwrap();
            assert_eq!(
                e.devices[0]
                    .snapshot
                    .report_rate
                    .as_ref()
                    .unwrap()
                    .current_hz,
                hz
            );
            let packets = log.lock().unwrap();
            let last = packets.last().unwrap();
            assert_eq!(
                (last.sub_id, last.function_id(), last.payload[0]),
                (6, 2, code)
            );
        }
    }
    #[test]
    fn repeated_frames_send_only_changed_keys() {
        let mut e = HardwareEngine::new();
        let mock = Mock::default();
        let log = mock.0.clone();
        e.channels.push(Box::new(mock));
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(0x8071, 4);
        cache.insert(0x8081, 5);
        cache.lighting_effects = vec![vec![1]];
        e.devices.push(ActiveDeviceNode {
            channel_idx: Some(0),
            cache: Some(cache),
            snapshot: DeviceSnapshot {
                online: true,
                id: "kbd".into(),
                per_key_lighting: Some(PerKeyLightingState {
                    supported_keys: vec![4, 5, 6, 7, 8],
                    colors: None,
                }),
                ..Default::default()
            },
        });
        let mut animation = RgbAnimation::default();
        animation.frames[1] = animation.frames[0].clone();
        let mut last = animation.frames[0].clone();
        last.keys.insert(5, [255, 0, 0]);
        animation.frames.push(last);
        animation.loop_frames = false;
        e.handle_command(HardwareCommand::SetCustomAnimation {
            device_id: "kbd".into(),
            animation,
            brightness: 100,
        })
        .unwrap();
        log.lock().unwrap().clear();
        e.players.get_mut("kbd").unwrap().due = Instant::now();
        e.drain_async_events();
        assert!(log.lock().unwrap().is_empty());
        e.players.get_mut("kbd").unwrap().due = Instant::now();
        e.drain_async_events();
        assert!(e.players.is_empty());
        let packets = log.lock().unwrap();
        assert_eq!(packets.len(), 2);
        assert_eq!(&packets[0].payload[..4], &[2, 255, 0, 0]);
        assert_eq!(packets[1].function_id(), 7);
    }
    #[test]
    fn game_mode_preserves_key_selection() {
        let mut e = HardwareEngine::new();
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(0x4522, 4);
        let mock = Mock::default();
        let log = mock.0.clone();
        e.channels.push(Box::new(mock));
        e.devices.push(ActiveDeviceNode {
            cache: Some(cache),
            channel_idx: Some(0),
            snapshot: DeviceSnapshot {
                id: "kbd".into(),
                kind: DeviceKind::Keyboard,
                online: true,
                keyboard_features: Some(KeyboardFeaturesState {
                    game_mode_enabled: Some(true),
                    ..Default::default()
                }),
                disabled_keys: Some(DisabledKeysState {
                    max_keys: 8,
                    selectable: None,
                    disabled: vec![57, 227],
                }),
                ..Default::default()
            },
        });
        e.handle_command(HardwareCommand::SetGameMode {
            device_id: "kbd".into(),
            enabled: false,
        })
        .unwrap();
        let mut saved = SavedDeviceSettings::default();
        saved.apply_from_snapshot(&e.devices[0].snapshot);
        assert_eq!(saved.game_mode, Some(false));
        assert_eq!(saved.game_mode_disabled_keys, Some(vec![57, 227]));
        e.apply_saved_settings("kbd", &saved);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .all(|p| p.sub_id != 4 || p.function_id() != 1));
    }
    #[test]
    fn inactivity_transitions() {
        let mut settings = SavedDeviceSettings {
            inactivity_dim_secs: Some(10),
            inactivity_sleep_secs: Some(30),
            ..Default::default()
        };
        for (elapsed, expected) in [
            (9, None),
            (10, Some(15)),
            (29, Some(15)),
            (30, Some(0)),
            (0, None),
        ] {
            assert_eq!(idle_level(&settings, elapsed, 80), expected)
        }
        assert_eq!(idle_level(&settings, 10, 8), Some(8));
        settings.inactivity_sleep_secs = Some(0);
        settings.inactivity_dim_secs = None;
        assert_eq!(idle_level(&settings, 100, 90), None);
    }
    #[test]
    fn animation_schedule() {
        let mut a = RgbAnimation::default();
        let mut i = 0;
        a.frames[0].duration_ms = 0;
        assert_eq!(advance(&a, &mut i), Some(Duration::from_millis(1)));
        assert_eq!(i, 1);
        assert_eq!(advance(&a, &mut i), Some(Duration::from_millis(400)));
        assert_eq!(i, 0);
        a.loop_frames = false;
        assert!(advance(&a, &mut i).is_some());
        assert!(advance(&a, &mut i).is_none());
        a.frames.clear();
        assert!(advance(&a, &mut i).is_none());
    }
    #[test]
    fn key_frame_commits_after_all_keys() {
        let mut mock = Mock::default();
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(0x8071, 4);
        cache.lighting_effects = vec![vec![0, 1]];
        cache.insert(0x8081, 5);
        let mut colors = PerKeyColors::default();
        colors.insert(5, [255, 0, 0]);
        keyboard::paint(
            &mut mock,
            &mut cache,
            &[4, 5, 6, 7, 8],
            &colors,
            [0, 0, 200],
            50,
        )
        .unwrap();
        let log = mock.0.lock().unwrap();
        let frames: Vec<_> = log.iter().filter(|r| r.sub_id == 5).collect();
        assert_eq!(
            frames.iter().map(|r| r.function_id()).collect::<Vec<_>>(),
            [1, 1, 7]
        );
        assert_eq!(&frames[0].payload[..8], &[1, 0, 0, 100, 2, 127, 0, 0]);
    }
}
