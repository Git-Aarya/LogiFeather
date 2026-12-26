pub mod battery;
pub mod haptic;
pub mod keyboard;
pub mod mouse;
pub mod onboard;
pub mod pairing;
pub mod reprog;
pub mod root;

use crate::hid::protocol::{FeatureCache, HidppChannel, HidppError, HidppPacket};

pub const DEFAULT_TIMEOUT_MS: u32 = 1200;

/// Helper to send a HID++ 2.0 FAP command using `FeatureCache`.
/// Always uses 20-byte `0x11` long packets so Logi Bolt (`0xC548`), modern LIGHTSPEED (`0xC547`),
/// Bluetooth, Unifying, and USB devices all accept the frame (`HIDPP_QUIRK_MISSING_SHORT_REPORTS`).
pub fn fap_call(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    feature_index: u8,
    function_id: u8,
    params: &[u8],
    timeout_ms: u32,
) -> Result<HidppPacket, HidppError> {
    let sw_id = cache.alloc_sw_id();
    let pkt = HidppPacket::new_fap_long(
        cache.device_index,
        feature_index,
        function_id,
        sw_id,
        params,
    );
    ch.transact(&pkt, timeout_ms)
}

/// Resolves `feature_id` (checking cache first, otherwise querying `IRoot 0x0000`) and returns its `feature_index`.
pub fn resolve_feature(
    ch: &mut dyn HidppChannel,
    cache: &mut FeatureCache,
    feature_id: u16,
) -> Result<u8, HidppError> {
    if let Some(idx) = cache.get_index(feature_id) {
        return Ok(idx);
    }
    if cache.protocol.0 < 2 {
        return Err(HidppError::FeatureNotSupported(feature_id));
    }
    let hi = (feature_id >> 8) as u8;
    let lo = (feature_id & 0xFF) as u8;
    let resp = fap_call(ch, cache, 0x00, 0x00, &[hi, lo, 0x00], DEFAULT_TIMEOUT_MS)?;
    let idx = resp.payload.first().copied().unwrap_or(0);
    if idx == 0 {
        Err(HidppError::FeatureNotSupported(feature_id))
    } else {
        cache.insert(feature_id, idx);
        Ok(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestChannel {
        requests: Vec<HidppPacket>,
    }

    impl HidppChannel for TestChannel {
        fn channel_id(&self) -> &str {
            "test"
        }

        fn supports_short_reports(&self) -> bool {
            false
        }

        fn transact(&mut self, req: &HidppPacket, _: u32) -> Result<HidppPacket, HidppError> {
            assert_eq!((req.device_index, req.sub_id, req.function_id()), (1, 0, 0));
            self.requests.push(req.clone());
            let index = if req.payload[..2] == [0x10, 0x04] {
                7
            } else {
                0
            };
            Ok(HidppPacket::new_long(1, 0, req.address, &[index]))
        }

        fn drain_notifications(&mut self) -> Vec<HidppPacket> {
            Vec::new()
        }
    }

    #[test]
    fn root_lookup_caches_supported_features_in_both_directions() {
        let mut channel = TestChannel::default();
        let mut cache = FeatureCache::new(1, (2, 0));
        for _ in 0..2 {
            assert_eq!(
                resolve_feature(&mut channel, &mut cache, 0x1004).unwrap(),
                7
            );
        }
        assert_eq!(channel.requests.len(), 1);
        assert_eq!(cache.get_feature_id(7), Some(0x1004));
        assert!(matches!(
            resolve_feature(&mut channel, &mut cache, 0x2201),
            Err(HidppError::FeatureNotSupported(0x2201))
        ));
        assert_eq!(cache.get_feature_id(0), Some(0));
    }
}
