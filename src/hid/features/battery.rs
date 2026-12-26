use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{
    FeatureCache, HidppChannel, HidppPacket, RAP_SUB_ID_GET_REGISTER_SHORT,
};
use crate::types::{BatteryInfo, BatterySource, ChargingState};

pub const FEAT_BATTERY_STATUS: u16 = 0x1000;
pub const FEAT_BATTERY_VOLTAGE: u16 = 0x1001;
pub const FEAT_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEAT_ADC_MEASUREMENT: u16 = 0x1F20;

/// Queries battery percentage, charging state, and optional voltage across all Logitech HID++ battery features:
/// `0x1004` (Unified Battery) -> `0x1000` (Battery Status) -> `0x1001` (Battery Voltage) -> `0x1F20` (ADC Measurement) -> HID++ 1.0 `0x07`/`0x0D`.
pub fn query_battery(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) -> Option<BatteryInfo> {
    // 1. Unified Battery (0x1004) - used by MX Master 3S/4, G515 LIGHTSPEED TKL, MX Keys, modern G & Bolt/BLE devices
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_UNIFIED_BATTERY) {
        if let Ok(resp) = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS) {
            if let Some(info) = parse_unified_battery_1004(&resp.payload) {
                return Some(info);
            }
        }
    }

    // 2. Battery Level Status (0x1000) - used by MX Master 2S/3, G305, G502, G915, GPW
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_BATTERY_STATUS) {
        if let Ok(resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            if let Some(info) = parse_battery_status_1000(&resp.payload) {
                return Some(info);
            }
        }
    }

    // 3. Battery Voltage (0x1001) - direct millivolts (3.7V Li-Po or 1.5V AA cell)
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_BATTERY_VOLTAGE) {
        if let Ok(resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            if let Some(info) = parse_battery_voltage_1001(&resp.payload) {
                return Some(info);
            }
        }
    }

    // 4. ADC Measurement (0x1F20) - used by several LIGHTSPEED gaming mice & headsets
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_ADC_MEASUREMENT) {
        if let Ok(resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            if let Some(info) = parse_adc_measurement_1f20(&resp.payload) {
                return Some(info);
            }
        }
    }

    // 5. HID++ 1.0 legacy register 0x07 / 0x0D fallback
    if cache.protocol.0 == 1 {
        let req = HidppPacket::new_short(
            cache.device_index,
            RAP_SUB_ID_GET_REGISTER_SHORT,
            0x07,
            &[0, 0, 0],
        );
        if let Ok(resp) = ch.transact(&req, 250) {
            let pct = match resp.payload.first().copied().unwrap_or(0) {
                7 => 95,
                5 => 65,
                3 => 30,
                1 => 10,
                _ => 0,
            };
            if pct > 0 {
                return Some(BatteryInfo {
                    percentage: pct,
                    charging: ChargingState::Discharging,
                    millivolts: None,
                    source: BatterySource::BatteryStatus1000,
                });
            }
        }
    }

    None
}

pub fn parse_unified_battery_1004(payload: &[u8]) -> Option<BatteryInfo> {
    if payload.len() < 3 {
        return None;
    }
    let raw_soc = payload[0];
    let level_flags = payload[1];
    let status_byte = payload[2];

    let percentage = if (1..=100).contains(&raw_soc) {
        raw_soc
    } else if level_flags & 0x08 != 0 {
        95
    } else if level_flags & 0x04 != 0 {
        65
    } else if level_flags & 0x02 != 0 {
        20
    } else if level_flags & 0x01 != 0 {
        5
    } else if status_byte == 3 {
        100
    } else {
        return None;
    };

    let charging = match status_byte {
        0 => ChargingState::Discharging,
        1 => ChargingState::Charging,
        2 => ChargingState::AlmostFull,
        3 => ChargingState::Full,
        4 => ChargingState::SlowCharging,
        _ => ChargingState::Error,
    };

    Some(BatteryInfo {
        percentage,
        charging,
        millivolts: None,
        source: BatterySource::UnifiedBattery1004,
    })
}

pub fn parse_battery_status_1000(payload: &[u8]) -> Option<BatteryInfo> {
    if payload.len() < 3 {
        return None;
    }
    let pct = payload[0];
    let status_byte = payload[2];
    if pct == 0 && status_byte == 0 {
        return None;
    }
    let charging = match status_byte {
        0 => ChargingState::Discharging,
        1 | 2 => ChargingState::Charging,
        3 => ChargingState::Full,
        4 => ChargingState::SlowCharging,
        _ => ChargingState::Error,
    };
    Some(BatteryInfo {
        percentage: pct.clamp(1, 100),
        charging,
        millivolts: None,
        source: BatterySource::BatteryStatus1000,
    })
}

pub fn parse_battery_voltage_1001(payload: &[u8]) -> Option<BatteryInfo> {
    if payload.len() < 3 {
        return None;
    }
    let mv = u16::from_be_bytes([payload[0], payload[1]]);
    if mv < 600 {
        return None;
    }
    let flags = payload[2];
    let charging = if flags & 0x80 != 0 {
        match flags & 0x07 {
            2 => ChargingState::Full,
            _ => ChargingState::Charging,
        }
    } else {
        ChargingState::Discharging
    };
    let percentage = millivolts_to_percentage(mv);
    Some(BatteryInfo {
        percentage,
        charging,
        millivolts: Some(mv),
        source: BatterySource::BatteryVoltage1001,
    })
}

pub fn parse_adc_measurement_1f20(payload: &[u8]) -> Option<BatteryInfo> {
    if payload.len() < 3 {
        return None;
    }
    let mv = u16::from_be_bytes([payload[0], payload[1]]);
    if mv < 600 {
        return None;
    }
    let flags = payload[2];
    // Bit 0 = connected/valid, Bit 1 = charging, Bit 2 = charge complete
    if flags & 0x01 == 0 && mv == 0 {
        return None;
    }
    let charging = if flags & 0x04 != 0 {
        ChargingState::Full
    } else if flags & 0x02 != 0 {
        ChargingState::Charging
    } else {
        ChargingState::Discharging
    };
    let percentage = millivolts_to_percentage(mv);
    Some(BatteryInfo {
        percentage,
        charging,
        millivolts: Some(mv),
        source: BatterySource::AdcMeasurement1F20,
    })
}

/// Converts raw cell voltage (mV) to state-of-charge %, automatically distinguishing
/// 1.5V single-AA peripherals (e.g. G305: 1000..1650 mV) from 3.7V Li-Po packs (3300..4250 mV).
pub fn millivolts_to_percentage(mv: u16) -> u8 {
    let table: &[(u16, u8)] = if mv < 2200 {
        // Single AA Alkaline / NiMH / Lithium curve (e.g. Logitech G305)
        &[
            (1560, 100),
            (1450, 90),
            (1360, 75),
            (1280, 55),
            (1210, 35),
            (1140, 18),
            (1050, 5),
            (950, 1),
        ]
    } else {
        // 3.7V Li-Po discharge curve (Logitech MX & G LIGHTSPEED wireless devices)
        &[
            (4180, 100),
            (4080, 92),
            (3980, 80),
            (3890, 65),
            (3810, 50),
            (3750, 35),
            (3690, 20),
            (3610, 10),
            (3500, 3),
            (3350, 1),
        ]
    };

    if mv >= table[0].0 {
        return 100;
    }
    for window in table.windows(2) {
        let (hi_mv, hi_pct) = window[0];
        let (lo_mv, lo_pct) = window[1];
        if mv >= lo_mv {
            let span_mv = (hi_mv - lo_mv) as u32;
            let pos_mv = (mv - lo_mv) as u32;
            let span_pct = (hi_pct - lo_pct) as u32;
            return (lo_pct as u32 + (pos_mv * span_pct) / span_mv.max(1)) as u8;
        }
    }
    1
}

/// Decodes an asynchronous battery broadcast event (`sw_id == 0`) from `0x1004`, `0x1000`, `0x1001`, or `0x1F20`.
pub fn decode_battery_notification(feature_id: u16, payload: &[u8]) -> Option<BatteryInfo> {
    match feature_id {
        FEAT_UNIFIED_BATTERY => parse_unified_battery_1004(payload),
        FEAT_BATTERY_STATUS => parse_battery_status_1000(payload),
        FEAT_BATTERY_VOLTAGE => parse_battery_voltage_1001(payload),
        FEAT_ADC_MEASUREMENT => parse_adc_measurement_1f20(payload),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_battery_parsing() {
        let info = parse_unified_battery_1004(&[84, 0x04, 0x00, 0x00]).expect("valid 0x1004");
        assert_eq!(info.percentage, 84);
        assert_eq!(info.charging, ChargingState::Discharging);

        let chg = parse_unified_battery_1004(&[92, 0x08, 0x01, 0x01]).expect("charging");
        assert_eq!(chg.percentage, 92);
        assert!(chg.charging.is_charging());
    }

    #[test]
    fn voltage_curve_handles_lipo_and_aa_g305() {
        assert_eq!(millivolts_to_percentage(4200), 100);
        assert!((48..=52).contains(&millivolts_to_percentage(3810)));
        assert_eq!(millivolts_to_percentage(1580), 100);
        assert!((50..=60).contains(&millivolts_to_percentage(1280)));
    }
}
