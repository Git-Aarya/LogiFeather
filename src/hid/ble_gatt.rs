use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use windows::core::GUID;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattCharacteristicProperties,
    GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus,
    GattDeviceService, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::{AsyncStatus, EventRegistrationToken, IAsyncOperation, TypedEventHandler};
use windows::Storage::Streams::{DataReader, DataWriter};

use crate::hid::protocol::{
    classify_response, BleGattFraming, HidppChannel, HidppError, HidppPacket, DEVICE_INDEX_DIRECT,
};
use crate::types::{BatteryInfo, BatterySource, ChargingState, LOGITECH_VID};

/// Logitech BLE Direct HID++ Service: `00010000-0000-1000-8000-011f2000046d`
pub const LOGI_BLE_HIDPP_SERVICE_UUID: GUID =
    GUID::from_u128(0x00010000_0000_1000_8000_011f2000046d);

/// Logitech BLE Direct HID++ Characteristic: `00010001-0000-1000-8000-011f2000046d`
pub const LOGI_BLE_HIDPP_CHAR_UUID: GUID =
    GUID::from_u128(0x00010001_0000_1000_8000_011f2000046d);

/// Standard Bluetooth SIG Battery Service `0x180F` and Battery Level Characteristic `0x2A19`
pub const BLE_BATTERY_SERVICE_UUID: GUID =
    GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
pub const BLE_BATTERY_LEVEL_CHAR_UUID: GUID =
    GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);

/// Standard Bluetooth SIG Device Information Service `0x180A` & PnP ID Characteristic `0x2A50`
pub const BLE_DEVINFO_SERVICE_UUID: GUID =
    GUID::from_u128(0x0000180a_0000_1000_8000_00805f9b34fb);
pub const BLE_PNP_ID_CHAR_UUID: GUID =
    GUID::from_u128(0x00002a50_0000_1000_8000_00805f9b34fb);

#[derive(Debug, Clone)]
pub struct DiscoveredBleDevice {
    pub device_info_id: String,
    pub ble_address: u64,
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub connected: bool,
    pub fallback_battery: Option<BatteryInfo>,
}

/// Parses Bluetooth SIG PnP ID (`0x2A50`) 7-byte payload: `[vendor_id_src, vid_lo, vid_hi, pid_lo, pid_hi, ver_lo, ver_hi]`.
pub fn parse_ble_pnp_id(bytes: &[u8]) -> Option<(u16, u16, u16)> {
    if bytes.len() < 7 {
        return None;
    }
    let vid = u16::from_le_bytes([bytes[1], bytes[2]]);
    let pid = u16::from_le_bytes([bytes[3], bytes[4]]);
    let ver = u16::from_le_bytes([bytes[5], bytes[6]]);
    Some((vid, pid, ver))
}

pub fn parse_ble_address_from_service_id(id: &str) -> Option<u64> {
    let upper = id.to_ascii_uppercase();
    // Look after `_DEV_` so we never match the 12-hex suffix of the GATT Service UUID (`011F2000046D`)!
    let search_slice = match upper.find("_DEV_") {
        Some(idx) => &upper[idx + 5..],
        None => upper.as_str(),
    };
    for token in search_slice.split(|c: char| !c.is_ascii_hexdigit()) {
        if token.len() == 12 && token != "011F2000046D" && token != "00805F9B34FB" {
            if let Ok(addr) = u64::from_str_radix(token, 16) {
                if addr != 0 {
                    return Some(addr);
                }
            }
        }
    }
    None
}

/// Fallback parser extracting `VID&02046D_PID&B042` from Windows BLE DeviceId strings.
pub fn parse_vid_pid_from_ble_id(id: &str) -> Option<(u16, u16)> {
    let upper = id.to_ascii_uppercase();
    let vid = if upper.contains("046D") {
        LOGITECH_VID
    } else {
        return None;
    };
    let pid_idx = upper.find("PID&")?;
    let hex_part = upper.get(pid_idx + 4..pid_idx + 8)?;
    let pid = u16::from_str_radix(hex_part, 16).ok()?;
    Some((vid, pid))
}

fn infer_ble_pid_from_name(name: &str) -> u16 {
    let lower = name.to_ascii_lowercase();
    if lower.contains("mx master 4") {
        0xB042
    } else if lower.contains("mx master 3s") {
        0xB034
    } else if lower.contains("mx master 3") {
        0xB023
    } else if lower.contains("mx keys s") {
        0xB378
    } else if lower.contains("mx keys mini") {
        0xB369
    } else if lower.contains("mx keys") {
        0xB35B
    } else if lower.contains("g515") {
        0xB384
    } else {
        0
    }
}

fn read_ibuffer_bytes(buffer: &windows::Storage::Streams::IBuffer) -> Result<Vec<u8>, HidppError> {
    let len = buffer.Length().map_err(|e| HidppError::Io(e.to_string()))? as usize;
    let reader =
        DataReader::FromBuffer(buffer).map_err(|e| HidppError::Io(format!("DataReader: {e}")))?;
    let mut bytes = vec![0u8; len];
    reader
        .ReadBytes(&mut bytes)
        .map_err(|e| HidppError::Io(format!("ReadBytes: {e}")))?;
    Ok(bytes)
}

fn wait_winrt_op<T: windows::core::RuntimeType>(
    op: IAsyncOperation<T>,
    timeout_ms: u64,
) -> Result<T, HidppError> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match op.Status() {
            Ok(AsyncStatus::Completed) => {
                return op
                    .GetResults()
                    .map_err(|e| HidppError::Io(format!("WinRT GetResults: {e}")));
            }
            Ok(AsyncStatus::Error) | Ok(AsyncStatus::Canceled) => {
                return Err(HidppError::Io("WinRT async operation failed".into()));
            }
            _ => {
                if Instant::now() >= deadline {
                    let _ = op.Cancel();
                    return Err(HidppError::Timeout);
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }
}

/// Enumerates currently connected Logitech Bluetooth Low Energy devices exposing BLE HID++ (`00010000-0000-1000-8000-011f2000046d`).
/// Uses `GattDeviceService::GetDeviceSelectorFromUuid` (which is a `DeviceInterface` AQS selector on Windows 10/11,
/// unlike `BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus` which requires `AssociationEndpoint`).
pub fn enumerate_logitech_ble_devices() -> Vec<DiscoveredBleDevice> {
    let mut found = Vec::new();
    let mut seen_addresses = std::collections::HashSet::new();

    let Ok(selector) = GattDeviceService::GetDeviceSelectorFromUuid(LOGI_BLE_HIDPP_SERVICE_UUID)
    else {
        return found;
    };
    let Ok(dev_infos) = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .map_err(|e| HidppError::Io(e.to_string()))
        .and_then(|op| wait_winrt_op(op, 1500))
    else {
        return found;
    };

    let count = dev_infos.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(info) = dev_infos.GetAt(i) else {
            continue;
        };
        let Ok(svc_id_hstr) = info.Id() else {
            continue;
        };
        let svc_id_str = svc_id_hstr.to_string_lossy();

        let Ok(gatt_svc) = GattDeviceService::FromIdAsync(&svc_id_hstr)
            .map_err(|e| HidppError::Io(e.to_string()))
            .and_then(|op| wait_winrt_op(op, 1200))
        else {
            continue;
        };

        let ble_dev_opt = parse_ble_address_from_service_id(&svc_id_str)
            .and_then(|mac| {
                BluetoothLEDevice::FromBluetoothAddressAsync(mac)
                    .map_err(|e| HidppError::Io(e.to_string()))
                    .and_then(|op| wait_winrt_op(op, 1200))
                    .ok()
            })
            .or_else(|| {
                gatt_svc
                    .Session()
                    .and_then(|s| s.DeviceId())
                    .and_then(|did| did.Id())
                    .and_then(|parent_id| BluetoothLEDevice::FromIdAsync(&parent_id))
                    .map_err(|e| HidppError::Io(e.to_string()))
                    .and_then(|op| wait_winrt_op(op, 1200))
                    .ok()
            });
        let Some(ble_dev) = ble_dev_opt else {
            continue;
        };

        let addr = ble_dev.BluetoothAddress().unwrap_or(0);
        if addr == 0 || !seen_addresses.insert(addr) {
            continue;
        }

        let is_connected = ble_dev
            .ConnectionStatus()
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
        if !is_connected {
            continue;
        }

        let dev_id_str = ble_dev
            .DeviceId()
            .ok()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let name = ble_dev
            .Name()
            .ok()
            .map(|s| s.to_string_lossy())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| info.Name().ok().map(|s| s.to_string_lossy()))
            .unwrap_or_else(|| "Logitech BLE Peripheral".to_string());

        let (vendor_id, mut product_id) = parse_vid_pid_from_ble_id(&svc_id_str)
            .or_else(|| parse_vid_pid_from_ble_id(&dev_id_str))
            .or_else(|| read_ble_dis_vid_pid(&ble_dev))
            .unwrap_or((LOGITECH_VID, 0));
        if product_id == 0 {
            product_id = infer_ble_pid_from_name(&name);
        }

        let fallback_battery = read_ble_standard_battery(&ble_dev);

        // Store `svc_id_str` in `device_info_id` so `BleGattChannel::open` can open `GattDeviceService::FromIdAsync` directly!
        found.push(DiscoveredBleDevice {
            device_info_id: svc_id_str,
            ble_address: addr,
            name,
            vendor_id,
            product_id,
            connected: true,
            fallback_battery,
        });
    }

    found
}

#[allow(dead_code)]
fn has_logitech_hidpp_gatt_service(ble_dev: &BluetoothLEDevice) -> bool {
    let Ok(res) = ble_dev
        .GetGattServicesForUuidWithCacheModeAsync(
            LOGI_BLE_HIDPP_SERVICE_UUID,
            BluetoothCacheMode::Cached,
        )
        .map_err(|e| HidppError::Io(e.to_string()))
        .and_then(|op| wait_winrt_op(op, 1200))
    else {
        return false;
    };
    if res.Status() != Ok(GattCommunicationStatus::Success) {
        return false;
    }
    res.Services()
        .and_then(|s| s.Size())
        .map(|n| n > 0)
        .unwrap_or(false)
}

fn read_ble_dis_vid_pid(ble_dev: &BluetoothLEDevice) -> Option<(u16, u16)> {
    let res = ble_dev
        .GetGattServicesForUuidWithCacheModeAsync(
            BLE_DEVINFO_SERVICE_UUID,
            BluetoothCacheMode::Cached,
        )
        .ok()
        .and_then(|op| wait_winrt_op(op, 1000).ok())?;
    if res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = res.Services().ok()?;
    if services.Size().ok()? == 0 {
        return None;
    }
    let svc = services.GetAt(0).ok()?;
    let chars_res = svc
        .GetCharacteristicsForUuidWithCacheModeAsync(
            BLE_PNP_ID_CHAR_UUID,
            BluetoothCacheMode::Cached,
        )
        .ok()
        .and_then(|op| wait_winrt_op(op, 1000).ok())?;
    let chars = chars_res.Characteristics().ok()?;
    if chars.Size().ok()? == 0 {
        return None;
    }
    let ch = chars.GetAt(0).ok()?;
    let val_res = ch
        .ReadValueWithCacheModeAsync(BluetoothCacheMode::Cached)
        .ok()
        .and_then(|op| wait_winrt_op(op, 1000).ok())?;
    if val_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buf = val_res.Value().ok()?;
    let bytes = read_ibuffer_bytes(&buf).ok()?;
    let (vid, pid, _) = parse_ble_pnp_id(&bytes)?;
    if vid == LOGITECH_VID {
        Some((vid, pid))
    } else {
        None
    }
}

pub fn read_ble_standard_battery(ble_dev: &BluetoothLEDevice) -> Option<BatteryInfo> {
    let res = ble_dev
        .GetGattServicesForUuidWithCacheModeAsync(
            BLE_BATTERY_SERVICE_UUID,
            BluetoothCacheMode::Cached,
        )
        .ok()
        .and_then(|op| wait_winrt_op(op, 1000).ok())?;
    if res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = res.Services().ok()?;
    if services.Size().ok()? == 0 {
        return None;
    }
    let svc = services.GetAt(0).ok()?;
    let chars_res = svc
        .GetCharacteristicsForUuidWithCacheModeAsync(
            BLE_BATTERY_LEVEL_CHAR_UUID,
            BluetoothCacheMode::Cached,
        )
        .ok()
        .and_then(|op| wait_winrt_op(op, 1000).ok())?;
    let chars = chars_res.Characteristics().ok()?;
    if chars.Size().ok()? == 0 {
        return None;
    }
    let ch = chars.GetAt(0).ok()?;
    let val_res = ch
        .ReadValueWithCacheModeAsync(BluetoothCacheMode::Cached)
        .ok()
        .and_then(|op| wait_winrt_op(op, 1000).ok())?;
    let buf = if val_res.Status().ok() == Some(GattCommunicationStatus::Success) {
        val_res.Value().ok()?
    } else {
        let uncached = ch
            .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
            .ok()
            .and_then(|op| wait_winrt_op(op, 1200).ok())?;
        if uncached.Status().ok()? != GattCommunicationStatus::Success {
            return None;
        }
        uncached.Value().ok()?
    };
    let bytes = read_ibuffer_bytes(&buf).ok()?;
    let level = (*bytes.first()?).min(100);
    Some(BatteryInfo {
        percentage: level,
        charging: ChargingState::Discharging,
        millivolts: None,
        source: BatterySource::BleGatt180F,
    })
}

pub struct BleGattChannel {
    id: String,
    _device: BluetoothLEDevice,
    _service: GattDeviceService,
    characteristic: GattCharacteristic,
    event_token: EventRegistrationToken,
    write_option: GattWriteOption,
    framing: BleGattFraming,
    rx: Receiver<Vec<u8>>,
    notifications: VecDeque<HidppPacket>,
}

// SAFETY: WinRT agile COM objects (`BluetoothLEDevice`, `GattDeviceService`, `GattCharacteristic`) implement `IAgileObject` (`Send` + `Sync` in `windows` crate).
unsafe impl Send for BleGattChannel {}

impl BleGattChannel {
    pub fn open(dev: &DiscoveredBleDevice) -> Result<Self, HidppError> {
        let svc_id_hstr = windows::core::HSTRING::from(&dev.device_info_id);
        let service = GattDeviceService::FromIdAsync(&svc_id_hstr)
            .map_err(|e| HidppError::Io(e.to_string()))
            .and_then(|op| wait_winrt_op(op, 1500))?;
        let ble_dev = service
            .Session()
            .and_then(|s| s.DeviceId())
            .and_then(|did| did.Id())
            .and_then(|parent_id| BluetoothLEDevice::FromIdAsync(&parent_id))
            .map_err(|e| HidppError::Io(e.to_string()))
            .and_then(|op| wait_winrt_op(op, 1200))?;

        let char_res = service
            .GetCharacteristicsForUuidWithCacheModeAsync(
                LOGI_BLE_HIDPP_CHAR_UUID,
                BluetoothCacheMode::Cached,
            )
            .map_err(|e| HidppError::Io(e.to_string()))
            .and_then(|op| wait_winrt_op(op, 1500))?;

        if char_res.Status().map_err(|e| HidppError::Io(e.to_string()))?
            != GattCommunicationStatus::Success
        {
            return Err(HidppError::DeviceOffline);
        }

        let chars = char_res
            .Characteristics()
            .map_err(|e| HidppError::Io(e.to_string()))?;
        if chars.Size().unwrap_or(0) == 0 {
            return Err(HidppError::Io("BLE HID++ characteristic 00010001 missing".into()));
        }
        let characteristic = chars.GetAt(0).map_err(|e| HidppError::Io(e.to_string()))?;

        let props = characteristic
            .CharacteristicProperties()
            .unwrap_or(GattCharacteristicProperties::None);
        let write_option = if props.contains(GattCharacteristicProperties::WriteWithoutResponse) {
            GattWriteOption::WriteWithoutResponse
        } else {
            GattWriteOption::WriteWithResponse
        };

        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let handler = TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
            move |_sender, args| {
                if let Some(args) = args.as_ref() {
                    if let Ok(buf) = args.CharacteristicValue() {
                        if let Ok(bytes) = read_ibuffer_bytes(&buf) {
                            let _ = tx.send(bytes);
                        }
                    }
                }
                Ok(())
            },
        );

        let token = characteristic
            .ValueChanged(&handler)
            .map_err(|e| HidppError::Io(format!("BLE ValueChanged subscribe: {e}")))?;

        // Enable GATT Notify CCCD so the peripheral streams HID++ responses & button/battery events
        let cccd_status = characteristic
            .WriteClientCharacteristicConfigurationDescriptorAsync(
                GattClientCharacteristicConfigurationDescriptorValue::Notify,
            )
            .map_err(|e| HidppError::Io(e.to_string()))
            .and_then(|op| wait_winrt_op(op, 1500))?;

        if cccd_status != GattCommunicationStatus::Success {
            let _ = characteristic.RemoveValueChanged(token);
            return Err(HidppError::DeviceOffline);
        }

        let mut ch = Self {
            id: format!("ble:{:012x}", dev.ble_address),
            _device: ble_dev,
            _service: service,
            characteristic,
            event_token: token,
            write_option,
            framing: BleGattFraming::NoReportId19,
            rx,
            notifications: VecDeque::with_capacity(16),
        };

        ch.negotiate_framing()?;
        Ok(ch)
    }

    /// Probes IRoot::ping (`0x0000` func `0x01`) across candidate BLE GATT byte framings to lock in the exact device framing.
    fn negotiate_framing(&mut self) -> Result<(), HidppError> {
        let candidates = [
            BleGattFraming::NoReportId19,
            BleGattFraming::BareFap18,
            BleGattFraming::FullReport20,
        ];
        let ping_req =
            HidppPacket::new_fap_long(DEVICE_INDEX_DIRECT, 0x00, 0x01, 0x0E, &[0x00, 0x00, 0x5A]);

        for candidate in candidates {
            self.framing = candidate;
            if let Ok(resp) = self.transact(&ping_req, 320) {
                if resp.payload.get(2) == Some(&0x5A) {
                    return Ok(());
                }
            }
        }
        // Default to standard 19-byte Logitech BLE Direct framing even if device needed a moment to wake
        self.framing = BleGattFraming::NoReportId19;
        Ok(())
    }

    fn write_gatt_bytes(&self, raw: &[u8]) -> Result<(), HidppError> {
        let writer = DataWriter::new().map_err(|e| HidppError::Io(e.to_string()))?;
        writer
            .WriteBytes(raw)
            .map_err(|e| HidppError::Io(e.to_string()))?;
        let buffer = writer
            .DetachBuffer()
            .map_err(|e| HidppError::Io(e.to_string()))?;

        let res = self
            .characteristic
            .WriteValueWithResultAndOptionAsync(&buffer, self.write_option)
            .map_err(|e| HidppError::Io(e.to_string()))
            .and_then(|op| wait_winrt_op(op, 600))?;

        if res.Status().map_err(|e| HidppError::Io(e.to_string()))?
            == GattCommunicationStatus::Success
        {
            Ok(())
        } else {
            Err(HidppError::DeviceOffline)
        }
    }
}

impl Drop for BleGattChannel {
    fn drop(&mut self) {
        let _ = self.characteristic.RemoveValueChanged(self.event_token);
    }
}

impl HidppChannel for BleGattChannel {
    fn channel_id(&self) -> &str {
        &self.id
    }

    fn supports_short_reports(&self) -> bool {
        false
    }

    fn transact(&mut self, req: &HidppPacket, timeout_ms: u32) -> Result<HidppPacket, HidppError> {
        while let Ok(raw) = self.rx.try_recv() {
            if let Ok(pkt) = self.framing.decode(&raw) {
                if pkt.sw_id() == 0 && self.notifications.len() < 64 {
                    self.notifications.push_back(pkt);
                }
            }
        }

        let wire = self.framing.encode(req);
        self.write_gatt_bytes(&wire)?;

        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(HidppError::Timeout);
            }
            let wait = deadline - now;
            match self.rx.recv_timeout(wait) {
                Ok(raw) => {
                    // Auto-detect if notification arrived in 18 vs 19 vs 20 byte shape
                    let pkt = self
                        .framing
                        .decode(&raw)
                        .or_else(|_| BleGattFraming::NoReportId19.decode(&raw))
                        .or_else(|_| BleGattFraming::BareFap18.decode(&raw))?;

                    if let Some(outcome) = classify_response(req, &pkt) {
                        return outcome.map(|()| pkt);
                    }
                    if pkt.sw_id() == 0 && self.notifications.len() < 64 {
                        self.notifications.push_back(pkt);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(HidppError::Timeout),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(HidppError::DeviceOffline),
            }
        }
    }

    fn drain_notifications(&mut self) -> Vec<HidppPacket> {
        while let Ok(raw) = self.rx.try_recv() {
            if let Ok(pkt) = self
                .framing
                .decode(&raw)
                .or_else(|_| BleGattFraming::NoReportId19.decode(&raw))
            {
                if self.notifications.len() < 64 {
                    self.notifications.push_back(pkt);
                }
            }
        }
        self.notifications.drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_ble_device_id_vid_pid() {
        let id = r"BluetoothLE#BluetoothLEbc:03:58:11:22:33-dd:83:ad:05:5b:0a#DEV_VID&02046D_PID&B042_REV&0015";
        assert_eq!(parse_vid_pid_from_ble_id(id), Some((0x046D, 0xB042)));
    }

    #[test]
    fn parses_dis_pnp_id_payload() {
        // Source=0x02 (USB IF), VID=0x046D, PID=0xB042, Rev=0x0015
        let raw = [0x02, 0x6D, 0x04, 0x42, 0xB0, 0x15, 0x00];
        assert_eq!(parse_ble_pnp_id(&raw), Some((0x046D, 0xB042, 0x0015)));
    }
}
