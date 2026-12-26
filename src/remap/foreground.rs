use super::{RemapUiEvent, Shared};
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
        s.exe = exe;
        let exe_name = s.exe.clone().unwrap_or_default();
        let profile = s.config.matching_app_profile(&exe_name);
        RemapUiEvent::ForegroundAppChanged {
            exe_name,
            profile_name: profile.map(|p| p.name.clone()),
            dpi_override: profile.and_then(|p| p.dpi_override),
        }
    };
    (shared.callback)(event);
}
