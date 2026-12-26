use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::{
    KeyboardFeaturesState, LightingProtocol, LightingState, OnboardMode, OnboardProfileState,
    RgbEffectKind,
};

pub const FEAT_COLOR_LED_EFFECTS: u16 = 0x8070;
pub const FEAT_RGB_EFFECTS: u16 = 0x8071;
pub const FEAT_BACKLIGHT2: u16 = 0x1982;
pub const FEAT_ONBOARD_PROFILES: u16 = 0x8100;
pub const FEAT_FN_INVERSION_LEGACY: u16 = 0x40A0;
pub const FEAT_FN_INVERSION_V2: u16 = 0x40A2;
pub const FEAT_FN_INVERSION_V3: u16 = 0x40A3;
pub const FEAT_ONBOARD_PROFILES_V2: u16 = 0x8101;
pub const FEAT_KEYBOARD_DISABLE_KEYS: u16 = 0x4521;
pub const FEAT_DISABLE_KEYS: u16 = 0x4522;

/// Default Electric Cobalt `[0x00, 0x47, 0xFF]`.
pub const DEFAULT_COBALT_RGB: [u8; 3] = [0x00, 0x47, 0xFF];

pub fn query_lighting(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<LightingState> {
    if resolve_feature(ch, cache, FEAT_RGB_EFFECTS).is_ok() {
        return Some(LightingState {
            protocol: LightingProtocol::RgbEffects8071,
            effect: RgbEffectKind::Static,
            rgb: DEFAULT_COBALT_RGB,
            brightness: 100,
            speed: 5,
            software_control: false,
        });
    }

    if resolve_feature(ch, cache, FEAT_COLOR_LED_EFFECTS).is_ok() {
        return Some(LightingState {
            protocol: LightingProtocol::ColorLedEffects8070,
            effect: RgbEffectKind::Static,
            rgb: DEFAULT_COBALT_RGB,
            brightness: 100,
            speed: 5,
            software_control: false,
        });
    }

    if let Ok(idx) = resolve_feature(ch, cache, FEAT_BACKLIGHT2) {
        let mut brightness = 75u8;
        let mut enabled = true;
        if let Ok(resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            enabled = resp.payload.first().copied().unwrap_or(1) != 0;
            let lvl = resp.payload.get(4).copied().unwrap_or(3);
            brightness = (lvl.saturating_mul(20)).clamp(0, 100);
        }
        return Some(LightingState {
            protocol: LightingProtocol::Backlight1982,
            effect: if enabled && brightness > 0 {
                RgbEffectKind::Static
            } else {
                RgbEffectKind::Off
            },
            rgb: [0xF5, 0xF5, 0xF7],
            brightness,
            speed: 5,
            software_control: true,
        });
    }

    None
}

pub fn set_lighting(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    effect: RgbEffectKind,
    rgb: [u8; 3],
    brightness: u8,
    speed: u8,
) -> Result<LightingProtocol, HidppError> {
    let bright = brightness.clamp(0, 100);
    let scaled_rgb = [
        ((rgb[0] as u16 * bright as u16) / 100) as u8,
        ((rgb[1] as u16 * bright as u16) / 100) as u8,
        ((rgb[2] as u16 * bright as u16) / 100) as u8,
    ];
    // Speed 1..=10 -> period in ms (`10000 ms` slow .. `1200 ms` fast)
    let clamped_speed = speed.clamp(1, 10) as u16;
    let period_ms: u16 = 11_000u16.saturating_sub(clamped_speed * 980).max(1000);
    let p_hi = (period_ms >> 8) as u8;
    let p_lo = (period_ms & 0xFF) as u8;

    // 1. Modern `0x8071` (`RGB_EFFECTS` - e.g. Logitech G515 LIGHTSPEED TKL)
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_RGB_EFFECTS) {
        // Claim software control (`func 0x05`: `[0x01, 0x03, 0x05]`) and wake RGB power mode (`func 0x08`: `[0x01, 0x01, 0x00]`)
        let _ = fap_call(
            ch,
            cache,
            idx,
            0x05,
            &[0x01, 0x03, 0x05],
            DEFAULT_TIMEOUT_MS,
        );
        let _ = fap_call(ch, cache, idx, 0x08, &[0x01, 0x01, 0x00], 200);

        let params: [u8; 16] = match effect {
            RgbEffectKind::Off => [
                0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
                0x00, 0x00,
            ],
            RgbEffectKind::Static => [
                0x00,
                0x01,
                scaled_rgb[0],
                scaled_rgb[1],
                scaled_rgb[2],
                0x02,
                0x00,
                0x00,
                0x00,
                0x00,
                0x00,
                0x00,
                0x01,
                0x00,
                0x00,
                0x00,
            ],
            RgbEffectKind::Breathing => [
                0x00,
                0x02,
                scaled_rgb[0],
                scaled_rgb[1],
                scaled_rgb[2],
                p_hi,
                p_lo,
                0x00,
                bright,
                0x00,
                0x00,
                0x00,
                0x01,
                0x00,
                0x00,
                0x00,
            ],
            RgbEffectKind::Cycle => [
                0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, p_hi, p_lo, bright, 0x00, 0x00, 0x01,
                0x00, 0x00, 0x00,
            ],
            RgbEffectKind::Wave => [
                0x00, 0x04, 0x00, 0x00, 0x00, 0x00, p_lo, 0x01, bright, p_hi, 0x00, 0x00, 0x01,
                0x00, 0x00, 0x00,
            ],
        };
        // Apply across primary cluster `0x00` (and cluster `0x01` edge/logo bar if present on G515/G915)
        fap_call(ch, cache, idx, 0x01, &params, DEFAULT_TIMEOUT_MS)?;
        let mut cluster1 = params;
        cluster1[0] = 0x01;
        let _ = fap_call(ch, cache, idx, 0x01, &cluster1, 180);
        return Ok(LightingProtocol::RgbEffects8071);
    }

    // 2. Classic G-Series `0x8070` (`COLOR_LED_EFFECTS` - G Pro Mechanical, G203, G305/G502/G915)
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_COLOR_LED_EFFECTS) {
        let zone_count = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS)
            .ok()
            .and_then(|r| r.payload.first().copied())
            .unwrap_or(2)
            .clamp(1, 4);
        let _ = fap_call(ch, cache, idx, 0x08, &[0x01, 0x00, 0x00], 180);

        for zone in 0..zone_count {
            let params: [u8; 13] = match effect {
                RgbEffectKind::Off => [zone, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                RgbEffectKind::Static => [
                    zone,
                    0x01,
                    scaled_rgb[0],
                    scaled_rgb[1],
                    scaled_rgb[2],
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
                RgbEffectKind::Breathing => [
                    zone,
                    0x02,
                    scaled_rgb[0],
                    scaled_rgb[1],
                    scaled_rgb[2],
                    p_hi,
                    p_lo,
                    0,
                    bright,
                    0,
                    0,
                    0,
                    0,
                ],
                RgbEffectKind::Cycle => [zone, 0x03, 0, 0, 0, 0, 0, p_hi, p_lo, bright, 0, 0, 0],
                RgbEffectKind::Wave => [zone, 0x04, 0, 0, 0, 0, p_lo, 0x01, bright, p_hi, 0, 0, 0],
            };
            fap_call(ch, cache, idx, 0x03, &params, DEFAULT_TIMEOUT_MS)?;
        }
        return Ok(LightingProtocol::ColorLedEffects8070);
    }

    // 3. MX Backlight2 (`0x1982` - MX Keys / MX Mechanical)
    let idx = resolve_feature(ch, cache, FEAT_BACKLIGHT2)?;
    let enable = if effect == RgbEffectKind::Off || bright == 0 {
        0x00
    } else {
        0x01
    };
    let level_steps = ((bright as u16 * 5) / 100) as u8;
    // Manual backlight option `0x18` (manual level control)
    fap_call(
        ch,
        cache,
        idx,
        0x01,
        &[enable, 0x18, 0xFF, level_steps],
        DEFAULT_TIMEOUT_MS,
    )?;
    Ok(LightingProtocol::Backlight1982)
}

fn onboard_index(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) -> Result<u8, HidppError> {
    resolve_feature(ch, cache, FEAT_ONBOARD_PROFILES)
        .or_else(|_| resolve_feature(ch, cache, FEAT_ONBOARD_PROFILES_V2))
}

pub fn query_onboard_profiles(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<OnboardProfileState> {
    let idx = onboard_index(ch, cache).ok()?;
    let desc = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS).ok()?;
    let slot_count = desc.payload.get(3).copied().unwrap_or(3).clamp(1, 5);
    let mode_byte = fap_call(ch, cache, idx, 0x02, &[], DEFAULT_TIMEOUT_MS)
        .ok()
        .and_then(|r| r.payload.first().copied())
        .unwrap_or(0x01);
    let mode = if mode_byte == 0x02 {
        OnboardMode::SoftwareControl
    } else {
        OnboardMode::OnboardMemory
    };
    let active_slot = fap_call(ch, cache, idx, 0x04, &[], DEFAULT_TIMEOUT_MS)
        .ok()
        .and_then(|r| r.payload.get(1).copied())
        .unwrap_or(1)
        .clamp(1, slot_count);

    Some(OnboardProfileState {
        mode,
        active_slot,
        slot_count,
    })
}

pub fn set_onboard_mode_and_slot(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    mode: OnboardMode,
    slot: u8,
) -> Result<(), HidppError> {
    let idx = onboard_index(ch, cache)?;
    let mode_byte = match mode {
        OnboardMode::OnboardMemory => 0x01,
        OnboardMode::SoftwareControl => 0x02,
    };
    fap_call(ch, cache, idx, 0x01, &[mode_byte], DEFAULT_TIMEOUT_MS)?;
    if mode == OnboardMode::OnboardMemory {
        let clamped_slot = slot.max(1);
        let _ = fap_call(
            ch,
            cache,
            idx,
            0x03,
            &[0x00, clamped_slot],
            DEFAULT_TIMEOUT_MS,
        );
    }
    Ok(())
}

fn game_masks(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Result<(u8, u8, u8), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_KEYBOARD_DISABLE_KEYS)?;
    let mut read_mask = |func| {
        fap_call(ch, cache, idx, func, &[], DEFAULT_TIMEOUT_MS)?
            .payload
            .first()
            .copied()
            .ok_or_else(|| HidppError::MalformedPacket("Missing keyboard mask".into()))
    };
    // Only change supported GUI and Menu bits, preserving unrelated settings.
    let supported = read_mask(0)? & (0x10 | 0x08);
    if supported == 0 {
        return Err(HidppError::FeatureNotSupported(FEAT_KEYBOARD_DISABLE_KEYS));
    }
    Ok((idx, supported, read_mask(1)?))
}

pub fn query_keyboard_features(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<KeyboardFeaturesState> {
    let mut fn_inverted = None;
    let mut game_mode_enabled = None;

    if let Ok(idx) = resolve_feature(ch, cache, FEAT_FN_INVERSION_V3) {
        if let Ok(resp) = fap_call(ch, cache, idx, 0x00, &[0xFF], DEFAULT_TIMEOUT_MS) {
            fn_inverted = Some(resp.payload.get(1).copied().unwrap_or(0) != 0);
        }
    } else if let Ok(idx) = resolve_feature(ch, cache, FEAT_FN_INVERSION_V2)
        .or_else(|_| resolve_feature(ch, cache, FEAT_FN_INVERSION_LEGACY))
    {
        if let Ok(resp) = fap_call(ch, cache, idx, 0x00, &[], DEFAULT_TIMEOUT_MS) {
            fn_inverted = Some(resp.payload.first().copied().unwrap_or(0) != 0);
        }
    }

    if resolve_feature(ch, cache, FEAT_DISABLE_KEYS).is_ok() {
        game_mode_enabled = Some(false);
    } else if let Ok((_, supported, current)) = game_masks(ch, cache) {
        game_mode_enabled = Some(current & supported == supported);
    }

    if fn_inverted.is_none() && game_mode_enabled.is_none() {
        None
    } else {
        Some(KeyboardFeaturesState {
            fn_inverted,
            game_mode_enabled,
        })
    }
}

pub fn set_fn_inversion(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    inverted: bool,
) -> Result<(), HidppError> {
    let val = if inverted { 0x01 } else { 0x00 };
    if let Ok(idx) = resolve_feature(ch, cache, FEAT_FN_INVERSION_V3) {
        fap_call(ch, cache, idx, 0x01, &[0xFF, val], DEFAULT_TIMEOUT_MS)?;
        return Ok(());
    }
    let idx = resolve_feature(ch, cache, FEAT_FN_INVERSION_V2)
        .or_else(|_| resolve_feature(ch, cache, FEAT_FN_INVERSION_LEGACY))?;
    fap_call(ch, cache, idx, 0x01, &[val], DEFAULT_TIMEOUT_MS)?;
    Ok(())
}

pub fn set_game_mode(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    enabled: bool,
) -> Result<(), HidppError> {
    let idx = match resolve_feature(ch, cache, FEAT_DISABLE_KEYS) {
        Ok(idx) => idx,
        Err(HidppError::FeatureNotSupported(_)) => {
            let (idx, supported, current) = game_masks(ch, cache)?;
            let mask = if enabled {
                current | supported
            } else {
                current & !supported
            };
            fap_call(ch, cache, idx, 2, &[mask], DEFAULT_TIMEOUT_MS)?;
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    if enabled {
        // Disable Left GUI (0xE3), Right GUI (0xE7), and Application/Menu (0x65)
        fap_call(
            ch,
            cache,
            idx,
            0x01,
            &[0xE3, 0xE7, 0x65],
            DEFAULT_TIMEOUT_MS,
        )?;
    } else {
        // Function 0x03 (`disableAllKeys` / clear disabled list) or Function 0x02 (`enableKeys`)
        if fap_call(ch, cache, idx, 0x03, &[], DEFAULT_TIMEOUT_MS).is_err() {
            fap_call(
                ch,
                cache,
                idx,
                0x02,
                &[0xE3, 0xE7, 0x65],
                DEFAULT_TIMEOUT_MS,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::protocol::HidppPacket;

    struct Keyboard {
        supported: u8,
        disabled: u8,
    }
    impl HidppChannel for Keyboard {
        fn channel_id(&self) -> &str {
            "keyboard"
        }
        fn supports_short_reports(&self) -> bool {
            false
        }
        fn drain_notifications(&mut self) -> Vec<HidppPacket> {
            vec![]
        }
        fn transact(&mut self, req: &HidppPacket, _: u32) -> Result<HidppPacket, HidppError> {
            let value = match (req.sub_id, req.function_id()) {
                (0, 0) => match &req.payload[..2] {
                    [0x45, 0x21] => 7,
                    [0x81, 0x01] => 8,
                    _ => 0,
                },
                (7, 0) => self.supported,
                (7, 1) => self.disabled,
                (7, 2) => {
                    self.disabled = req.payload[0];
                    0
                }
                (8, 0 | 1 | 2 | 4) => 2,
                _ => panic!("unexpected keyboard request"),
            };
            Ok(HidppPacket::new_long(1, req.sub_id, req.address, &[value]))
        }
    }
    #[test]
    fn game_mode_fallback_preserves_other_bits() {
        for supported in [0x18, 0x10, 0x08] {
            let mut ch = Keyboard {
                supported,
                disabled: 1,
            };
            let mut cache = FeatureCache::new(1, (2, 0));
            for enabled in [true, false] {
                set_game_mode(&mut ch, &mut cache, enabled).unwrap();
                assert_eq!(ch.disabled, if enabled { supported | 1 } else { 1 });
                assert_eq!(
                    query_keyboard_features(&mut ch, &mut cache)
                        .unwrap()
                        .game_mode_enabled,
                    Some(enabled)
                );
            }
        }
    }
    #[test]
    fn onboard_v2_fallback() {
        let mut ch = Keyboard {
            supported: 0,
            disabled: 0,
        };
        let mut cache = FeatureCache::new(1, (2, 0));
        assert_eq!(
            query_onboard_profiles(&mut ch, &mut cache).unwrap().mode,
            OnboardMode::SoftwareControl
        );
        set_onboard_mode_and_slot(&mut ch, &mut cache, OnboardMode::SoftwareControl, 1).unwrap();
    }
}
