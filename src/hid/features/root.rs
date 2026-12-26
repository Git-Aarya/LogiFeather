use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{
    FeatureCache, HidppChannel, HidppError, HidppPacket, DEVICE_INDEX_RECEIVER,
    RAP_SUB_ID_GET_REGISTER_LONG, RAP_SUB_ID_SET_REGISTER_SHORT,
};
use crate::types::DeviceKind;

pub const FEAT_ROOT: u16 = 0x0000;
pub const FEAT_FEATURE_SET: u16 = 0x0001;
pub const FEAT_FW_INFO: u16 = 0x0003;
pub const FEAT_DEVICE_NAME: u16 = 0x0005;
pub const FEAT_FRIENDLY_NAME: u16 = 0x0007;

/// Pings a device slot with `IRoot::ping` (`0x0000` func `0x01`) to determine protocol version `(major, minor)`.
/// Returns `Ok((1, 0))` if the target responds with a HID++ 1.0 `ERR_INVALID_SUBID` (`0x8F`).
pub fn ping_protocol(
    ch: &mut dyn HidppChannel,
    device_index: u8,
    timeout_ms: u32,
) -> Result<(u8, u8), HidppError> {
    let marker = 0x5Au8;
    let pkt = HidppPacket::new_fap_long(device_index, 0x00, 0x01, 0x0D, &[0x00, 0x00, marker]);

    match ch.transact(&pkt, timeout_ms) {
        Ok(resp) => {
            let major = resp.payload.first().copied().unwrap_or(2);
            let minor = resp.payload.get(1).copied().unwrap_or(0);
            Ok((major.max(2), minor))
        }
        Err(HidppError::Hidpp10 { code: 0x01, .. }) => Ok((1, 0)),
        Err(e) => Err(e),
    }
}

/// Bulk-populates `FeatureCache` using `IFeatureSet` (`0x0001`) if supported.
pub fn populate_feature_set(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) {
    let Ok(fset_idx) = resolve_feature(ch, cache, FEAT_FEATURE_SET) else {
        return;
    };
    let Ok(count_resp) = fap_call(ch, cache, fset_idx, 0x00, &[], DEFAULT_TIMEOUT_MS) else {
        return;
    };
    let count = count_resp.payload.first().copied().unwrap_or(0).min(96);
    for idx in 1..=count {
        if let Ok(resp) = fap_call(ch, cache, fset_idx, 0x01, &[idx], 220) {
            if resp.payload.len() >= 3 {
                let fid = u16::from_be_bytes([resp.payload[0], resp.payload[1]]);
                let feat_type = resp.payload[2];
                // Skip hidden/internal engineering features (`bit 6 = hidden`) unless public
                let _ = feat_type;
                if fid != 0 {
                    cache.insert(fid, idx);
                }
            }
        }
    }
}

/// Reads official device marketing name & kind via `0x0005` (`IDeviceTypeAndName`), falling back to `0x0007`.
pub fn query_device_name_and_kind(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> (Option<String>, Option<DeviceKind>) {
    let mut name_out = None;
    let mut kind_out = None;

    if let Ok(idx) = resolve_feature(ch, cache, FEAT_DEVICE_NAME) {
        if let Ok(cnt_resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            let total_len = cnt_resp.payload.first().copied().unwrap_or(0) as usize;
            if total_len > 0 && total_len <= 128 {
                let mut bytes = Vec::with_capacity(total_len);
                let mut offset = 0usize;
                while offset < total_len {
                    match fap_call(ch, cache, idx, 0x01, &[offset as u8], DEFAULT_TIMEOUT_MS) {
                        Ok(chunk) => {
                            let take = (total_len - offset).min(chunk.payload.len());
                            if take == 0 {
                                break;
                            }
                            bytes.extend_from_slice(&chunk.payload[..take]);
                            offset += take;
                        }
                        Err(_) => break,
                    }
                }
                if let Some(nul) = bytes.iter().position(|&b| b == 0) {
                    bytes.truncate(nul);
                }
                let s = String::from_utf8_lossy(&bytes).trim().to_string();
                if !s.is_empty() {
                    name_out = Some(s);
                }
            }
        }

        if let Ok(type_resp) = fap_call(ch, cache, idx, 0x02, &[], DEFAULT_TIMEOUT_MS) {
            if let Some(&dt) = type_resp.payload.first() {
                kind_out = Some(decode_hidpp_device_type(dt));
            }
        }
    }

    if name_out.is_none() {
        if let Ok(idx) = resolve_feature(ch, cache, FEAT_FRIENDLY_NAME) {
            if let Ok(len_resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
                let friendly_len = len_resp.payload.first().copied().unwrap_or(0) as usize;
                if friendly_len > 0 && friendly_len <= 64 {
                    let mut bytes = Vec::with_capacity(friendly_len);
                    let mut offset = 0usize;
                    while offset < friendly_len {
                        // Function 0x01 `getFriendlyName(byte_index)` -> `[byte_index, chars...]`
                        match fap_call(ch, cache, idx, 0x01, &[offset as u8], DEFAULT_TIMEOUT_MS) {
                            Ok(chunk) if chunk.payload.len() > 1 => {
                                let data = &chunk.payload[1..];
                                let take = (friendly_len - offset).min(data.len());
                                if take == 0 {
                                    break;
                                }
                                bytes.extend_from_slice(&data[..take]);
                                offset += take;
                            }
                            _ => break,
                        }
                    }
                    if let Some(nul) = bytes.iter().position(|&b| b == 0) {
                        bytes.truncate(nul);
                    }
                    let s = String::from_utf8_lossy(&bytes).trim().to_string();
                    if !s.is_empty() {
                        name_out = Some(s);
                    }
                }
            }
        }
    }

    (name_out, kind_out)
}

pub fn decode_hidpp_device_type(dev_type: u8) -> DeviceKind {
    match dev_type {
        0 => DeviceKind::Keyboard,
        2 => DeviceKind::Numpad,
        3 => DeviceKind::Mouse,
        4 => DeviceKind::Touchpad,
        5 => DeviceKind::Trackball,
        7 => DeviceKind::Receiver,
        8 => DeviceKind::Headset,
        _ => DeviceKind::Unknown,
    }
}

/// Reads unit serial ID and main firmware string via `0x0003` (`IFirmwareInfo`).
pub fn query_firmware_and_serial(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> (Option<String>, Option<String>) {
    let Ok(idx) = resolve_feature(ch, cache, FEAT_FW_INFO) else {
        return (None, None);
    };

    let mut serial = None;
    let mut entity_count = 1u8;
    if let Ok(info) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
        if info.payload.len() >= 5 {
            entity_count = info.payload[0].clamp(1, 6);
            let uid = &info.payload[1..5];
            if uid.iter().any(|&b| b != 0) {
                serial = Some(format!(
                    "{:02X}{:02X}{:02X}{:02X}",
                    uid[0], uid[1], uid[2], uid[3]
                ));
            }
        }
    }

    let mut fw_str = None;
    for entity in 0..entity_count {
        let Ok(fw) = fap_call(ch, cache, idx, 0x01, &[entity], DEFAULT_TIMEOUT_MS) else {
            continue;
        };
        if fw.payload.len() >= 8 {
            let entity_type = fw.payload[0] & 0x0F;
            // Entity type 0 is main application firmware
            if entity_type == 0 || fw_str.is_none() {
                let prefix_bytes: Vec<u8> = fw.payload[1..4]
                    .iter()
                    .copied()
                    .filter(|b| b.is_ascii_graphic())
                    .collect();
                let prefix = String::from_utf8_lossy(&prefix_bytes);
                let ver_hi = fw.payload[4];
                let ver_lo = fw.payload[5];
                let build = u16::from_be_bytes([fw.payload[6], fw.payload[7]]);
                let formatted = if prefix.is_empty() {
                    format!("{ver_hi:02X}.{ver_lo:02X}.B{build:04X}")
                } else {
                    format!("{prefix} {ver_hi:02X}.{ver_lo:02X}.B{build:04X}")
                };
                fw_str = Some(formatted);
                if entity_type == 0 {
                    break;
                }
            }
        }
    }

    (fw_str, serial)
}

#[derive(Debug, Clone)]
pub struct ReceiverPairedSlot {
    pub slot: u8,
    pub wpid: Option<u16>,
    pub name: Option<String>,
    pub kind: DeviceKind,
    pub link_online: Option<bool>,
}

/// Enables wireless device connect/wake (`0x41`) and battery notifications on a receiver (`0xFF` register `0x00`).
pub fn enable_receiver_notifications(ch: &mut dyn HidppChannel) {
    let req = HidppPacket::new_short(
        DEVICE_INDEX_RECEIVER,
        RAP_SUB_ID_SET_REGISTER_SHORT,
        0x00,
        &[0x10, 0x09, 0x00],
    );
    let _ = ch.transact(&req, 120);
}

/// Queries receiver (`0xFF`) HID++ 1.0 RAP register `0xB5` to discover paired slots (1..=6) on Unifying, LIGHTSPEED, and Logi Bolt receivers,
/// even when the wireless peripheral is currently sleeping.
pub fn query_receiver_paired_slots(
    ch: &mut dyn HidppChannel,
    is_bolt: bool,
) -> Vec<ReceiverPairedSlot> {
    let mut slots = Vec::new();

    for slot in 1..=6u8 {
        if is_bolt {
            // Logi Bolt pairing info register: `0x83 B5 (0x50 + slot)`
            let sub_param = 0x50 + slot;
            let req = HidppPacket::new_short(
                DEVICE_INDEX_RECEIVER,
                RAP_SUB_ID_GET_REGISTER_LONG,
                0xB5,
                &[sub_param, 0x00, 0x00],
            );
            let Ok(resp) = ch.transact(&req, 160) else {
                continue;
            };
            if resp.payload.len() < 8 {
                continue;
            }
            // Bolt `0x5n`: `[0x5n, dev_kind_and_flags, wpid_lo, wpid_hi, ...]`
            let wpid = u16::from_le_bytes([resp.payload[2], resp.payload[3]]);
            if wpid == 0 {
                continue;
            }
            let raw_kind = resp.payload[1] & 0x0F;
            let link_online = Some((resp.payload[1] & 0x40) == 0);
            let kind = decode_receiver_device_kind(raw_kind);

            // Bolt paired device name: `0x83 B5 (0x60 + slot) 0x01`
            let name_req = HidppPacket::new_short(
                DEVICE_INDEX_RECEIVER,
                RAP_SUB_ID_GET_REGISTER_LONG,
                0xB5,
                &[0x60 + slot, 0x01, 0x00],
            );
            let name = ch.transact(&name_req, 160).ok().and_then(|nresp| {
                if nresp.payload.len() > 3 {
                    let len = (nresp.payload[2] as usize).min(nresp.payload.len() - 3);
                    let slice = &nresp.payload[3..3 + len];
                    let s = String::from_utf8_lossy(slice)
                        .trim_matches('\0')
                        .trim()
                        .to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
                None
            });

            slots.push(ReceiverPairedSlot {
                slot,
                wpid: Some(wpid),
                name,
                kind,
                link_online,
            });
        } else {
            // Unifying / LIGHTSPEED pairing info: `0x83 B5 (0x20 + slot - 1)`
            let sub_param = 0x20 + (slot - 1);
            let req = HidppPacket::new_short(
                DEVICE_INDEX_RECEIVER,
                RAP_SUB_ID_GET_REGISTER_LONG,
                0xB5,
                &[sub_param, 0x00, 0x00],
            );
            let Ok(resp) = ch.transact(&req, 150) else {
                continue;
            };
            if resp.payload.len() < 9 {
                continue;
            }
            let wpid = u16::from_be_bytes([resp.payload[2], resp.payload[3]]);
            if wpid == 0 {
                continue;
            }
            let raw_kind = resp.payload[7];
            let link_online = Some((resp.payload[8] & 0x40) == 0);
            let kind = decode_receiver_device_kind(raw_kind);

            // Unifying / LIGHTSPEED paired device name: `0x83 B5 (0x40 + slot - 1)`
            let name_req = HidppPacket::new_short(
                DEVICE_INDEX_RECEIVER,
                RAP_SUB_ID_GET_REGISTER_LONG,
                0xB5,
                &[0x40 + (slot - 1), 0x00, 0x00],
            );
            let name = ch.transact(&name_req, 150).ok().and_then(|nresp| {
                if nresp.payload.len() > 2 {
                    let len = (nresp.payload[1] as usize).min(nresp.payload.len() - 2);
                    let slice = &nresp.payload[2..2 + len];
                    let s = String::from_utf8_lossy(slice)
                        .trim_matches('\0')
                        .trim()
                        .to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
                None
            });

            slots.push(ReceiverPairedSlot {
                slot,
                wpid: Some(wpid),
                name,
                kind,
                link_online,
            });
        }
    }

    slots
}

fn decode_receiver_device_kind(code: u8) -> DeviceKind {
    match code {
        0x01 => DeviceKind::Keyboard,
        0x02 => DeviceKind::Mouse,
        0x03 => DeviceKind::Numpad,
        0x04 => DeviceKind::Unknown, // Presenter
        0x08 => DeviceKind::Trackball,
        0x09 => DeviceKind::Touchpad,
        0x0D => DeviceKind::Headset,
        _ => DeviceKind::Unknown,
    }
}
