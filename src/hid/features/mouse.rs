use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::{
    DpiStage, DpiState, HiResScrollState, ReportRateState, SensorSettings, SmartShiftState,
    ThumbwheelState, WheelMode,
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

    if let Ok(list_resp) = fap_call(
        ch,
        cache,
        feat_idx,
        if extended { 2 } else { 1 },
        &[sensor_idx],
        DEFAULT_TIMEOUT_MS,
    ) {
        let data = list_resp.payload.get(if extended { 3.. } else { 1.. })?;
        parse_dpi_list_payload(
            data,
            &mut min_dpi,
            &mut max_dpi,
            &mut step_dpi,
            &mut explicit_list,
        );
    }

    let cur_resp = fap_call(
        ch,
        cache,
        feat_idx,
        if extended { 5 } else { 2 },
        &[sensor_idx],
        DEFAULT_TIMEOUT_MS,
    )
    .ok()?;
    let (current_dpi, default_dpi) = if cur_resp.payload.len() >= 5 {
        let c = u16::from_be_bytes([cur_resp.payload[1], cur_resp.payload[2]]);
        let d = u16::from_be_bytes([cur_resp.payload[3], cur_resp.payload[4]]);
        let c = if c == 0 { d } else { c };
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
            if presets.len() >= 5 || presets[nearest_idx].abs_diff(current_dpi) < step_dpi.max(100)
            {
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

    let active_stage = presets.iter().position(|&p| p == current_dpi).unwrap_or(0);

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
    for &pair in bytes.as_chunks().0 {
        let v = u16::from_be_bytes(pair);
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

fn extended(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Result<(u8, u8, Vec<u8>), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_EXTENDED_DPI)?;
    let flags = fap_call(ch, cache, idx, 1, &[0], DEFAULT_TIMEOUT_MS)?
        .payload
        .get(2)
        .copied()
        .unwrap_or(0);
    let d = fap_call(ch, cache, idx, 5, &[0], DEFAULT_TIMEOUT_MS)?
        .payload
        .to_vec();
    if d.len() < 10 {
        return Err(HidppError::MalformedPacket("Short DPI report".into()));
    }
    Ok((idx, flags, d))
}
pub fn query_sensor(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) -> Option<SensorSettings> {
    let angle_snapping = cache
        .get_index(0x2230)
        .and_then(|i| fap_call(ch, cache, i, 0, &[], DEFAULT_TIMEOUT_MS).ok())
        .and_then(|r| r.payload.first().map(|v| v & 1 != 0));
    let lift_off_mm = cache
        .get_index(FEAT_EXTENDED_DPI)
        .and_then(|_| extended(ch, cache).ok())
        .and_then(|(_, flags, d)| (flags & 2 != 0 && d[9] < 3).then(|| d[9] + 1));
    (angle_snapping.is_some() || lift_off_mm.is_some()).then_some(SensorSettings {
        angle_snapping,
        lift_off_mm,
    })
}
pub fn set_sensor(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    s: &SensorSettings,
) -> Result<(), HidppError> {
    if let Some(level) = s.lift_off_mm {
        let (idx, flags, d) = extended(ch, cache)?;
        if flags & 2 == 0 || !(1..=3).contains(&level) {
            return Err(HidppError::FeatureNotSupported(FEAT_EXTENDED_DPI));
        }
        fap_call(
            ch,
            cache,
            idx,
            6,
            &[0, d[1], d[2], d[5], d[6], level - 1],
            DEFAULT_TIMEOUT_MS,
        )?;
    }
    if let Some(on) = s.angle_snapping {
        let idx = resolve_feature(ch, cache, 0x2230)?;
        fap_call(ch, cache, idx, 1, &[on as u8], DEFAULT_TIMEOUT_MS)?;
    }
    Ok(())
}
pub fn set_stage(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    stage: &DpiStage,
) -> Result<(), HidppError> {
    let [a, b] = stage.dpi_x.to_be_bytes();
    if let Some(idx) = stage
        .dpi_y
        .is_none()
        .then(|| resolve_feature(ch, cache, FEAT_ADJUSTABLE_DPI).ok())
        .flatten()
    {
        fap_call(ch, cache, idx, 3, &[0, a, b], DEFAULT_TIMEOUT_MS)?;
        return Ok(());
    }
    let (idx, flags, d) = extended(ch, cache)?;
    if flags & 1 == 0 && stage.dpi_y.is_some() {
        return Err(HidppError::FeatureNotSupported(FEAT_EXTENDED_DPI));
    }
    let [c, e] = if flags & 1 == 0 {
        [0, 0]
    } else {
        stage.dpi_y.unwrap_or(stage.dpi_x).to_be_bytes()
    };
    fap_call(
        ch,
        cache,
        idx,
        6,
        &[0, a, b, c, e, if flags & 2 == 0 { 0 } else { d[9] }],
        DEFAULT_TIMEOUT_MS,
    )?;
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

pub fn power_rate(mode: crate::types::PowerPerformanceMode, rates: &[u16]) -> Option<u16> {
    use crate::types::PowerPerformanceMode::*;
    match mode {
        Performance if rates.contains(&1000) => Some(1000),
        Performance => rates.iter().copied().max(),
        Endurance => rates.contains(&125).then_some(125),
    }
}

#[test]
fn power_rates_respect_advertised_capabilities() {
    use crate::types::PowerPerformanceMode::*;
    assert_eq!(power_rate(Performance, &[125, 1000, 4000]), Some(1000));
    assert_eq!(power_rate(Performance, &[125, 500]), Some(500));
    assert_eq!(power_rate(Endurance, &[500, 125]), Some(125));
    assert_eq!(power_rate(Endurance, &[500]), None);
}

pub fn set_report_rate(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    hz: u16,
) -> Result<(), HidppError> {
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_EXTENDED_REPORT_RATE) {
        let table = [125u16, 250, 500, 1000, 2000, 4000, 8000];
        let rate_idx = table.iter().position(|&h| h == hz).unwrap_or(3) as u8;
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

fn wheel_resolution(bytes: &[u8], offset: usize) -> u16 {
    bytes
        .get(offset..offset + 2)
        .map_or(0, |pair| u16::from_be_bytes([pair[0], pair[1]]))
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
        native_resolution: wheel_resolution(&info.payload, 0),
        diverted_resolution: wheel_resolution(&info.payload, 2),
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
    fn thumbwheel_resolutions_are_big_endian() {
        let info = [0, 18, 1, 104];
        assert_eq!(wheel_resolution(&info, 0), 18);
        assert_eq!(wheel_resolution(&info, 2), 360);
        assert_eq!(wheel_resolution(&info[..3], 2), 0);
    }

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
