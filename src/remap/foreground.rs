use super::{RemapUiEvent, Shared, State};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::CloseHandle,
        System::Threading::*,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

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

pub(super) fn refresh(shared: &Shared, force: bool) {
    let enabled = shared
        .state
        .lock()
        .unwrap()
        .config
        .general
        .enable_per_app_profiles;
    let exe = if enabled { basename() } else { None };
    let event = {
        let mut s = shared.state.lock().unwrap();
        if !force && s.exe == exe {
            return;
        }
        if s.exe != exe {
            s.exe = exe;
            s.forced_profile = None;
        }
        current(&s)
    };
    (shared.callback)(event);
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
    (shared.callback)(event);
}
