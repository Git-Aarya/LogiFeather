use crate::hid::features::{fap_call, resolve_feature, DEFAULT_TIMEOUT_MS};
use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError};
use crate::types::{HapticState, HapticWaveform};

/// HID++ 2.0 Feature `0x19B0`: `HAPTIC` (Logitech MX Master 4 Haptic Sense Panel & Tactile Engine)
pub const FEAT_HAPTIC: u16 = 0x19B0;

pub fn query_haptic(ch: &mut dyn HidppChannel, cache: &mut FeatureCache) -> Option<HapticState> {
    let idx = resolve_feature(ch, cache, FEAT_HAPTIC).ok()?;

    // Function 0x01 (`getLevel` / `getConfig`): typically returns `[flags_or_enabled, level]`
    // Fallback to Function 0x02 if firmware indexes capabilities at 0x00 & 0x01.
    if let Ok(resp) = fap_call(ch, cache, idx, 0x01, &[], DEFAULT_TIMEOUT_MS) {
        let b0 = resp.payload.first().copied().unwrap_or(1);
        let b1 = resp.payload.get(1).copied().unwrap_or(50);
        let (enabled, level) = if b0 <= 1 && (b1 <= 100) {
            let en = (b0 & 0x01) != 0;
            (en, if en && b1 == 0 { 50 } else { b1.clamp(0, 100) })
        } else {
            let lvl = b0.clamp(0, 100);
            (lvl > 0, lvl)
        };
        return Some(HapticState {
            supported: true,
            enabled,
            level,
        });
    }

    Some(HapticState {
        supported: true,
        enabled: true,
        level: 50,
    })
}

pub fn set_haptic_level(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    enabled: bool,
    level: u8,
) -> Result<(), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_HAPTIC)?;
    let clamped = level.clamp(0, 100);
    // Solaar `0x19B0` write level: function `0x02` (`[enabled_bit, level]` where disabled writes `[0x00, 50]` or `[0x01, clamped]`)
    let payload = if !enabled || clamped == 0 {
        [0x00, 50]
    } else {
        [0x01, clamped]
    };
    if fap_call(ch, cache, idx, 0x02, &payload, DEFAULT_TIMEOUT_MS).is_err() {
        fap_call(
            ch,
            cache,
            idx,
            0x02,
            &[if enabled { clamped } else { 0 }],
            DEFAULT_TIMEOUT_MS,
        )?;
    }
    Ok(())
}

pub fn play_haptic_waveform(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    waveform: HapticWaveform,
) -> Result<(), HidppError> {
    let idx = resolve_feature(ch, cache, FEAT_HAPTIC)?;
    let wid = waveform.id();
    // Function 0x04 (`playWaveform(wid)`), with fallback to `0x03` across firmware revisions
    if fap_call(ch, cache, idx, 0x04, &[wid], DEFAULT_TIMEOUT_MS).is_err() {
        fap_call(ch, cache, idx, 0x03, &[wid], DEFAULT_TIMEOUT_MS)?;
    }
    Ok(())
}
