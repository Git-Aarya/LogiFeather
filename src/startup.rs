use std::path::Path;
use windows::{
    core::w,
    Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*},
};

pub fn format_startup_command(exe_path: &Path) -> String {
    format!("\"{}\" --minimized", exe_path.display())
}

struct RunKey(HKEY);
impl RunKey {
    fn open(access: REG_SAM_FLAGS) -> Result<Self, String> {
        let mut key = HKEY::default();
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                0,
                access,
                &mut key,
            )
        }
        .ok()
        .map_err(|e| e.to_string())?;
        Ok(Self(key))
    }
}
impl Drop for RunKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn is_registered_for_startup() -> bool {
    let Ok(key) = RunKey::open(KEY_QUERY_VALUE) else {
        return false;
    };
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0;
    unsafe {
        RegQueryValueExW(
            key.0,
            w!("LogiFeather"),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    }
    .is_ok()
        && kind == REG_SZ
        && size > 2
}

pub fn set_registered_for_startup(enable: bool) -> Result<(), String> {
    let key = RunKey::open(KEY_SET_VALUE)?;
    let status = if enable {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let data: Vec<u8> = format_startup_command(&exe)
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        unsafe { RegSetValueExW(key.0, w!("LogiFeather"), 0, REG_SZ, Some(&data)) }
    } else {
        let result = unsafe { RegDeleteValueW(key.0, w!("LogiFeather")) };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        result
    };
    status.ok().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_quotes_executable_only() {
        for path in [r"C:\Program Files\LogiFeather.exe", r"C:\Apps\工具.exe"] {
            assert_eq!(
                format_startup_command(Path::new(path)),
                format!("\"{path}\" --minimized")
            );
        }
    }
}
