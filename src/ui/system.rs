//! File dialogs and the list of running programs.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, CREATE_NO_WINDOW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
};

pub const PICK_FILE_ARG: &str = "--pick-file";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    OpenProgram,
    OpenSound,
    OpenAny,
    OpenFolder,
    OpenToml,
    SaveToml,
}

impl FileKind {
    const ALL: [(Self, &'static str); 6] = [
        (Self::OpenProgram, "open-program"),
        (Self::OpenSound, "open-sound"),
        (Self::OpenAny, "open-any"),
        (Self::OpenFolder, "open-folder"),
        (Self::OpenToml, "open-toml"),
        (Self::SaveToml, "save-toml"),
    ];
    fn arg(self) -> &'static str {
        Self::ALL.iter().find(|(kind, _)| *kind == self).unwrap().1
    }
}

/// Asks for a file and blocks until the user has answered.
///
/// The dialog loads Explorer and its extensions, which would stay in memory afterwards. It
/// therefore runs in a short-lived second process that takes them along when it exits.
pub fn pick_file(kind: FileKind, suggested: &str) -> Option<PathBuf> {
    let output = Command::new(std::env::current_exe().ok()?)
        .args([PICK_FILE_ARG, kind.arg(), suggested])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .ok()?;
    let path = String::from_utf8(output.stdout).ok()?;
    let path = path.trim();
    (!path.is_empty()).then(|| path.into())
}

/// The second process: shows the dialog and prints the chosen path.
pub fn run_file_picker(args: &[String]) {
    let kind = args.first().and_then(|name| {
        let known = FileKind::ALL.iter().find(|(_, arg)| arg == name);
        known.map(|(kind, _)| *kind)
    });
    let suggested = args.get(1).map_or("", String::as_str);
    if let Some(path) = kind.and_then(|kind| show_dialog(kind, suggested)) {
        println!("{path}");
    }
}

fn show_dialog(kind: FileKind, suggested: &str) -> Option<String> {
    let (title, filter, extension) = match kind {
        FileKind::OpenProgram => (
            "Choose a program",
            "Programs (*.exe)\0*.exe\0All files\0*.*\0\0",
            "exe\0",
        ),
        FileKind::OpenSound => (
            "Choose a sound",
            "Sounds (*.wav)\0*.wav\0\0",
            "wav\0",
        ),
        FileKind::OpenAny => ("Choose a file", "All files\0*.*\0\0", "\0"),
        FileKind::OpenFolder => return choose_folder(),
        FileKind::OpenToml => (
            "Import",
            "LogiFeather files (*.toml)\0*.toml\0\0",
            "toml\0",
        ),
        FileKind::SaveToml => (
            "Export",
            "LogiFeather files (*.toml)\0*.toml\0\0",
            "toml\0",
        ),
    };
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let title = wide(&format!("{title}\0"));
    let (filter, extension) = (wide(filter), wide(extension));
    let mut path = [0u16; 1024];
    for (slot, c) in path.iter_mut().take(260).zip(suggested.encode_utf16()) {
        *slot = c;
    }
    let mut request = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(extension.as_ptr()),
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    let accepted = unsafe {
        if kind == FileKind::SaveToml {
            request.Flags |= OFN_OVERWRITEPROMPT;
            GetSaveFileNameW(&mut request)
        } else {
            request.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut request)
        }
    };
    let len = path.iter().position(|&c| c == 0)?;
    accepted
        .as_bool()
        .then(|| String::from_utf16_lossy(&path[..len]))
}

fn choose_folder() -> Option<String> {
    unsafe {
        // This process ends right after the dialog, so nothing has to be uninitialized.
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        let options = options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM;
        dialog.SetOptions(options).ok()?;
        dialog.Show(None).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}

/// File names of the programs that currently have a window, without duplicates.
pub fn running_programs() -> Vec<String> {
    let mut pids: Vec<u32> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut pids as *mut Vec<u32> as isize));
    }
    let own = std::process::id();
    let mut names: Vec<String> = pids
        .into_iter()
        .filter(|pid| *pid != own)
        .filter_map(program_name)
        .collect();
    names.sort_by_key(|name| name.to_ascii_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    let pids = &mut *(list.0 as *mut Vec<u32>);
    // Suspended store apps keep a window that is marked visible but hidden by the compositor.
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut _,
        std::mem::size_of::<u32>() as u32,
    );
    if IsWindowVisible(hwnd).as_bool() && cloaked == 0 && GetWindowTextLengthW(hwnd) > 0 {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 && !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    true.into()
}

fn program_name(pid: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    Some(Path::new(&path).file_name()?.to_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_programs_are_unique_file_names() {
        let names = running_programs();
        for pair in names.windows(2) {
            assert!(!pair[0].eq_ignore_ascii_case(&pair[1]));
        }
        assert!(names.iter().all(|name| !name.contains('\\')));
    }
}
