use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use windows::{
    core::w,
    Win32::{
        Devices::Display::*,
        Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, POINT},
        Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST},
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::IO::DeviceIoControl,
    },
};

const IOCTL_VIDEO_QUERY_SUPPORTED_BRIGHTNESS: u32 = 0x0023_0494;
const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;
/// Changes the level for mains and battery power together.
const DISPLAYPOLICY_BOTH: u8 = 3;

static PENDING: AtomicI32 = AtomicI32::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Changes display brightness by `percent` without blocking. A monitor can take 50 ms or more to
/// answer, so changes requested meanwhile are added up and applied together.
pub(super) fn set(pct: u8) {
    let _ = std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            let absolute = Some(pct.min(100));
            if !adjust_monitor(0, absolute) {
                adjust_panel(0, absolute);
            }
        });
}
pub(super) fn adjust(percent: i32) {
    PENDING.fetch_add(percent, Ordering::SeqCst);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("brightness".into())
        .stack_size(128 * 1024)
        .spawn(|| loop {
            let change = PENDING.swap(0, Ordering::SeqCst);
            if change != 0 {
                if !adjust_monitor(change, None) {
                    adjust_panel(change, None);
                }
                continue;
            }
            RUNNING.store(false, Ordering::SeqCst);
            // A change may have arrived just before the flag was cleared.
            if PENDING.load(Ordering::SeqCst) == 0 || RUNNING.swap(true, Ordering::SeqCst) {
                break;
            }
        });
    if started.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Adjusts the monitor under the pointer over DDC/CI. Built-in panels do not support this.
fn adjust_monitor(change: i32, absolute: Option<u8>) -> bool {
    let (x, y) = super::cursor();
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut count = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical).is_err() {
            return false;
        }
        let mut adjusted = false;
        for entry in &physical {
            let handle = entry.hPhysicalMonitor;
            let (mut min, mut current, mut max) = (0, 0, 0);
            if GetMonitorBrightness(handle, &mut min, &mut current, &mut max) != 0 && max > min {
                let target = absolute.map_or_else(
                    || scaled(change, min, current, max),
                    |pct| scaled(pct.into(), min, min, max),
                );
                adjusted |= SetMonitorBrightness(handle, target) != 0;
            }
        }
        let _ = DestroyPhysicalMonitors(&physical);
        adjusted
    }
}

fn scaled(percent: i32, min: u32, current: u32, max: u32) -> u32 {
    let (low, high) = (i64::from(min), i64::from(max));
    let change = i64::from(percent) * (high - low) / 100;
    (i64::from(current) + change).clamp(low, high) as u32
}

/// Adjusts a built-in laptop panel.
fn adjust_panel(change: i32, absolute: Option<u8>) -> bool {
    unsafe {
        let Ok(panel) = CreateFileW(
            w!("\\\\.\\LCD"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            HANDLE::default(),
        ) else {
            return false;
        };
        let query = |code, out: &mut [u8]| {
            let mut read = 0;
            DeviceIoControl(
                panel,
                code,
                None,
                0,
                Some(out.as_mut_ptr().cast()),
                out.len() as u32,
                Some(&mut read),
                None,
            )
            .ok()
            .map(|()| read as usize)
        };
        let mut levels = [0u8; 256];
        let supported = query(IOCTL_VIDEO_QUERY_SUPPORTED_BRIGHTNESS, &mut levels).unwrap_or(0);
        // Policy, level on mains power, level on battery.
        let mut state = [0u8; 3];
        let adjusted = query(IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS, &mut state).is_some() && {
            let current = if state[0] == 2 { state[2] } else { state[1] };
            let target = nearest_level(
                &levels[..supported],
                current,
                absolute.map_or(change, |v| i32::from(v) - i32::from(current)),
            );
            let request = [DISPLAYPOLICY_BOTH, target, target];
            DeviceIoControl(
                panel,
                IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
                Some(request.as_ptr().cast()),
                request.len() as u32,
                None,
                0,
                Some(&mut 0),
                None,
            )
            .is_ok()
        };
        let _ = CloseHandle(panel);
        adjusted
    }
}

/// Picks the supported level closest to the request, moving at least one level if there is one.
fn nearest_level(levels: &[u8], current: u8, change: i32) -> u8 {
    if change == 0 {
        return current;
    }
    let target = (i32::from(current) + change).clamp(0, 100);
    levels
        .iter()
        .copied()
        .filter(|&l| if change > 0 { l > current } else { l < current })
        .min_by_key(|&l| (i32::from(l) - target).abs())
        .unwrap_or(if levels.is_empty() {
            target as u8
        } else {
            current
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_stays_in_range() {
        assert_eq!(scaled(5, 0, 50, 100), 55);
        assert_eq!(scaled(-10, 0, 5, 100), 0);
        assert_eq!(scaled(50, 20, 200, 220), 220);
        let levels = [0, 25, 50, 75, 100];
        assert_eq!(nearest_level(&levels, 50, 5), 75);
        assert_eq!(nearest_level(&levels, 50, -40), 0);
        assert_eq!(nearest_level(&levels, 100, 5), 100);
        assert_eq!(nearest_level(&[], 98, 5), 100);
    }
}
