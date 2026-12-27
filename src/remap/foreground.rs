use super::{RemapUiEvent, Shared, State};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::CloseHandle,
        System::Threading::*,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

pub(crate) fn fullscreen() -> bool {
    use windows::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() || window == GetShellWindow() || window == GetDesktopWindow() {
            return false;
        }
        let mut bounds = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetWindowRect(window, &mut bounds).is_ok()
            && GetMonitorInfoW(
                MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            )
            .as_bool()
            && bounds == monitor.rcMonitor
    }
}
fn basename() -> Option<String> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let name = path[..len as usize]
            .rsplit(|ch| *ch == b'\\' as u16)
            .next()?;
        Some(String::from_utf16_lossy(name))
    }
}

pub(super) fn refresh(shared: &std::sync::Arc<Shared>, force: bool) {
    let enabled = shared.state.lock().unwrap().watches_focus();
    let exe = if enabled { basename() } else { None };
    let (event, actions) = {
        let mut s = shared.state.lock().unwrap();
        if !force && (s.exe == exe || exe.is_none()) {
            return;
        }
        let actions = if force {
            Vec::new()
        } else {
            s.focus_actions(exe.as_deref().unwrap_or_default())
        };
        if s.exe != exe {
            s.exe = exe;
            s.forced_profile = None;
        }
        (current(&s), actions)
    };
    (shared.callback)(event);
    if !force {
        super::executor::haptic(shared, crate::types::HapticEvent::AppSwitch);
    }
    for action in actions {
        super::smart::start(shared, None, action)
    }
}

fn current(state: &State) -> RemapUiEvent {
    let profile = state.profile();
    RemapUiEvent::ForegroundAppChanged {
        exe_name: state.exe.clone().unwrap_or_default(),
        profile_name: profile.map(|p| p.name.clone()),
        dpi_override: profile.and_then(|p| p.dpi_override),
    }
}

/// Applies the named profile until another program comes to the front, or ends that early.
pub(super) fn toggle_forced_profile(shared: &Shared, name: &str) {
    let event = {
        let mut s = shared.state.lock().unwrap();
        s.forced_profile = match s.forced_profile.as_deref() {
            Some(active) if active == name => None,
            _ => Some(name.to_owned()),
        };
        current(&s)
    };
    super::hook::profile_changed(shared);
    (shared.callback)(event);
}
