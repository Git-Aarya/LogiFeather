use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::{
    DisabledKeysState, KeyboardFeaturesState, LightingProtocol, LightingState, OnboardMode,
    OnboardProfileState, PerKeyColors, PerKeyLightingState, RgbEffectKind,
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

    let rgb_effects = resolve_feature(ch, cache, FEAT_RGB_EFFECTS);
    let modern = rgb_effects.is_ok();
    if let Ok(idx) = rgb_effects.or_else(|_| resolve_feature(ch, cache, FEAT_COLOR_LED_EFFECTS)) {
        // Firmware numbers effects independently for each cluster. Cache the
        // ordinal-to-effect tables so animation frames need no discovery traffic.
        if cache.lighting_effects.is_empty() {
            let info = fap_call(ch, cache, idx, 0, &[255, 255, 0], DEFAULT_TIMEOUT_MS)?;
            let zones = *info
                .payload
                .get(if modern { 2 } else { 0 })
                .ok_or_else(|| HidppError::MalformedPacket("Missing RGB zones".into()))?;
            let mut table = vec![];
            for zone in 0..zones.min(16) {
                let caps = fap_call(
                    ch,
                    cache,
                    idx,
                    if modern { 0 } else { 1 },
                    &[zone, 255, 0],
                    DEFAULT_TIMEOUT_MS,
                )?;
                let count = caps
                    .payload
                    .get(if modern { 4 } else { 3 })
                    .copied()
                    .unwrap_or(0);
                let mut ids = vec![];
                for ordinal in 0..count.min(32) {
                    let data = fap_call(
                        ch,
                        cache,
                        idx,
                        if modern { 0 } else { 2 },
                        &[zone, ordinal, 0],
                        DEFAULT_TIMEOUT_MS,
                    )?
                    .payload;
                    if data.len() < 4 || data[..2] != [zone, ordinal] {
                        return Err(HidppError::MalformedPacket(
                            "Invalid RGB effect descriptor".into(),
                        ));
                    }
                    ids.push(u16::from_be_bytes([data[2], data[3]]));
                }
                table.push(ids);
            }
            cache.lighting_effects = table;
        }
        let candidates: &[u16] = match effect {
            RgbEffectKind::Off => &[0, 1],
            RgbEffectKind::Static
            | RgbEffectKind::ScreenSampler
            | RgbEffectKind::PerKey
            | RgbEffectKind::AudioVisualizer
            | RgbEffectKind::CustomAnimation => &[1],
            RgbEffectKind::Breathing => &[10, 2],
            RgbEffectKind::Ripple => &[11, 23],
            RgbEffectKind::Starlight => &[7, 10, 2, 1],
            RgbEffectKind::EchoPress => &[12, 11, 23, 1],
            RgbEffectKind::Cycle => &[3],
            RgbEffectKind::Wave => &[4],
        };
        let mut applied = false;
        for zone in 0..cache.lighting_effects.len() {
            let ids = &cache.lighting_effects[zone];
            let Some((id, ordinal)) = candidates
                .iter()
                .find_map(|&id| ids.iter().position(|v| *v == id).map(|pos| (id, pos)))
            else {
                continue;
            };
            if !applied {
                if modern {
                    fap_call(ch, cache, idx, 5, &[1, 3, 5], DEFAULT_TIMEOUT_MS)?;
                    let _ = fap_call(ch, cache, idx, 8, &[1, 1, 0], 200);
                } else {
                    let _ = fap_call(ch, cache, idx, 8, &[1, 0, 0], 180);
                }
            }
            let mut packet = [0u8; 16];
            packet[0] = zone as u8;
            packet[1] = ordinal as u8;
            if matches!(id, 1 | 2 | 7 | 10 | 11 | 12 | 23) && effect != RgbEffectKind::Off {
                packet[2..5].copy_from_slice(&scaled_rgb);
            }
            match id {
                2 => packet[5] = clamped_speed as u8,
                3 => packet[7..10].copy_from_slice(&[p_hi, p_lo, bright]),
                4 => packet[8..10].copy_from_slice(&[p_hi, p_lo]),
                10 => {
                    packet[2..5].copy_from_slice(&rgb);
                    packet[5..7].copy_from_slice(&[p_hi, p_lo]);
                    packet[8] = bright;
                }
                11 => packet[7] = (period_ms / 100) as u8,
                23 => {
                    packet[5] = 255;
                    packet[9] = (period_ms / 100) as u8;
                }
                _ => {}
            }
            packet[12] = u8::from(modern);
            fap_call(
                ch,
                cache,
                idx,
                if modern { 1 } else { 3 },
                &packet,
                DEFAULT_TIMEOUT_MS,
            )?;
            applied = true;
        }
        if !applied {
            return Err(HidppError::Io(
                "Lighting effect unavailable on this device".into(),
            ));
        }
        return Ok(if modern {
            LightingProtocol::RgbEffects8071
        } else {
            LightingProtocol::ColorLedEffects8070
        });
    }
    if matches!(
        effect,
        RgbEffectKind::Ripple | RgbEffectKind::PerKey | RgbEffectKind::ScreenSampler
    ) {
        return Err(HidppError::FeatureNotSupported(FEAT_RGB_EFFECTS));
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
    let target = if mode == OnboardMode::OnboardMemory {
        if cache.get_index(FEAT_ONBOARD_PROFILES) == Some(idx) {
            Some(super::onboard::sector_for_slot(ch, cache, slot)?)
        } else {
            return Err(HidppError::FeatureNotSupported(FEAT_ONBOARD_PROFILES));
        }
    } else {
        None
    };
    fap_call(
        ch,
        cache,
        idx,
        1,
        &[if target.is_some() { 1 } else { 2 }],
        DEFAULT_TIMEOUT_MS,
    )?;
    if let Some(sector) = target {
        fap_call(ch, cache, idx, 3, &sector.to_be_bytes(), DEFAULT_TIMEOUT_MS)?;
    }
    Ok(())
}

fn key_masks(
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
    let supported = read_mask(0)? & 0x1f;
    if supported == 0 {
        return Err(HidppError::FeatureNotSupported(FEAT_KEYBOARD_DISABLE_KEYS));
    }
    Ok((idx, supported, read_mask(1)?))
}

fn game_masks(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Result<(u8, u8, u8), HidppError> {
    let (idx, supported, current) = key_masks(ch, cache)?;
    let game = supported & 0x18;
    if game == 0 {
        return Err(HidppError::FeatureNotSupported(FEAT_KEYBOARD_DISABLE_KEYS));
    }
    Ok((idx, game, current))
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

const KEY_RGB: u16 = 0x8081;
// 0x8081 numbers LEDs independently of USB keyboard usages.
// Exclude logo and vendor zones that cannot be represented by a keyboard usage.
fn key_zone(usage: u8) -> Option<u8> {
    match usage {
        4..=0x67 => Some(usage - 3),
        0xe0..=0xe7 => Some(usage - 120),
        _ => None,
    }
}

pub fn key_map(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) -> Option<PerKeyLightingState> {
    let idx = cache.get_index(KEY_RGB)?;
    let mut bitmap = Vec::new();
    for page in 0..3 {
        let r = fap_call(ch, cache, idx, 0, &[0, page], DEFAULT_TIMEOUT_MS).ok()?;
        bitmap.extend_from_slice(r.payload.get(2..16)?);
    }
    let supported_keys: Vec<_> = (4..=0xe7u8)
        .filter(|&usage| {
            key_zone(usage).is_some_and(|k| bitmap[k as usize / 8] & (1 << (k % 8)) != 0)
        })
        .collect();
    (!supported_keys.is_empty()).then_some(PerKeyLightingState {
        supported_keys,
        colors: None,
    })
}
pub fn paint(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    keys: &[u8],
    colors: &PerKeyColors,
    base: [u8; 3],
    brightness: u8,
) -> Result<LightingProtocol, HidppError> {
    if colors.keys().any(|k| !keys.contains(k)) {
        return Err(HidppError::Io("Unsupported lighting key".into()));
    }
    let idx = resolve_feature(ch, cache, KEY_RGB)?;
    let protocol = set_lighting(ch, cache, RgbEffectKind::Static, base, brightness, 5)?;
    write_keys(ch, cache, idx, keys, colors, base, brightness)?;
    Ok(protocol)
}

pub(in crate::hid) fn write_keys(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    idx: u8,
    keys: &[u8],
    colors: &PerKeyColors,
    base: [u8; 3],
    brightness: u8,
) -> Result<(), HidppError> {
    for batch in keys.chunks(4) {
        let mut frame = [0u8; 16];
        for (led, key) in frame.chunks_exact_mut(4).zip(batch) {
            led[0] =
                key_zone(*key).ok_or_else(|| HidppError::Io("Unknown lighting usage".into()))?;
            led[1..].copy_from_slice(
                &colors
                    .get(key)
                    .unwrap_or(&base)
                    .map(|x| (x as u16 * brightness.min(100) as u16 / 100) as u8),
            );
        }
        fap_call(
            ch,
            cache,
            idx,
            1,
            &frame[..batch.len() * 4],
            DEFAULT_TIMEOUT_MS,
        )?;
    }
    fap_call(ch, cache, idx, 7, &[0], DEFAULT_TIMEOUT_MS)?;
    Ok(())
}

fn mask_keys(mask: u8) -> Vec<u8> {
    [
        (1, 0x39),
        (2, 0x53),
        (4, 0x47),
        (8, 0x49),
        (16, 0xe3),
        (16, 0xe7),
    ]
    .into_iter()
    .filter_map(|(bit, k)| (bit & mask != 0).then_some(k))
    .collect()
}
pub fn disabled_keys(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
) -> Option<DisabledKeysState> {
    if let Some(i) = cache.get_index(FEAT_DISABLE_KEYS) {
        let max_keys = *fap_call(ch, cache, i, 0, &[], DEFAULT_TIMEOUT_MS)
            .ok()?
            .payload
            .first()?;
        return Some(DisabledKeysState {
            max_keys,
            selectable: None,
            disabled: vec![],
        });
    }
    cache.get_index(FEAT_KEYBOARD_DISABLE_KEYS)?;
    let (_, supported, current) = key_masks(ch, cache).ok()?;
    let keys = mask_keys(supported);
    Some(DisabledKeysState {
        max_keys: keys.len() as u8,
        selectable: Some(keys),
        disabled: mask_keys(current & supported),
    })
}
pub fn replace_keys(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    keys: &[u8],
) -> Result<DisabledKeysState, HidppError> {
    let mut state =
        disabled_keys(ch, cache).ok_or(HidppError::FeatureNotSupported(FEAT_DISABLE_KEYS))?;
    let mut keys = keys.to_vec();
    keys.sort_unstable();
    keys.dedup();
    if keys.contains(&0)
        || keys.len() > state.max_keys as usize
        || state
            .selectable
            .as_ref()
            .is_some_and(|s| keys.iter().any(|k| !s.contains(k)))
    {
        return Err(HidppError::Io("Unsupported disabled key selection".into()));
    }
    if let Some(idx) = cache.get_index(FEAT_DISABLE_KEYS) {
        fap_call(ch, cache, idx, 3, &[], DEFAULT_TIMEOUT_MS)?;
        for batch in keys.chunks(16) {
            fap_call(ch, cache, idx, 1, batch, DEFAULT_TIMEOUT_MS)?;
        }
        state.disabled = keys;
    } else {
        let (idx, supported, current) = key_masks(ch, cache)?;
        let mask = keys.iter().fold(0, |m, k| {
            m | match k {
                0x39 => 1,
                0x53 => 2,
                0x47 => 4,
                0x49 => 8,
                _ => 16,
            }
        });
        fap_call(
            ch,
            cache,
            idx,
            2,
            &[(current & !supported) | mask],
            DEFAULT_TIMEOUT_MS,
        )?;
        state.disabled = mask_keys(mask);
    }
    Ok(state)
}

// Copy only a tiny downsampled frame. No bitmap or desktop handle survives the tick.
pub fn screen_color() -> Option<[u8; 3]> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe {
        let dc = GetDC(None);
        if dc.is_invalid() {
            return None;
        }
        let dst = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, 16, 9);
        let mut answer = None;
        if !dst.is_invalid() && !bmp.is_invalid() {
            let old = SelectObject(dst, bmp);
            SetStretchBltMode(dst, HALFTONE);
            if StretchBlt(
                dst,
                0,
                0,
                16,
                9,
                dc,
                0,
                0,
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
                SRCCOPY,
            )
            .as_bool()
            {
                let mut sums = [0u32; 3];
                for y in 0..9 {
                    for x in 0..16 {
                        let pixel = GetPixel(dst, x, y).0.to_le_bytes();
                        for i in 0..3 {
                            sums[i] += pixel[i] as u32;
                        }
                    }
                }
                answer = Some(sums.map(|v| (v / 144) as u8));
            }
            SelectObject(dst, old);
        }
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(dst);
        ReleaseDC(None, dc);
        answer
    }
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
    fn exact_legacy_mask_preserves_reserved_bits() {
        let mut ch = Keyboard {
            supported: 31,
            disabled: 0x80,
        };
        let mut cache = FeatureCache::new(1, (2, 0));
        cache.insert(FEAT_KEYBOARD_DISABLE_KEYS, 7);
        let state = replace_keys(&mut ch, &mut cache, &[0x39, 0x49, 0xe7]).unwrap();
        assert_eq!(ch.disabled, 0x99);
        assert_eq!(state.disabled, [0x39, 0x49, 0xe3, 0xe7]);
        assert!(replace_keys(&mut ch, &mut cache, &[0x65]).is_err());
        assert_eq!(ch.disabled, 0x99);
    }
    #[test]
    fn led_ordinals_are_not_usb_usages() {
        for (usage, zone) in [(4, 1), (40, 37), (58, 55), (224, 104), (231, 111)] {
            assert_eq!(key_zone(usage), Some(zone));
        }
        assert_eq!(key_zone(254), None);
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
