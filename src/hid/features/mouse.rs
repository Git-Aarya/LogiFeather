use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::{
    DpiState, HiResScrollState, ReportRateState, SmartShiftState, ThumbwheelState, WheelMode,
};

pub const FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
pub const FEAT_EXTENDED_DPI: u16 = 0x2202;
pub const FEAT_REPORT_RATE: u16 = 0x8060;
pub const FEAT_EXTENDED_REPORT_RATE: u16 = 0x8061;
pub const FEAT_SMARTSHIFT: u16 = 0x2110;
pub const FEAT_SMARTSHIFT_ENHANCED: u16 = 0x2111;
pub const FEAT_HIRES_WHEEL: u16 = 0x2121;
pub const FEAT_THUMBWHEEL: u16 = 0x2150;

pub fn query_dpi(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) -> Option<DpiState> {
    let (feat_idx, extended) = if let Ok(idx) = resolve_feature(ch, cache, FEAT_ADJUSTABLE_DPI) {
        (idx, false)
    } else if let Ok(idx) = resolve_feature(ch, cache, FEAT_EXTENDED_DPI) {
        (idx, true)
    } else {
        return None;
    };

    let sensor_idx = 0u8;
    let mut min_dpi = 200u16;
    let mut max_dpi = 8000u16;
    let mut step_dpi = 50u16;
    let mut explicit_list = Vec::new();

    if let Ok(list_resp) = fap_call(ch, cache, feat_idx, 0x01, &[sensor_idx], DEFAULT_TIMEOUT_MS) {
        let data = &list_resp.payload[1..];
        parse_dpi_list_payload(data, &mut min_dpi, &mut max_dpi, &mut step_dpi, &mut explicit_list);
    }

    let cur_resp = fap_call(ch, cache, feat_idx, 0x02, &[sensor_idx], DEFAULT_TIMEOUT_MS).ok()?;
    let (current_dpi, default_dpi) = if extended && cur_resp.payload.len() >= 6 {
        // Some 0x2202 devices return `[sensor, axis_or_flags, cur_hi, cur_lo, def_hi, def_lo]` or `[sensor, cur_hi, cur_lo, def_hi, def_lo]`
        let c1 = u16::from_be_bytes([cur_resp.payload[1], cur_resp.payload[2]]);
        let d1 = u16::from_be_bytes([cur_resp.payload[3], cur_resp.payload[4]]);
        if (100..=44000).contains(&c1) {
            (c1, if (100..=44000).contains(&d1) { d1 } else { c1 })
        } else {
            let c2 = u16::from_be_bytes([cur_resp.payload[2], cur_resp.payload[3]]);
            let d2 = u16::from_be_bytes([cur_resp.payload[4], cur_resp.payload[5]]);
            (c2.max(100), d2.max(100))
        }
    } else if cur_resp.payload.len() >= 5 {
        let c = u16::from_be_bytes([cur_resp.payload[1], cur_resp.payload[2]]);
        let d = u16::from_be_bytes([cur_resp.payload[3], cur_resp.payload[4]]);
        (c, if d >= 100 { d } else { c })
    } else {
        return None;
    };

    if current_dpi < min_dpi {
        min_dpi = current_dpi;
    }
    if current_dpi > max_dpi {
        max_dpi = current_dpi;
    }

    let mut presets = if explicit_list.len() >= 3 {
        explicit_list.into_iter().take(5).collect::<Vec<u16>>()
    } else {
        build_default_dpi_presets(min_dpi, max_dpi, step_dpi)
    };

    if !presets.contains(&current_dpi) {
        // Replace nearest stage or insert cleanly so current_dpi is represented
        if let Some((nearest_idx, _)) = presets
            .iter()
            .enumerate()
            .min_by_key(|(_, &p)| p.abs_diff(current_dpi))
        {
            if presets[nearest_idx].abs_diff(current_dpi) < step_dpi.max(100) {
                presets[nearest_idx] = current_dpi;
            } else {
                presets.push(current_dpi);
                presets.sort_unstable();
                if presets.len() > 5 {
                    presets.truncate(5);
                }
            }
        }
    }

    let active_stage = presets
        .iter()
        .position(|&p| p == current_dpi)
        .unwrap_or(0);

    Some(DpiState {
        current_dpi,
        default_dpi,
        min_dpi,
        max_dpi,
        step_dpi: step_dpi.max(1),
        presets,
        active_stage,
        sensor_index: sensor_idx,
    })
}

pub fn parse_dpi_list_payload(
    bytes: &[u8],
    min_dpi: &mut u16,
    max_dpi: &mut u16,
    step_dpi: &mut u16,
    explicit_list: &mut Vec<u16>,
) {
    let mut vals = Vec::new();
    for pair in bytes.chunks_exact(2) {
        let v = u16::from_be_bytes([pair[0], pair[1]]);
        if v == 0 {
            break;
        }
        vals.push(v);
    }

    let mut idx = 0;
    while idx < vals.len() {
        let v = vals[idx];
        if (v & 0xE000) == 0xE000 {
            *step_dpi = (v & 0x1FFF).max(1);
            if idx > 0 {
                *min_dpi = vals[idx - 1] & 0x1FFF;
            }
            if idx + 1 < vals.len() {
                *max_dpi = vals[idx + 1];
                idx += 2;
                continue;
            }
        } else {
            explicit_list.push(v);
        }
        idx += 1;
    }

    if !explicit_list.is_empty() && vals.iter().all(|v| (v & 0xE000) != 0xE000) {
        *min_dpi = *explicit_list.iter().min().unwrap_or(&200);
        *max_dpi = *explicit_list.iter().max().unwrap_or(&8000);
    }
}

fn build_default_dpi_presets(min_dpi: u16, max_dpi: u16, step: u16) -> Vec<u16> {
    let candidates = [400u16, 800, 1200, 1600, 3200, 6400];
    let step = step.max(1);
    let mut out = Vec::new();
    for c in candidates {
        if c >= min_dpi && c <= max_dpi {
            let snapped = min_dpi + ((c - min_dpi) / step) * step;
            if !out.contains(&snapped) {
                out.push(snapped);
            }
        }
        if out.len() == 5 {
            break;
        }
    }
    if out.is_empty() {
        out.push(min_dpi);
        if max_dpi > min_dpi {
            out.push(max_dpi);
        }
    }
    out
}

pub fn set_dpi(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    dpi: u16,
) -> Result<(), HidppError> {
    let hi = (dpi >> 8) as u8;
    let lo = (dpi & 0xFF) as u8;
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_ADJUSTABLE_DPI) {
        fap_call(ch, cache, idx, 0x03, &[0x00, hi, lo], DEFAULT_TIMEOUT_MS)?;
        return Ok(());
    }
    let idx = resolve_feature(ch, cache, FEAT_EXTENDED_DPI)?;
    if fap_call(ch, cache, idx, 0x03, &[0x00, hi, lo], DEFAULT_TIMEOUT_MS).is_err() {
        fap_call(ch, cache, idx, 0x03, &[0x00, 0x00, hi, lo], DEFAULT_TIMEOUT_MS)?;
    }
    Ok(())
}

pub fn query_report_rate(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<ReportRateState> {
    // Extended Report Rate (0x8061) - supports 125..8000 Hz
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_EXTENDED_REPORT_RATE) {
        let mask_resp = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS).ok()?;
        let cur_resp = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS).ok()?;
        let mask = mask_resp.payload.first().copied().unwrap_or(0);
        let cur_idx = cur_resp.payload.first().copied().unwrap_or(3);
        let table = [125u16, 250, 500, 1000, 2000, 4000, 8000];
        let mut supported = Vec::new();
        for (bit, &hz) in table.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                supported.push(hz);
            }
        }
        if supported.is_empty() {
            supported.extend_from_slice(&[125, 250, 500, 1000]);
        }
        let current_hz = table.get(cur_idx as usize).copied().unwrap_or(1000);
        return Some(ReportRateState {
            current_hz,
            supported_hz: supported,
            extended: true,
        });
    }

    // Standard Report Rate (0x8060) - bitmask of 1..=8 ms intervals
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_REPORT_RATE) {
        let mask_resp = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS).ok()?;
        let cur_resp = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS).ok()?;
        let mask = mask_resp.payload.first().copied().unwrap_or(0);
        let cur_ms = cur_resp.payload.first().copied().unwrap_or(1).max(1);
        let mut supported = Vec::new();
        for &(ms, hz) in &[(8u8, 125u16), (4, 250), (2, 500), (1, 1000)] {
            if mask & (1 << (ms - 1)) != 0 {
                supported.push(hz);
            }
        }
        if supported.is_empty() {
            supported.extend_from_slice(&[125, 250, 500, 1000]);
        }
        let current_hz = (1000u16 / (cur_ms as u16)).max(125);
        return Some(ReportRateState {
            current_hz,
            supported_hz: supported,
            extended: false,
        });
    }

    None
}

pub fn set_report_rate(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    hz: u16,
) -> Result<(), HidppError> {
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_EXTENDED_REPORT_RATE) {
        let table = [125u16, 250, 500, 1000, 2000, 4000, 8000];
        let rate_idx = table
            .iter()
            .position(|&h| h == hz)
            .unwrap_or(3) as u8;
        fap_call(ch, cache, idx, 0x02, &[rate_idx], DEFAULT_TIMEOUT_MS)?;
        return Ok(());
    }

    let idx = resolve_feature(ch, cache, FEAT_REPORT_RATE)?;
    let interval_ms = match hz {
        0..=180 => 8u8,
        181..=375 => 4u8,
        376..=750 => 2u8,
        _ => 1u8,
    };
    fap_call(ch, cache, idx, 0x02, &[interval_ms], DEFAULT_TIMEOUT_MS)?;
    Ok(())
}

/// Queries SmartShift / MagSpeed ratchet & auto-disengage threshold (`0x2111` Enhanced or `0x2110` Classic).
pub fn query_smartshift(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<SmartShiftState> {
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_SMARTSHIFT_ENHANCED) {
        let mut default_threshold = 25u8;
        if let Ok(cap) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            let def = cap.payload.get(1).copied().unwrap_or(25);
            if (1..=100).contains(&def) {
                default_threshold = def;
            }
        }
        let resp = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS).ok()?;
        let mode_byte = resp.payload.first().copied().unwrap_or(2);
        let auto_val = resp.payload.get(1).copied().unwrap_or(0);
        let wheel_mode = if mode_byte == 1 {
            WheelMode::FreeSpin
        } else {
            WheelMode::Ratchet
        };
        let auto_disengage = auto_val > 0 && auto_val < 0xFF;
        let threshold = if auto_disengage {
            auto_val.clamp(1, 50)
        } else {
            default_threshold.clamp(1, 50)
        };
        return Some(SmartShiftState {
            wheel_mode,
            auto_disengage,
            threshold,
            default_threshold: default_threshold.clamp(1, 50),
            enhanced: true,
        });
    }

    if let Ok(idx) = resolve_feature(ch, cache, FEAT_SMARTSHIFT) {
        let resp = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS).ok()?;
        let mode_byte = resp.payload.first().copied().unwrap_or(2);
        let auto_val = resp.payload.get(1).copied().unwrap_or(0);
        let def_val = resp.payload.get(2).copied().unwrap_or(25).clamp(1, 50);
        let wheel_mode = if mode_byte == 1 {
            WheelMode::FreeSpin
        } else {
            WheelMode::Ratchet
        };
        let auto_disengage = auto_val > 0 && auto_val < 0xFF;
        let threshold = if auto_disengage {
            auto_val.clamp(1, 50)
        } else {
            def_val
        };
        return Some(SmartShiftState {
            wheel_mode,
            auto_disengage,
            threshold,
            default_threshold: def_val,
            enhanced: false,
        });
    }

    None
}

pub fn set_smartshift(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    mode: WheelMode,
    auto_disengage: bool,
    threshold: u8,
) -> Result<(), HidppError> {
    let mode_byte = match mode {
        WheelMode::FreeSpin => 0x01,
        WheelMode::Ratchet => 0x02,
    };
    let auto_byte = if auto_disengage && mode == WheelMode::Ratchet {
        threshold.clamp(1, 50)
    } else {
        0x00
    };

    if let Ok(idx) = resolve_feature(ch, cache, FEAT_SMARTSHIFT_ENHANCED) {
        // Function 0x02: setRatchetControlMode(wheelMode, autoDisengage, tunableTorque=0xFF unchanged)
        fap_call(
            ch,
            cache,
            idx,
            0x02,
            &[mode_byte, auto_byte, 0xFF],
            DEFAULT_TIMEOUT_MS,
        )?;
        return Ok(());
    }

    let idx = resolve_feature(ch, cache, FEAT_SMARTSHIFT)?;
    fap_call(
        ch,
        cache,
        idx,
        0x01,
        &[mode_byte, auto_byte, 0xFF],
        DEFAULT_TIMEOUT_MS,
    )?;
    Ok(())
}

pub fn query_hires_scroll(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<HiResScrollState> {
    let idx = resolve_feature(ch, cache, FEAT_HIRES_WHEEL).ok()?;
    let resp = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS).ok()?;
    let mode = resp.payload.first().copied().unwrap_or(0x02);
    let ratchet_engaged = fap_call(ch, cache, idx, 0x03, &[], 200)
        .ok()
        .and_then(|r| r.payload.first().copied())
        .map(|s| (s & 0x01) != 0)
        .unwrap_or(true);
    Some(HiResScrollState {
        hires_enabled: (mode & 0x02) != 0,
        inverted: (mode & 0x04) != 0,
        ratchet_engaged,
    })
}

pub fn set_hires_scroll(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    hires_enabled: bool,
    inverted: bool,
) -> Result<(), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_HIRES_WHEEL)?;
    let existing = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS)
        .ok()
        .and_then(|r| r.payload.first().copied())
        .unwrap_or(0);
    // Preserve bit 0 (`target` divert flag) while updating bit 1 (`hires`) and bit 2 (`invert`)
    let mut mode = existing & 0x01;
    if hires_enabled {
        mode |= 0x02;
    }
    if inverted {
        mode |= 0x04;
    }
    fap_call(ch, cache, idx, 0x02, &[mode], DEFAULT_TIMEOUT_MS)?;
    Ok(())
}

pub fn query_thumbwheel(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<ThumbwheelState> {
    let idx = resolve_feature(ch, cache, FEAT_THUMBWHEEL).ok()?;
    let info = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS).ok()?;
    let caps = info.payload.get(5).copied().unwrap_or(0);
    let status = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS).ok()?;
    let diverted = status.payload.first().copied().unwrap_or(0) != 0;
    let flags = status.payload.get(1).copied().unwrap_or(0);
    Some(ThumbwheelState {
        inverted: (flags & 0x01) != 0,
        diverted,
        touch_capable: (caps & 0x02) != 0,
        proxy_capable: (caps & 0x04) != 0,
    })
}

pub fn set_thumbwheel(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    inverted: bool,
    diverted: bool,
) -> Result<(), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_THUMBWHEEL)?;
    let divert_byte = if diverted { 0x01 } else { 0x00 };
    let inv_byte = if inverted { 0x01 } else { 0x00 };
    fap_call(
        ch,
        cache,
        idx,
        0x02,
        &[divert_byte, inv_byte],
        DEFAULT_TIMEOUT_MS,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stepped_dpi_range_descriptor() {
        // 200 DPI .. (0xE000 | 50) .. 8000 DPI, terminated by 0x0000
        let raw = [0x00, 0xC8, 0xE0, 0x32, 0x1F, 0x40, 0x00, 0x00];
        let mut min = 0;
        let mut max = 0;
        let mut step = 0;
        let mut explicit = Vec::new();
        parse_dpi_list_payload(&raw, &mut min, &mut max, &mut step, &mut explicit);
        assert_eq!(min, 200);
        assert_eq!(max, 8000);
        assert_eq!(step, 50);
    }
}
