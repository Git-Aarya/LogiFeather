use super::{audio, brightness, clipboard, datetime, executor::*, web, widgets, Shared};
use crate::types::*;
use std::{
    os::windows::process::CommandExt,
    process::Command,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use windows::{
    core::{w, HSTRING},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME},
        System::{Power::SetSuspendState, Registry::*},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

// A nested sequence runs on its parent's worker to preserve ordering and
// avoid a new thread for every nested action.
thread_local! {static IN_SEQUENCE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
fn worker(f: impl FnOnce() + Send + 'static) {
    use std::sync::atomic::AtomicUsize;
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            RUNNING.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let slot = Slot;
    if RUNNING.fetch_add(1, Ordering::Relaxed) >= 16 {
        return;
    }
    let _ = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let _slot = slot;
            IN_SEQUENCE.set(true);
            f();
        });
}
fn sequence(shared: &Arc<Shared>, steps: &[RemapAction], delay: Duration, depth: u8) {
    for (i, step) in steps.iter().enumerate() {
        let mut stopping = shared.stopping.lock().unwrap();
        if i > 0 && !delay.is_zero() {
            stopping = shared
                .stop_signal
                .wait_timeout_while(stopping, delay, |stop| !*stop)
                .unwrap()
                .0;
        }
        if *stopping {
            break;
        }
        drop(stopping);
        nested(shared, step, depth + 1);
    }
}
fn adjustment(a: &CustomAdjustmentConfig, step: i8) -> Option<&RemapAction> {
    match step.cmp(&0) {
        std::cmp::Ordering::Greater => Some(&a.cw_action),
        std::cmp::Ordering::Less => Some(&a.ccw_action),
        _ => a.press_action.as_deref(),
    }
}
pub(super) fn run(shared: &Arc<Shared>, action: &RemapAction, depth: u8) {
    use RemapAction::*;
    match action {
        Clipboard { action } => {
            if clipboard::apply(*action).is_some() {
                if *action == ClipboardAction::PastePlainText {
                    send(&chord_inputs(&[VK_CONTROL, VK_V]))
                }
                haptic(shared, HapticEvent::CopyPaste);
            } else {
                shared.banner("Could not transform clipboard text".into())
            }
        }
        DateTime { action } => type_text(&datetime::now(*action), send),
        Widget { action } => widgets::run(shared, action),
        ShowToast { title, message } => shared.toast(title.clone(), message.clone()),
        WindowsSetting { page } => open_path(&page.uri()),
        OpenPath { path } => open_path(path),
        PlaySound { path } => {
            if path.trim().is_empty() {
                widgets::bell(0)
            } else {
                unsafe {
                    let _ = PlaySoundW(&HSTRING::from(path), None, SND_FILENAME | SND_ASYNC);
                }
            }
        }
        MouseClick {
            button,
            clicks,
            x,
            y,
        } => {
            let mut events = Vec::new();
            if x.is_some() || y.is_some() {
                let (cx, cy) = super::cursor();
                events.push(movement(
                    MouseMoveMode::Absolute,
                    x.unwrap_or(cx),
                    y.unwrap_or(cy),
                ));
            }
            for _ in 0..match clicks {
                ClickCount::Single => 1,
                ClickCount::Double => 2,
                ClickCount::Triple => 3,
            } {
                events.extend([button_input(*button, true), button_input(*button, false)]);
            }
            send(&events)
        }
        MouseMove { mode, x, y } => send(&[movement(*mode, *x, *y)]),
        MouseScrollAction { dx, dy } => {
            send(&scroll_inputs(i32::from(*dx) * 120, i32::from(*dy) * 120))
        }
        PasteUnicode { codepoint } => {
            if let Some(c) = char::from_u32(*codepoint) {
                type_text(c.encode_utf8(&mut [0; 4]), send)
            }
        }
        SystemControl { action } => {
            if let Err(msg) = control(*action) {
                shared.banner(msg)
            }
        }
        MultiToggle { id, name, states } => {
            let index = shared.widgets.lock().unwrap().next(id, states.len());
            if let Some(index) = index {
                let state = &states[index];
                nested(shared, &state.action, depth + 1);
                haptic(shared, HapticEvent::ToggleStateChanged);
                shared.banner(format!("{name}: {}", state.label));
            }
        }
        MultiAction {
            steps, delay_ms, ..
        } => {
            if steps.len() == 1 && *delay_ms == 0 {
                nested(shared, &steps[0], depth + 1);
                return;
            }
            if depth >= 6 || steps.is_empty() {
                return;
            }
            let delay = Duration::from_millis((*delay_ms).into());
            if IN_SEQUENCE.get() {
                sequence(shared, steps, delay, depth)
            } else {
                let steps = steps.clone();
                let shared = shared.clone();
                worker(move || sequence(&shared, &steps, delay, depth));
            }
        }
        DelayedAction {
            delay_secs,
            action,
            repeat,
        } => widgets::delay(shared, action, *delay_secs, *repeat, depth + 1),
        CustomAdjustment { id, step } => {
            let target = shared
                .state
                .lock()
                .unwrap()
                .config
                .custom_adjustments
                .iter()
                .find(|a| a.id == *id)
                .and_then(|a| adjustment(a, *step))
                .cloned();
            if let Some(a) = target {
                nested(shared, &a, depth + 1)
            }
        }
        RunShell { .. } | HttpWebhook { .. } | AiAction { .. } => {
            if IN_SEQUENCE.get() {
                io_action(shared, action);
                return;
            }
            let shared = shared.clone();
            let action = action.clone();
            worker(move || io_action(&shared, &action))
        }
        _ => {}
    }
}
fn io_action(shared: &Shared, action: &RemapAction) {
    let result = match action {
        RemapAction::RunShell {
            command,
            shell,
            hidden,
            copy_output,
        } => shell_command(command, shell, *hidden, *copy_output),
        RemapAction::HttpWebhook {
            method,
            url,
            body,
            copy_response,
        } => web::webhook(*method, url, body, *copy_response),
        RemapAction::AiAction { action } => {
            let (endpoint, fallback) = {
                let state = shared.state.lock().unwrap();
                let general = &state.config.general;
                (
                    general.ai_endpoint.clone(),
                    general.prompt_builder_url.clone(),
                )
            };
            web::prompt(shared, &endpoint, &fallback, action)
        }
        _ => return,
    };
    shared.banner(result.unwrap_or_else(|msg| msg).into());
}
fn shell_command(
    command: &str,
    shell: &str,
    hidden: bool,
    copy: bool,
) -> Result<&'static str, &'static str> {
    let mut child = match shell.to_ascii_lowercase().as_str() {
        "cmd" | "cmd.exe" => {
            let mut c = Command::new("cmd.exe");
            c.args(["/D", "/S", "/C"]).raw_arg(format!("\"{command}\""));
            c
        }
        "powershell" | "powershell.exe" => {
            let mut c = Command::new("powershell.exe");
            c.args(["-NoProfile", "-Command", command]);
            c
        }
        _ => {
            let mut c = Command::new(shell);
            c.arg(command);
            c
        }
    };
    if hidden {
        child.creation_flags(0x08000000);
    }
    if copy {
        let out = child.output().map_err(|_| "Could not run command")?;
        if !out.status.success() {
            return Err("Command failed");
        }
        clipboard::write(&String::from_utf8_lossy(&out.stdout)).ok_or("Clipboard unavailable")?;
        Ok("Command output copied")
    } else if child.status().is_ok_and(|s| s.success()) {
        Ok("Command completed")
    } else {
        Err("Command failed")
    }
}
fn movement(mode: MouseMoveMode, x: i32, y: i32) -> INPUT {
    let absolute = mode == MouseMoveMode::Absolute;
    let mut input = mouse_input(
        0,
        if absolute {
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK
        } else {
            MOUSEEVENTF_MOVE
        },
    );
    unsafe {
        let scale = |value: i32, origin, size| {
            if absolute {
                ((i64::from(value) - i64::from(GetSystemMetrics(origin))) * 65535
                    / i64::from((GetSystemMetrics(size) - 1).max(1)))
                .clamp(0, 65535) as i32
            } else {
                value
            }
        };
        input.Anonymous.mi.dx = scale(x, SM_XVIRTUALSCREEN, SM_CXVIRTUALSCREEN);
        input.Anonymous.mi.dy = scale(y, SM_YVIRTUALSCREEN, SM_CYVIRTUALSCREEN);
    }
    input
}
fn control(action: SystemControlAction) -> Result<(), String> {
    use SystemControlAction::*;
    let keys = |keys: &[VIRTUAL_KEY]| send(&chord_inputs(keys));
    let launch = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .creation_flags(0x08000000)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        let check = |result: windows::core::Result<()>| result.map_err(|e| e.to_string());
        match action {
            BrightnessUp => brightness::adjust(5),
            BrightnessDown => brightness::adjust(-5),
            BrightnessReset => brightness::set(50),
            BrightnessSet(p) => brightness::set(p),
            VolumeSet(_) | AppVolumeMute | AppVolumeUp | AppVolumeDown | SwitchAudioOutput => {
                check(audio::playback(action))?
            }
            ToggleDarkMode => {
                let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
                let mut current = 1u32;
                let _ = RegGetValueW(
                    HKEY_CURRENT_USER,
                    path,
                    w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    None,
                    Some((&mut current as *mut u32).cast()),
                    Some(&mut 4),
                );
                let value = u32::from(current == 0);
                for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
                    check(
                        RegSetKeyValueW(
                            HKEY_CURRENT_USER,
                            path,
                            name,
                            REG_DWORD.0,
                            Some((&value as *const u32).cast()),
                            4,
                        )
                        .ok(),
                    )?;
                }
                let _ = SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    WPARAM(0),
                    LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                    SMTO_ABORTIFHUNG,
                    200,
                    None,
                );
            }
            PowerPlanBalanced => launch("powercfg.exe", &["/setactive", "SCHEME_BALANCED"])?,
            PowerPlanHighPerformance => launch("powercfg.exe", &["/setactive", "SCHEME_MIN"])?,
            PowerPlanPowerSaver => launch("powercfg.exe", &["/setactive", "SCHEME_MAX"])?,
            DisplayOff => check(PostMessageW(
                HWND_BROADCAST,
                WM_SYSCOMMAND,
                WPARAM(SC_MONITORPOWER as usize),
                LPARAM(2),
            ))?,
            Sleep | Hibernate => {
                if !SetSuspendState(BOOLEAN::from(action == Hibernate), BOOLEAN(0), BOOLEAN(0))
                    .as_bool()
                {
                    return Err("Power state unavailable".into());
                }
            }
            SignOut => launch("shutdown.exe", &["/l"])?,
            Restart | Shutdown => launch(
                "shutdown.exe",
                &[if action == Restart { "/r" } else { "/s" }, "/t", "0"],
            )?,
            EmptyRecycleBin => check(SHEmptyRecycleBinW(
                None,
                None,
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
            ))?,
            ActivateMenuBar => keys(&[VK_MENU]),
            WindowAlwaysOnTop => {
                let top = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                check(SetWindowPos(
                    hwnd,
                    if top { HWND_NOTOPMOST } else { HWND_TOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                ))?;
            }
            WindowCenter => {
                let mut r = RECT::default();
                check(GetWindowRect(hwnd, &mut r))?;
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                check(
                    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
                        .ok(),
                )?;
                let m = info.rcWork;
                check(SetWindowPos(
                    hwnd,
                    None,
                    m.left + (m.right - m.left - r.right + r.left) / 2,
                    m.top + (m.bottom - m.top - r.bottom + r.top) / 2,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER,
                ))?;
            }
            WindowClose => check(PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)))?,
            MoveWindowNextMonitor => keys(&[VK_LWIN, VK_SHIFT, VK_RIGHT]),
            MinimizeAllOthers => keys(&[VK_LWIN, VK_HOME]),
            OpenRunDialog => keys(&[VK_LWIN, VK_R]),
            OpenWindowsSearch => keys(&[VK_LWIN, VK_S]),
            OpenMagnifier => keys(&[VK_LWIN, VK_OEM_PLUS]),
            OpenQuickSettings => keys(&[VK_LWIN, VK_A]),
            OpenWidgets => keys(&[VK_LWIN, VK_W]),
            OpenGameBar => keys(&[VK_LWIN, VK_G]),
            OpenTaskManager => keys(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]),
            OpenTerminal => open_path("wt.exe"),
            OpenDesktopFolder => open_path("shell:Desktop"),
            SwitchKeyboardLayout => keys(&[VK_LWIN, VK_SPACE]),
        }
    }
    Ok(())
}
#[test]
fn adjustment_and_unicode() {
    let a = CustomAdjustmentConfig {
        cw_action: Box::new(RemapAction::DpiCycleUp),
        ccw_action: Box::new(RemapAction::DpiCycleDown),
        ..Default::default()
    };
    assert_eq!(adjustment(&a, 2), Some(&RemapAction::DpiCycleUp));
    assert_eq!(adjustment(&a, -2), Some(&RemapAction::DpiCycleDown));
    assert_eq!(adjustment(&a, 0), a.press_action.as_deref());
    let mut units = Vec::new();
    type_text("\u{1F600}", |events| {
        units.extend(events.iter().map(|e| unsafe { e.Anonymous.ki.wScan }))
    });
    assert_eq!(units, [0xd83d, 0xd83d, 0xde00, 0xde00]);
}
