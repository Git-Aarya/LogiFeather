use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_IO_PENDING,
    ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{
    CreateEventW, ResetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use crate::hid::protocol::{
    classify_response, HidppChannel, HidppError, HidppPacket, LONG_PACKET_LEN, REPORT_ID_SHORT,
    SHORT_PACKET_LEN,
};
use crate::types::LOGITECH_VID;

#[derive(Debug, Clone)]
pub struct DiscoveredHidEndpoint {
    pub device_path: String,
    pub group_key: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version_number: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: usize,
    pub output_report_len: usize,
    pub product_string: Option<String>,
    pub serial_string: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredHidGroup {
    pub group_key: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub product_string: Option<String>,
    pub serial_string: Option<String>,
    pub short_path: Option<(String, usize, usize)>,
    pub long_path: Option<(String, usize, usize)>,
    pub sharing_conflict: Option<String>,
}

/// Extracts a stable hardware parent key from a Windows HID device interface path
/// so sibling `COL01` (short 7B) and `COL02` (long 20B) collections on the same interface merge cleanly.
pub fn extract_hid_group_key(path: &str, pid: u16) -> String {
    let lower = path.to_ascii_lowercase();
    // Strip `&col01`, `&col02`, etc. and trailing instance GUID while preserving container/port hash.
    let mut cleaned = String::with_capacity(lower.len());
    let mut rest = lower.as_str();
    while let Some(idx) = rest.find("&col") {
        cleaned.push_str(&rest[..idx]);
        let after = &rest[idx + 4..];
        let skip = after
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(after.len());
        rest = &after[skip..];
    }
    cleaned.push_str(rest);
    // Notice on Windows `\\?\hid#vid_046d&pid_c547&mi_02&col01#7&c05133f&0&0000#{...}`:
    // the last 4 hex digits before `#{` (`&0000` vs `&0001`) are the collection index!
    if let Some(guid_pos) = cleaned.rfind("#{") {
        let prefix = &cleaned[..guid_pos];
        if let Some(last_amp) = prefix.rfind('&') {
            return format!("{pid:04x}:{}", &prefix[..last_amp]);
        }
        return format!("{pid:04x}:{prefix}");
    }
    format!("{pid:04x}:{cleaned}")
}

/// Enumerates all currently connected Logitech (`0x046D`) HID++ vendor collections (`0xFF00` / `0xFF43`).
pub fn enumerate_logitech_hidpp_groups() -> Vec<DiscoveredHidGroup> {
    let mut groups: BTreeMap<String, DiscoveredHidGroup> = BTreeMap::new();

    unsafe {
        let hid_guid = HidD_GetHidGuid();
        let dev_info = match SetupDiGetClassDevsW(
            Some(&hid_guid),
            PCWSTR::null(),
             None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) {
            Ok(h) => h,
            Err(_) => return Vec::new(),
        };

        let mut index = 0u32;
        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(dev_info, None, &hid_guid, index, &mut iface_data)
                .is_err()
            {
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                None,
                0,
                Some(&mut required_size),
                None,
            );
            if required_size == 0 || required_size > 4096 {
                continue;
            }

            let mut buf = vec![0u8; required_size as usize];
            let detail_ptr = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            // On 64-bit Windows, SP_DEVICE_INTERFACE_DETAIL_DATA_W cbSize is 8.
            (*detail_ptr).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

            if SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                Some(detail_ptr),
                required_size,
                None,
                None,
            )
            .is_err()
            {
                continue;
            }

            let path_offset = std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
            let wchar_slice = std::slice::from_raw_parts(
                buf[path_offset..].as_ptr() as *const u16,
                (buf.len() - path_offset) / 2,
            );
            let nul_pos = wchar_slice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(wchar_slice.len());
            let device_path = String::from_utf16_lossy(&wchar_slice[..nul_pos]);

            // Quick VID filter from path string before touching kernel handles!
            let path_lower = device_path.to_ascii_lowercase();
            if !path_lower.contains("046d") {
                continue;
            }

            // Open zero-access metadata handle (does NOT wake radios or block on overlapped IOCTLs)
            let wide_path: Vec<u16> = device_path.encode_utf16().chain(std::iter::once(0)).collect();
            let handle_res = CreateFileW(
                PCWSTR(wide_path.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            );

            let handle = match handle_res {
                Ok(h) if h != INVALID_HANDLE_VALUE => h,
                _ => {
                    let err = GetLastError();
                    if err == ERROR_SHARING_VIOLATION {
                        // Record sharing conflict if it looks like a vendor interface (`mi_02`)
                        if path_lower.contains("mi_02") {
                            let pid = parse_pid_from_path(&path_lower).unwrap_or(0);
                            let gkey = extract_hid_group_key(&device_path, pid);
                            groups.entry(gkey.clone()).or_insert_with(|| DiscoveredHidGroup {
                                group_key: gkey,
                                vendor_id: LOGITECH_VID,
                                product_id: pid,
                                usage_page: 0xFF00,
                                product_string: None,
                                serial_string: None,
                                short_path: None,
                                long_path: None,
                                sharing_conflict: Some(
                                    "Exclusive HID lock held by another process (G HUB / Logi Options+)."
                                        .to_string(),
                                ),
                            });
                        }
                    }
                    continue;
                }
            };

            let mut attrs = HIDD_ATTRIBUTES {
                Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                ..Default::default()
            };
            if !HidD_GetAttributes(handle, &mut attrs).as_bool() || attrs.VendorID != LOGITECH_VID {
                let _ = CloseHandle(handle);
                continue;
            }

            let mut preparsed = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(handle, &mut preparsed).as_bool() {
                let _ = CloseHandle(handle);
                continue;
            }

            let mut caps = HIDP_CAPS::default();
            let status = HidP_GetCaps(preparsed, &mut caps);
            let _ = HidD_FreePreparsedData(preparsed);

            if status != HIDP_STATUS_SUCCESS {
                let _ = CloseHandle(handle);
                continue;
            }

            // Strictly match Logitech HID++ vendor usage pages (`0xFF00` USB/Receiver, `0xFF43` Modern/BT/Bolt)
            let is_hidpp_page = caps.UsagePage == 0xFF00 || caps.UsagePage == 0xFF43;
            let in_len = caps.InputReportByteLength as usize;
            let out_len = caps.OutputReportByteLength as usize;
            let report_len = out_len.max(in_len);

            if !is_hidpp_page || report_len < SHORT_PACKET_LEN {
                let _ = CloseHandle(handle);
                continue;
            }

            let product_string = None;
            let serial_string = None;

            let _ = CloseHandle(handle);

            let group_key = extract_hid_group_key(&device_path, attrs.ProductID);
            let entry = groups
                .entry(group_key.clone())
                .or_insert_with(|| DiscoveredHidGroup {
                    group_key,
                    vendor_id: attrs.VendorID,
                    product_id: attrs.ProductID,
                    usage_page: caps.UsagePage,
                    product_string: product_string.clone(),
                    serial_string: serial_string.clone(),
                    short_path: None,
                    long_path: None,
                    sharing_conflict: None,
                });

            if entry.product_string.is_none() && product_string.is_some() {
                entry.product_string = product_string;
            }
            if entry.serial_string.is_none() && serial_string.is_some() {
                entry.serial_string = serial_string;
            }

            if report_len == SHORT_PACKET_LEN || caps.Usage == 0x0001 || caps.Usage == 0x0201 {
                entry.short_path = Some((device_path, in_len.max(7), out_len.max(7)));
            } else if report_len >= LONG_PACKET_LEN {
                // Prefer exact 20-byte long report collection over 64-byte DJ/VLP when both exist
                let replace = match &entry.long_path {
                    None => true,
                    Some((_, existing_in, _)) => {
                        *existing_in != LONG_PACKET_LEN && in_len == LONG_PACKET_LEN
                    }
                };
                if replace {
                    entry.long_path = Some((device_path, in_len.max(20), out_len.max(20)));
                }
            }
        }

        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }

    groups.into_values().collect()
}

fn parse_pid_from_path(lower: &str) -> Option<u16> {
    let idx = lower.find("pid_")?;
    let hex = lower.get(idx + 4..idx + 8)?;
    u16::from_str_radix(hex, 16).ok()
}

struct AsyncPipeReader {
    handle: HANDLE,
    read_event: HANDLE,
    write_event: HANDLE,
    in_len: usize,
    out_len: usize,
    read_buf: Box<[u8]>,
    overlapped: Box<OVERLAPPED>,
    pending: bool,
}

// SAFETY: Win32 file/event handles are thread-safe kernel objects owned exclusively by `AsyncPipeReader`.
unsafe impl Send for AsyncPipeReader {}

impl AsyncPipeReader {
    fn open(path: &str, in_len: usize, out_len: usize) -> Result<Self, HidppError> {
        unsafe {
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let handle = CreateFileW(
                PCWSTR(wide.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .map_err(|_| {
                let err = GetLastError();
                if err == ERROR_SHARING_VIOLATION || err == ERROR_ACCESS_DENIED {
                    HidppError::SharingViolation(format!("Win32 error {:?}", err))
                } else {
                    HidppError::Io(format!("CreateFileW failed: {:?}", err))
                }
            })?;

            let read_event = match CreateEventW(None, true, false, PCWSTR::null()) {
                Ok(ev) => ev,
                Err(e) => {
                    let _ = CloseHandle(handle);
                    return Err(HidppError::Io(format!("CreateEventW read: {e}")));
                }
            };
            let write_event = match CreateEventW(None, true, false, PCWSTR::null()) {
                Ok(ev) => ev,
                Err(e) => {
                    let _ = CloseHandle(read_event);
                    let _ = CloseHandle(handle);
                    return Err(HidppError::Io(format!("CreateEventW write: {e}")));
                }
            };

            let mut reader = Self {
                handle,
                read_event,
                write_event,
                in_len,
                out_len,
                read_buf: vec![0u8; in_len.max(64)].into_boxed_slice(),
                overlapped: Box::new(OVERLAPPED::default()),
                pending: false,
            };
            reader.arm_read();
            Ok(reader)
        }
    }

    fn arm_read(&mut self) {
        if self.pending {
            return;
        }
        unsafe {
            let _ = ResetEvent(self.read_event);
            *self.overlapped = OVERLAPPED::default();
            self.overlapped.hEvent = self.read_event;
            let mut bytes_read = 0u32;
            let res = ReadFile(
                self.handle,
                Some(&mut self.read_buf[..self.in_len]),
                Some(&mut bytes_read),
                Some(&mut *self.overlapped),
            );
            match res {
                Ok(()) => {
                    // Completed synchronously; event is signaled by kernel.
                    self.pending = true;
                }
                Err(_) => {
                    if GetLastError() == ERROR_IO_PENDING {
                        self.pending = true;
                    }
                }
            }
        }
    }

    fn try_collect(&mut self) -> Option<Vec<u8>> {
        if !self.pending {
            self.arm_read();
            if !self.pending {
                return None;
            }
        }
        unsafe {
            if WaitForSingleObject(self.read_event, 0) != WAIT_OBJECT_0 {
                return None;
            }
            let mut transferred = 0u32;
            let res = GetOverlappedResult(self.handle, &*self.overlapped, &mut transferred, false);
            self.pending = false;
            let data = if res.is_ok() && transferred >= 4 {
                Some(self.read_buf[..(transferred as usize).min(self.read_buf.len())].to_vec())
            } else {
                None
            };
            self.arm_read();
            data
        }
    }

    fn write_report(&mut self, bytes: &[u8]) -> Result<(), HidppError> {
        let mut out_buf = vec![0u8; self.out_len.max(bytes.len())];
        let copy_len = bytes.len().min(out_buf.len());
        out_buf[..copy_len].copy_from_slice(&bytes[..copy_len]);

        unsafe {
            let _ = ResetEvent(self.write_event);
            let mut ov = OVERLAPPED {
                hEvent: self.write_event,
                ..Default::default()
            };
            let mut written = 0u32;
            let write_res = WriteFile(
                self.handle,
                Some(&out_buf),
                Some(&mut written),
                Some(&mut ov),
            );

            let ok = match write_res {
                Ok(()) => true,
                Err(_) if GetLastError() == ERROR_IO_PENDING => {
                    if WaitForSingleObject(self.write_event, 350) == WAIT_OBJECT_0 {
                        GetOverlappedResult(self.handle, &ov, &mut written, false).is_ok()
                    } else {
                        let _ = CancelIoEx(self.handle, Some(&ov));
                        let _ = GetOverlappedResult(self.handle, &ov, &mut written, true);
                        false
                    }
                }
                Err(_) => false,
            };

            if ok {
                Ok(())
            } else {
                Err(HidppError::Timeout)
            }
        }
    }
}

impl Drop for AsyncPipeReader {
    fn drop(&mut self) {
        unsafe {
            if self.pending {
                let _ = CancelIoEx(self.handle, None);
                let mut transferred = 0u32;
                let _ = GetOverlappedResult(self.handle, &*self.overlapped, &mut transferred, true);
                self.pending = false;
            }
            let _ = CloseHandle(self.read_event);
            let _ = CloseHandle(self.write_event);
            let _ = CloseHandle(self.handle);
        }
    }
}

pub struct WinHidChannel {
    id: String,
    short_pipe: Option<AsyncPipeReader>,
    long_pipe: Option<AsyncPipeReader>,
    notifications: VecDeque<HidppPacket>,
}

impl WinHidChannel {
    pub fn open(group: &DiscoveredHidGroup) -> Result<Self, HidppError> {
        if let Some(conflict) = &group.sharing_conflict {
            if group.short_path.is_none() && group.long_path.is_none() {
                return Err(HidppError::SharingViolation(conflict.clone()));
            }
        }

        let short_pipe = match &group.short_path {
            Some((path, in_len, out_len)) => AsyncPipeReader::open(path, *in_len, *out_len).ok(),
            None => None,
        };
        let long_pipe = match &group.long_path {
            Some((path, in_len, out_len)) => AsyncPipeReader::open(path, *in_len, *out_len).ok(),
            None => None,
        };

        if short_pipe.is_none() && long_pipe.is_none() {
            return Err(HidppError::Io(format!(
                "Could not open short or long HID++ pipe for group {}",
                group.group_key
            )));
        }

        Ok(Self {
            id: group.group_key.clone(),
            short_pipe,
            long_pipe,
            notifications: VecDeque::with_capacity(16),
        })
    }

    fn poll_incoming_once(&mut self) -> Vec<HidppPacket> {
        let mut out = Vec::new();
        if let Some(sp) = &mut self.short_pipe {
            while let Some(raw) = sp.try_collect() {
                if let Ok(pkt) = HidppPacket::from_hid_bytes(&raw) {
                    out.push(pkt);
                }
            }
        }
        if let Some(lp) = &mut self.long_pipe {
            while let Some(raw) = lp.try_collect() {
                if let Ok(pkt) = HidppPacket::from_hid_bytes(&raw) {
                    out.push(pkt);
                }
            }
        }
        out
    }

    fn wait_any_pipe(&self, wait_ms: u32) {
        let mut events = Vec::with_capacity(2);
        if let Some(sp) = &self.short_pipe {
            events.push(sp.read_event);
        }
        if let Some(lp) = &self.long_pipe {
            events.push(lp.read_event);
        }
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(wait_ms.min(10) as u64));
            return;
        }
        unsafe {
            let _ = WaitForMultipleObjects(&events, false, wait_ms);
        }
    }
}

impl HidppChannel for WinHidChannel {
    fn channel_id(&self) -> &str {
        &self.id
    }

    fn supports_short_reports(&self) -> bool {
        self.short_pipe.is_some()
    }

    fn transact(&mut self, req: &HidppPacket, timeout_ms: u32) -> Result<HidppPacket, HidppError> {
        // Flush stale incoming notifications before sending a new command
        for pkt in self.poll_incoming_once() {
            if pkt.is_notification() && self.notifications.len() < 64 {
                self.notifications.push_back(pkt);
            }
        }

        // Dispatch over matching pipe; if short pipe doesn't exist (e.g. BT HOGP / long-only), promote to 20-byte `0x11`.
        match req.report_id {
            REPORT_ID_SHORT => {
                if let Some(sp) = &mut self.short_pipe {
                    sp.write_report(&req.to_hid_bytes())?;
                } else if let Some(lp) = &mut self.long_pipe {
                    lp.write_report(&req.to_long_hid_bytes())?;
                } else {
                    return Err(HidppError::Io("No open HID pipe".into()));
                }
            }
            _ => {
                if let Some(lp) = &mut self.long_pipe {
                    lp.write_report(&req.to_long_hid_bytes())?;
                } else if let Some(sp) = &mut self.short_pipe {
                    sp.write_report(&req.to_hid_bytes())?;
                } else {
                    return Err(HidppError::Io("No open HID pipe".into()));
                }
            }
        }

        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            // Both pipes have already been drained. Keep notifications that
            // arrived in the same batch, even after the matching response.
            let mut response = None;
            for pkt in self.poll_incoming_once() {
                if let Some(outcome) = classify_response(req, &pkt) {
                    response.get_or_insert_with(|| outcome.map(|()| pkt));
                } else if pkt.is_notification() && self.notifications.len() < 64 {
                    self.notifications.push_back(pkt);
                }
            }
            if let Some(response) = response {
                return response;
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(HidppError::Timeout);
            }
            let rem_ms = (deadline - now).as_millis().min(50) as u32;
            self.wait_any_pipe(rem_ms.max(1));
        }
    }

    fn drain_notifications(&mut self) -> Vec<HidppPacket> {
        for pkt in self.poll_incoming_once() {
            if self.notifications.len() < 64 {
                self.notifications.push_back(pkt);
            }
        }
        self.notifications.drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_sibling_short_and_long_collection_paths() {
        let col1 = r"\\?\hid#vid_046d&pid_c547&mi_02&col01#7&c05133f&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let col2 = r"\\?\hid#vid_046d&pid_c547&mi_02&col02#7&c05133f&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(
            extract_hid_group_key(col1, 0xC547),
            extract_hid_group_key(col2, 0xC547)
        );

        let other_receiver = r"\\?\hid#vid_046d&pid_c548&mi_02&col01#7&f05d8c0&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_ne!(
            extract_hid_group_key(col1, 0xC547),
            extract_hid_group_key(other_receiver, 0xC548)
        );
    }
}
