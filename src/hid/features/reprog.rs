use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::{HostSwitchState, ReprogControlInfo};

pub const FEAT_REPROG_CONTROLS_V4: u16 = 0x1B04;
pub const FEAT_CHANGE_HOST: u16 = 0x1814;
pub const FEAT_HOSTS_INFO: u16 = 0x1815;

pub fn query_reprog_controls<F>(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    cid_namer: F,
) -> Vec<ReprogControlInfo>
where
    F: Fn(u16) -> String,
{
    let Ok(idx) = resolve_feature(ch, cache, FEAT_REPROG_CONTROLS_V4) else {
        return Vec::new();
    };
    let Ok(cnt_resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) else {
        return Vec::new();
    };
    let count = cnt_resp.payload.first().copied().unwrap_or(0).min(32);
    let mut controls = Vec::with_capacity(count as usize);

    for i in 0..count {
        let Ok(info) = fap_call(ch, cache, idx, 0x01, &[i], 220) else {
            continue;
        };
        if info.payload.len() < 9 {
            continue;
        }
        let cid = u16::from_be_bytes([info.payload[0], info.payload[1]]);
        let tid = u16::from_be_bytes([info.payload[2], info.payload[3]]);
        let flags1 = info.payload[4];
        let flags2 = info.payload[8];
        let combined_flags = ((flags2 as u16) << 8) | (flags1 as u16);

        let divertable = (flags1 & 0x20) != 0;
        let persist_divertable = (flags1 & 0x40) != 0;
        let raw_xy_capable = (flags2 & 0x01) != 0;

        // Only query live reporting state for divertable non-primary buttons to keep discovery snappy
        let diverted = if divertable && cid != 0x0050 && cid != 0x0051 {
            fap_call(ch, cache, idx, 0x02, &[info.payload[0], info.payload[1]], 180)
                .ok()
                .and_then(|r| r.payload.get(2).copied())
                .map(|rf| (rf & 0x01) != 0)
                .unwrap_or(false)
        } else {
            false
        };

        controls.push(ReprogControlInfo {
            cid,
            tid,
            name: cid_namer(cid),
            flags: combined_flags,
            divertable,
            persist_divertable,
            raw_xy_capable,
            diverted,
        });
    }

    controls
}

/// Enables or disables runtime HID++ `0x1B04` diversion (plus `rawXY` when `enable_raw_xy` is true).
/// Never sets persistent flash divert, so closing LogiFeather always leaves hardware working natively.
pub fn set_control_divert(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    cid: u16,
    diverted: bool,
    enable_raw_xy: bool,
) -> Result<(), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_REPROG_CONTROLS_V4)?;
    let hi = (cid >> 8) as u8;
    let lo = (cid & 0xFF) as u8;
    // Bit 0 = divert, Bit 1 = dvalid; Bit 4 = rawXY, Bit 5 = rvalid
    let mut flags = 0x02u8; // dvalid
    if diverted {
        flags |= 0x01; // divert
    }
    if enable_raw_xy {
        flags |= 0x20; // rvalid
        if diverted {
            flags |= 0x10; // rawXY
        }
    }
    fap_call(
        ch,
        cache,
        idx,
        0x03,
        &[hi, lo, flags, 0x00, 0x00],
        DEFAULT_TIMEOUT_MS,
    )?;
    Ok(())
}

pub type ReprogDecodedEvent = (Option<Vec<u16>>, Option<(i16, i16)>);

/// Decodes `0x1B04` asynchronous events:
/// - Event `0x00`: `divertedButtonsEvent` -> up to 4 pressed CIDs (`0x0000` = released)
/// - Event `0x01`: `divertedRawMouseXYEvent` -> `(dx, dy)` signed 16-bit mouse movement while diverted button is held
pub fn decode_reprog_notification(
    function_id: u8,
    payload: &[u8],
) -> Option<ReprogDecodedEvent> {
    match function_id {
        0x00 => {
            let mut cids = Vec::new();
            for pair in payload.chunks_exact(2).take(4) {
                let cid = u16::from_be_bytes([pair[0], pair[1]]);
                if cid != 0 {
                    cids.push(cid);
                }
            }
            Some((Some(cids), None))
        }
        0x01 if payload.len() >= 4 => {
            let dx = i16::from_be_bytes([payload[0], payload[1]]);
            let dy = i16::from_be_bytes([payload[2], payload[3]]);
            Some((None, Some((dx, dy))))
        }
        _ => None,
    }
}

pub fn query_host_switch(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<HostSwitchState> {
    let idx = resolve_feature(ch, cache, FEAT_CHANGE_HOST).ok()?;
    let resp = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS).ok()?;
    if resp.payload.len() < 2 {
        return None;
    }
    let num_hosts = resp.payload[0].clamp(1, 3);
    let current_host = resp.payload[1].min(num_hosts - 1);

    let mut host_names = Vec::with_capacity(num_hosts as usize);
    if let Ok(hinfo_idx) = resolve_feature(ch, cache, FEAT_HOSTS_INFO) {
        for slot in 0..num_hosts {
            let name = fap_call(ch, cache, hinfo_idx, 0x01, &[slot], 180)
                .ok()
                .and_then(|hdesc| {
                    let name_len = hdesc.payload.get(4).copied().unwrap_or(0) as usize;
                    if name_len == 0 {
                        return None;
                    }
                    fap_call(ch, cache, hinfo_idx, 0x03, &[slot, 0], 180)
                        .ok()
                        .and_then(|chunk| {
                            if chunk.payload.len() > 2 {
                                let raw = &chunk.payload[2..];
                                let take = name_len.min(raw.len());
                                let s = String::from_utf8_lossy(&raw[..take])
                                    .trim_matches('\0')
                                    .trim()
                                    .to_string();
                                if !s.is_empty() {
                                    return Some(s);
                                }
                            }
                            None
                        })
                })
                .unwrap_or_else(|| format!("Host {}", slot + 1));
            host_names.push(name);
        }
    } else {
        for slot in 0..num_hosts {
            host_names.push(format!("Host {}", slot + 1));
        }
    }

    Some(HostSwitchState {
        num_hosts,
        current_host,
        host_names,
    })
}

pub fn switch_host(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    host_index: u8,
) -> Result<(), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_CHANGE_HOST)?;
    // Note: Device often disconnects immediately on Easy-Switch host change before sending a response; ignore Timeout!
    match fap_call(ch, cache, idx, 0x01, &[host_index], 250) {
        Ok(_) | Err(HidppError::Timeout) | Err(HidppError::DeviceOffline) => Ok(()),
        Err(e) => Err(e),
    }
}
