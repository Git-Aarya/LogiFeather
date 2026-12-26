use std::collections::HashMap;
use std::fmt;

pub const REPORT_ID_SHORT: u8 = 0x10;
pub const REPORT_ID_LONG: u8 = 0x11;
pub const REPORT_ID_VERY_LONG: u8 = 0x12;

pub const SHORT_PACKET_LEN: usize = 7;
pub const LONG_PACKET_LEN: usize = 20;
pub const VERY_LONG_PACKET_LEN: usize = 64;

pub const DEVICE_INDEX_RECEIVER: u8 = 0xFF;
pub const DEVICE_INDEX_DIRECT: u8 = 0xFF;

pub const RAP_SUB_ID_SET_REGISTER_SHORT: u8 = 0x80;
pub const RAP_SUB_ID_GET_REGISTER_SHORT: u8 = 0x81;
pub const RAP_SUB_ID_SET_REGISTER_LONG: u8 = 0x82;
pub const RAP_SUB_ID_GET_REGISTER_LONG: u8 = 0x83;
pub const RAP_SUB_ID_ERROR: u8 = 0x8F;
pub const FAP_ERROR_FEATURE_INDEX: u8 = 0xFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HidppError {
    Io(String),
    SharingViolation(String),
    Timeout,
    DeviceOffline,
    FeatureNotSupported(u16),
    Hidpp10 {
        sub_id: u8,
        register: u8,
        code: u8,
    },
    Hidpp20 {
        feature_index: u8,
        function_sw: u8,
        code: u8,
    },
    MalformedPacket(String),
}

impl fmt::Display for HidppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "HID I/O error: {msg}"),
            Self::SharingViolation(msg) => write!(f, "HID sharing conflict: {msg}"),
            Self::Timeout => write!(f, "HID++ response timed out"),
            Self::DeviceOffline => write!(f, "Device is offline or asleep"),
            Self::FeatureNotSupported(fid) => write!(f, "HID++ feature 0x{fid:04X} not supported"),
            Self::Hidpp10 {
                sub_id,
                register,
                code,
            } => write!(
                f,
                "HID++ 1.0 error 0x{code:02X} (sub_id=0x{sub_id:02X}, reg=0x{register:02X})"
            ),
            Self::Hidpp20 {
                feature_index,
                function_sw,
                code,
            } => write!(
                f,
                "HID++ 2.0 error 0x{code:02X} (feat_idx=0x{feature_index:02X}, fn_sw=0x{function_sw:02X})"
            ),
            Self::MalformedPacket(msg) => write!(f, "Malformed HID++ packet: {msg}"),
        }
    }
}

impl std::error::Error for HidppError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidppPacket {
    pub report_id: u8,
    pub device_index: u8,
    pub sub_id: u8,
    pub address: u8,
    pub payload: Vec<u8>,
}

impl HidppPacket {
    /// Constructs a 7-byte short HID++ packet (3 payload bytes).
    pub fn new_short(device_index: u8, sub_id: u8, address: u8, params: &[u8]) -> Self {
        let mut payload = vec![0u8; 3];
        let copy_len = params.len().min(3);
        payload[..copy_len].copy_from_slice(&params[..copy_len]);
        Self {
            report_id: REPORT_ID_SHORT,
            device_index,
            sub_id,
            address,
            payload,
        }
    }

    /// Constructs a 20-byte long HID++ packet (16 payload bytes).
    pub fn new_long(device_index: u8, sub_id: u8, address: u8, params: &[u8]) -> Self {
        let mut payload = vec![0u8; 16];
        let copy_len = params.len().min(16);
        payload[..copy_len].copy_from_slice(&params[..copy_len]);
        Self {
            report_id: REPORT_ID_LONG,
            device_index,
            sub_id,
            address,
            payload,
        }
    }

    /// Constructs a HID++ 2.0 FAP request packet (automatically choosing short or long).
    pub fn new_fap(
        device_index: u8,
        feature_index: u8,
        function_id: u8,
        sw_id: u8,
        params: &[u8],
    ) -> Self {
        let address = ((function_id & 0x0F) << 4) | (sw_id & 0x0F);
        if params.len() <= 3 {
            Self::new_short(device_index, feature_index, address, params)
        } else {
            Self::new_long(device_index, feature_index, address, params)
        }
    }

    /// Constructs a forced 20-byte long HID++ 2.0 FAP request (required for BLE and long-only collections).
    pub fn new_fap_long(
        device_index: u8,
        feature_index: u8,
        function_id: u8,
        sw_id: u8,
        params: &[u8],
    ) -> Self {
        let address = ((function_id & 0x0F) << 4) | (sw_id & 0x0F);
        Self::new_long(device_index, feature_index, address, params)
    }

    pub fn function_id(&self) -> u8 {
        (self.address >> 4) & 0x0F
    }

    pub fn sw_id(&self) -> u8 {
        self.address & 0x0F
    }

    pub fn is_notification(&self) -> bool {
        // The address in receiver link reports is not a FAP software ID.
        matches!(self.sub_id, 0x41 | 0x42)
            || (self.device_index == 255 && matches!(self.sub_id, 0x4a | 0x4d..=0x4f | 0x53 | 0x54))
            || self.sw_id() == 0
    }

    /// Serializes into a standard HID report buffer (`7`, `20`, or `64` bytes).
    pub fn to_hid_bytes(&self) -> Vec<u8> {
        let total_len = match self.report_id {
            REPORT_ID_SHORT => SHORT_PACKET_LEN,
            REPORT_ID_VERY_LONG => VERY_LONG_PACKET_LEN,
            _ => LONG_PACKET_LEN,
        };
        let mut buf = vec![0u8; total_len];
        buf[0] = self.report_id;
        buf[1] = self.device_index;
        buf[2] = self.sub_id;
        buf[3] = self.address;
        let max_payload = total_len - 4;
        let copy_len = self.payload.len().min(max_payload);
        buf[4..4 + copy_len].copy_from_slice(&self.payload[..copy_len]);
        buf
    }

    /// Converts a short packet to a 20-byte long HID report (for devices/transports that only accept `0x11`).
    pub fn to_long_hid_bytes(&self) -> [u8; LONG_PACKET_LEN] {
        let mut buf = [0u8; LONG_PACKET_LEN];
        buf[0] = REPORT_ID_LONG;
        buf[1] = self.device_index;
        buf[2] = self.sub_id;
        buf[3] = self.address;
        let copy_len = self.payload.len().min(16);
        buf[4..4 + copy_len].copy_from_slice(&self.payload[..copy_len]);
        buf
    }

    /// Parses a standard HID report buffer (`0x10`, `0x11`, or `0x12`).
    pub fn from_hid_bytes(raw: &[u8]) -> Result<Self, HidppError> {
        if raw.len() < 4 {
            return Err(HidppError::MalformedPacket(format!(
                "packet too short: {} bytes",
                raw.len()
            )));
        }
        let report_id = raw[0];
        let expected_payload = match report_id {
            REPORT_ID_SHORT => 3,
            REPORT_ID_LONG => 16,
            REPORT_ID_VERY_LONG => 60,
            other => {
                return Err(HidppError::MalformedPacket(format!(
                    "unexpected report id 0x{other:02X}"
                )));
            }
        };
        if raw.len() < 4 + expected_payload {
            return Err(HidppError::MalformedPacket(format!(
                "report 0x{report_id:02X} truncated at {} bytes",
                raw.len()
            )));
        }
        Ok(Self {
            report_id,
            device_index: raw[1],
            sub_id: raw[2],
            address: raw[3],
            payload: raw[4..4 + expected_payload].to_vec(),
        })
    }
}

/// BLE Direct GATT (`00010001-0000-1000-8000-011f2000046d`) wire format variant negotiated at connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BleGattFraming {
    /// 19 bytes: `[device_index (0xFF), feat_idx, fn_sw, p0..p15]` (no leading `0x11` report ID).
    NoReportId19,
    /// 18/19 bytes without report ID or device index: `[feat_idx, fn_sw, p0..p16]`.
    BareFap18,
    /// 20 bytes: `[0x11, device_index (0xFF), feat_idx, fn_sw, p0..p15]`.
    FullReport20,
}

impl BleGattFraming {
    pub fn encode(self, pkt: &HidppPacket) -> Vec<u8> {
        let long = pkt.to_long_hid_bytes();
        match self {
            Self::NoReportId19 => long[1..LONG_PACKET_LEN].to_vec(),
            Self::BareFap18 => {
                let mut v = vec![0u8; 19];
                v[0] = pkt.sub_id;
                v[1] = pkt.address;
                let copy_len = pkt.payload.len().min(16);
                v[2..2 + copy_len].copy_from_slice(&pkt.payload[..copy_len]);
                v
            }
            Self::FullReport20 => long.to_vec(),
        }
    }

    pub fn decode(self, raw: &[u8]) -> Result<HidppPacket, HidppError> {
        if raw.is_empty() {
            return Err(HidppError::MalformedPacket("empty BLE GATT frame".into()));
        }
        match self {
            Self::FullReport20 => HidppPacket::from_hid_bytes(raw),
            Self::NoReportId19 => {
                if raw.len() == LONG_PACKET_LEN
                    && (raw[0] == REPORT_ID_LONG || raw[0] == REPORT_ID_SHORT)
                {
                    return HidppPacket::from_hid_bytes(raw);
                }
                if raw.len() < 3 {
                    return Err(HidppError::MalformedPacket(format!(
                        "BLE frame too short: {} bytes",
                        raw.len()
                    )));
                }
                let mut payload = vec![0u8; 16];
                let avail = (raw.len() - 3).min(16);
                payload[..avail].copy_from_slice(&raw[3..3 + avail]);
                Ok(HidppPacket {
                    report_id: REPORT_ID_LONG,
                    device_index: raw[0],
                    sub_id: raw[1],
                    address: raw[2],
                    payload,
                })
            }
            Self::BareFap18 => {
                if raw.len() < 2 {
                    return Err(HidppError::MalformedPacket(
                        "bare BLE frame < 2 bytes".into(),
                    ));
                }
                let mut payload = vec![0u8; 16];
                let avail = (raw.len() - 2).min(16);
                payload[..avail].copy_from_slice(&raw[2..2 + avail]);
                Ok(HidppPacket {
                    report_id: REPORT_ID_LONG,
                    device_index: DEVICE_INDEX_DIRECT,
                    sub_id: raw[0],
                    address: raw[1],
                    payload,
                })
            }
        }
    }
}

/// Checks if `resp` matches an in-flight request `req` (either normal response or matching error frame).
pub fn classify_response(req: &HidppPacket, resp: &HidppPacket) -> Option<Result<(), HidppError>> {
    // Allow direct devices that remap 0xFF <-> 0x01 or exact device_index match.
    let same_dev = resp.device_index == req.device_index
        || (req.device_index == DEVICE_INDEX_DIRECT && resp.device_index == 0x01)
        || (req.device_index == 0x01 && resp.device_index == DEVICE_INDEX_DIRECT);
    if !same_dev {
        return None;
    }

    // HID++ 1.0 RAP error packet: [id, dev, 0x8F, failed_sub_id, failed_address, error_code, 0]
    if resp.sub_id == RAP_SUB_ID_ERROR
        && resp.address == req.sub_id
        && resp.payload.len() >= 2
        && resp.payload[0] == req.address
    {
        let code = resp.payload[1];
        // Device disconnected / connect fail on wireless receiver slot -> DeviceOffline
        if code == 0x04 || code == 0x08 {
            return Some(Err(HidppError::DeviceOffline));
        }
        return Some(Err(HidppError::Hidpp10 {
            sub_id: req.sub_id,
            register: req.address,
            code,
        }));
    }

    // HID++ 2.0 FAP error packet: [id, dev, 0xFF, failed_feat_idx, failed_fn_sw, error_code, ...]
    if resp.sub_id == FAP_ERROR_FEATURE_INDEX
        && resp.address == req.sub_id
        && resp.payload.len() >= 2
        && resp.payload[0] == req.address
    {
        return Some(Err(HidppError::Hidpp20 {
            feature_index: req.sub_id,
            function_sw: req.address,
            code: resp.payload[1],
        }));
    }

    // Standard matching response:
    // - For HID++ 1.0 RAP (`0x80..=0x83`): sub_id and register (`address`) echo back.
    // - For HID++ 2.0 FAP (`sub_id < 0x80`): feature_index (`sub_id`) and `(fn << 4) | sw_id` (`address`) echo back.
    if resp.sub_id == req.sub_id && resp.address == req.address {
        return Some(Ok(()));
    }

    None
}

pub trait HidppChannel: Send {
    fn channel_id(&self) -> &str;
    fn supports_short_reports(&self) -> bool;
    /// Sends a request and waits for its correlated response, buffering any interleaved notifications.
    fn transact(&mut self, req: &HidppPacket, timeout_ms: u32) -> Result<HidppPacket, HidppError>;
    /// Non-blocking drain of any asynchronous notification packets (`sw_id == 0`).
    fn drain_notifications(&mut self) -> Vec<HidppPacket>;
}

/// Per-device feature table (`feature_id -> feature_index`) + rotating `sw_id`.
#[derive(Debug, Clone)]
pub struct FeatureCache {
    pub device_index: u8,
    pub protocol: (u8, u8),
    by_feature_id: HashMap<u16, u8>,
    by_feature_index: HashMap<u8, u16>,
    next_sw_id: u8,
    pub(super) lighting_effects: Vec<Vec<u16>>,
}

impl FeatureCache {
    pub fn new(device_index: u8, protocol: (u8, u8)) -> Self {
        let mut by_feature_id = HashMap::new();
        let mut by_feature_index = HashMap::new();
        by_feature_id.insert(0x0000, 0x00);
        by_feature_index.insert(0x00, 0x0000);
        Self {
            device_index,
            protocol,
            by_feature_id,
            by_feature_index,
            next_sw_id: 0x09,
            lighting_effects: Vec::new(),
        }
    }

    pub fn alloc_sw_id(&mut self) -> u8 {
        let id = self.next_sw_id;
        self.next_sw_id = if self.next_sw_id >= 0x0E {
            0x08
        } else {
            self.next_sw_id + 1
        };
        id
    }

    pub fn insert(&mut self, feature_id: u16, feature_index: u8) {
        if feature_index != 0 || feature_id == 0 {
            self.by_feature_id.insert(feature_id, feature_index);
            self.by_feature_index.insert(feature_index, feature_id);
        }
    }

    pub fn get_index(&self, feature_id: u16) -> Option<u8> {
        self.by_feature_id.get(&feature_id).copied()
    }

    pub fn get_feature_id(&self, feature_index: u8) -> Option<u16> {
        self.by_feature_index.get(&feature_index).copied()
    }

    pub fn all_sorted(&self) -> Vec<(u16, u8)> {
        let mut list: Vec<(u16, u8)> = self
            .by_feature_id
            .iter()
            .map(|(&fid, &idx)| (fid, idx))
            .collect();
        list.sort_by_key(|&(_, idx)| idx);
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_reports_survive_nonzero_address_nibbles() {
        assert!(HidppPacket::new_short(1, 0x41, 0x04, &[0, 0, 0]).is_notification());
        assert!(HidppPacket::new_short(1, 0x42, 0x01, &[0, 0, 0]).is_notification());
        assert!(!HidppPacket::new_fap(1, 2, 1, 9, &[]).is_notification());
    }

    #[test]
    fn short_packet_roundtrip() {
        let pkt = HidppPacket::new_fap(0x01, 0x05, 0x01, 0x0A, &[0xAA, 0xBB]);
        assert_eq!(pkt.report_id, REPORT_ID_SHORT);
        assert_eq!(pkt.function_id(), 0x01);
        assert_eq!(pkt.sw_id(), 0x0A);
        let bytes = pkt.to_hid_bytes();
        assert_eq!(bytes, vec![0x10, 0x01, 0x05, 0x1A, 0xAA, 0xBB, 0x00]);
        let decoded = HidppPacket::from_hid_bytes(&bytes).expect("valid short packet");
        assert_eq!(decoded, pkt);
    }

    #[test]
    fn long_packet_roundtrip() {
        let params = [1, 2, 3, 4, 5, 6];
        let pkt = HidppPacket::new_fap(0xFF, 0x09, 0x03, 0x0C, &params);
        assert_eq!(pkt.report_id, REPORT_ID_LONG);
        let bytes = pkt.to_hid_bytes();
        assert_eq!(bytes.len(), LONG_PACKET_LEN);
        assert_eq!(bytes[0], 0x11);
        assert_eq!(bytes[1], 0xFF);
        assert_eq!(bytes[2], 0x09);
        assert_eq!(bytes[3], 0x3C);
        assert_eq!(&bytes[4..10], &params);
        let decoded = HidppPacket::from_hid_bytes(&bytes).expect("valid long packet");
        assert_eq!(decoded, pkt);
    }

    #[test]
    fn ble_gatt_19_byte_framing_roundtrip() {
        let pkt = HidppPacket::new_fap_long(0xFF, 0x00, 0x01, 0x0A, &[0x00, 0x00, 0x5A]);
        let wire = BleGattFraming::NoReportId19.encode(&pkt);
        assert_eq!(wire.len(), 19);
        assert_eq!(&wire[0..6], &[0xFF, 0x00, 0x1A, 0x00, 0x00, 0x5A]);
        let decoded = BleGattFraming::NoReportId19
            .decode(&wire)
            .expect("decode ble 19");
        assert_eq!(decoded.device_index, 0xFF);
        assert_eq!(decoded.sub_id, 0x00);
        assert_eq!(decoded.address, 0x1A);
        assert_eq!(decoded.payload[2], 0x5A);
    }

    #[test]
    fn error_classification_hidpp10_and_20() {
        let req = HidppPacket::new_fap(0x01, 0x00, 0x01, 0x09, &[0, 0, 0x42]);
        let err10 = HidppPacket::new_short(0x01, 0x8F, 0x00, &[0x19, 0x01, 0x00]);
        assert!(matches!(
            classify_response(&req, &err10),
            Some(Err(HidppError::Hidpp10 { code: 0x01, .. }))
        ));

        let err_offline = HidppPacket::new_short(0x01, 0x8F, 0x00, &[0x19, 0x04, 0x00]);
        assert!(matches!(
            classify_response(&req, &err_offline),
            Some(Err(HidppError::DeviceOffline))
        ));

        let req20 = HidppPacket::new_fap(0x01, 0x07, 0x02, 0x0B, &[1]);
        let err20 = HidppPacket::new_long(0x01, 0xFF, 0x07, &[0x2B, 0x02]);
        assert!(matches!(
            classify_response(&req20, &err20),
            Some(Err(HidppError::Hidpp20 {
                feature_index: 0x07,
                code: 0x02,
                ..
            }))
        ));
    }
}
