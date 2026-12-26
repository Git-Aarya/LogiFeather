use super::{cursor, RemapUiEvent, Shared, SYNTHETIC_EXTRA_INFO};
use crate::types::{
    DeviceControlAction, HardwareCommand, KeyMod, MediaAction, RemapAction, RgbEffectKind,
    SysAction,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub(super) fn mouse(t: crate::types::LogicalTrigger, down: bool) {
    use crate::types::LogicalTrigger::*;
    let (data, press, release) = match t {
        MouseMiddle => (0, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        MouseBack => (1, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP),
        MouseForward => (2, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP),
        _ => return,
    };
    send(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: data,
                dwFlags: if down { press } else { release },
                dwExtraInfo: SYNTHETIC_EXTRA_INFO,
                ..Default::default()
            },
        },
    }]);
}

fn parse_key(key: &str) -> Option<VIRTUAL_KEY> {
    let key = key.trim().to_ascii_uppercase();
    if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(VIRTUAL_KEY(key.as_bytes()[0] as u16));
    }
    if let Some(n) = key
        .strip_prefix('F')
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| (1..=24).contains(n))
    {
        return Some(VIRTUAL_KEY(VK_F1.0 + n - 1));
    }
    Some(match key.as_str() {
        "TAB" => VK_TAB,
        "ENTER" | "RETURN" => VK_RETURN,
        "SPACE" => VK_SPACE,
        "ESC" | "ESCAPE" => VK_ESCAPE,
        "BACKSPACE" => VK_BACK,
        "DELETE" | "DEL" => VK_DELETE,
        "INSERT" | "INS" => VK_INSERT,
        "HOME" => VK_HOME,
        "END" => VK_END,
        "PAGEUP" | "PGUP" => VK_PRIOR,
        "PAGEDOWN" | "PGDN" => VK_NEXT,
        "UP" => VK_UP,
        "DOWN" => VK_DOWN,
        "LEFT" => VK_LEFT,
        "RIGHT" => VK_RIGHT,
        "PLUS" | "+" | "=" => VK_OEM_PLUS,
        "MINUS" | "-" => VK_OEM_MINUS,
        "PERIOD" | "." => VK_OEM_PERIOD,
        "," => VK_OEM_COMMA,
        "/" => VK_OEM_2,
        "[" => VK_OEM_4,
        "]" => VK_OEM_6,
        _ => return None,
    })
}

fn input(vk: VIRTUAL_KEY, scan: u16, mut flags: KEYBD_EVENT_FLAGS) -> INPUT {
    if matches!(
        vk,
        VK_LWIN
            | VK_RWIN
            | VK_PRIOR
            | VK_NEXT
            | VK_HOME
            | VK_END
            | VK_INSERT
            | VK_DELETE
            | VK_UP
            | VK_DOWN
            | VK_LEFT
            | VK_RIGHT
    ) || (VK_BROWSER_BACK.0..=VK_MEDIA_PLAY_PAUSE.0).contains(&vk.0)
    {
        flags |= KEYEVENTF_EXTENDEDKEY
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                dwExtraInfo: SYNTHETIC_EXTRA_INFO,
                time: 0,
            },
        },
    }
}
fn send(events: &[INPUT]) {
    if !events.is_empty() {
        unsafe {
            SendInput(events, std::mem::size_of::<INPUT>() as i32);
        }
    }
}
fn chord(keys: &[VIRTUAL_KEY]) {
    let mut events = Vec::with_capacity(2 * keys.len());
    events.extend(keys.iter().map(|&k| input(k, 0, KEYBD_EVENT_FLAGS(0))));
    events.extend(keys.iter().rev().map(|&k| input(k, 0, KEYEVENTF_KEYUP)));
    send(&events)
}
fn system(action: SysAction) {
    use SysAction::*;
    match action {
        TaskView => chord(&[VK_LWIN, VK_TAB]),
        ShowDesktop => chord(&[VK_LWIN, VK_D]),
        VirtualDesktopLeft => chord(&[VK_LWIN, VK_CONTROL, VK_LEFT]),
        VirtualDesktopRight => chord(&[VK_LWIN, VK_CONTROL, VK_RIGHT]),
        SnapWindowLeft => chord(&[VK_LWIN, VK_LEFT]),
        SnapWindowRight => chord(&[VK_LWIN, VK_RIGHT]),
        MaximizeWindow => chord(&[VK_LWIN, VK_UP]),
        MinimizeWindow => chord(&[VK_LWIN, VK_DOWN]),
        ScreenshotSnip => chord(&[VK_LWIN, VK_SHIFT, VK_S]),
        ClipboardHistory => chord(&[VK_LWIN, VK_V]),
        EmojiPicker => chord(&[VK_LWIN, VK_OEM_PERIOD]),
        LockWorkstation => chord(&[VK_LWIN, VK_L]),
        BrowserBack => chord(&[VK_BROWSER_BACK]),
        BrowserForward => chord(&[VK_BROWSER_FORWARD]),
        NextTab => chord(&[VK_CONTROL, VK_TAB]),
        PrevTab => chord(&[VK_CONTROL, VK_SHIFT, VK_TAB]),
        CloseTab => chord(&[VK_CONTROL, VK_W]),
        Copy => chord(&[VK_CONTROL, VK_C]),
        Paste => chord(&[VK_CONTROL, VK_V]),
        Undo => chord(&[VK_CONTROL, VK_Z]),
        Redo => chord(&[VK_CONTROL, VK_Y]),
        ZoomIn => chord(&[VK_CONTROL, VK_OEM_PLUS]),
        ZoomOut => chord(&[VK_CONTROL, VK_OEM_MINUS]),
    }
}
fn hardware(shared: &Shared, action: &DeviceControlAction) -> Option<HardwareCommand> {
    use DeviceControlAction::*;
    Some(match *action {
        CycleDpi => HardwareCommand::CycleDpiStage { device_id: None },
        SetDpi(dpi) => HardwareCommand::SetDpi {
            device_id: shared.state.lock().unwrap().targets.dpi.clone()?,
            dpi,
        },
        ToggleSmartShift => HardwareCommand::ToggleSmartShiftMode { device_id: None },
        SwitchHost(host_index) => HardwareCommand::SwitchHost {
            device_id: None,
            host_index,
        },
        PlayHaptic(waveform) => HardwareCommand::PlayHapticWaveform {
            device_id: None,
            waveform,
        },
        CycleLightingEffect => {
            let (device_id, l) = shared.state.lock().unwrap().targets.lighting.clone()?;
            let effects = RgbEffectKind::all();
            let i = effects.iter().position(|e| *e == l.effect)?;
            HardwareCommand::SetLighting {
                device_id,
                effect: effects[(i + 1) % effects.len()],
                rgb: l.rgb,
                brightness: l.brightness,
                speed: l.speed,
            }
        }
    })
}

pub(super) fn execute(shared: &Shared, action: &RemapAction) {
    use RemapAction::*;
    match action {
        Passthrough | Disabled => {}
        Gesture { click, .. } => execute(shared, click),
        KeyChord { modifiers, key } => {
            let Some(key) = parse_key(key) else { return };
            let mut keys: Vec<_> = modifiers
                .iter()
                .map(|m| match m {
                    KeyMod::Ctrl => VK_CONTROL,
                    KeyMod::Alt => VK_MENU,
                    KeyMod::Shift => VK_SHIFT,
                    KeyMod::Win => VK_LWIN,
                })
                .collect();
            keys.push(key);
            chord(&keys)
        }
        Media { action } => {
            use MediaAction::*;
            chord(&[match action {
                PlayPause => VK_MEDIA_PLAY_PAUSE,
                NextTrack => VK_MEDIA_NEXT_TRACK,
                PrevTrack => VK_MEDIA_PREV_TRACK,
                Stop => VK_MEDIA_STOP,
                VolumeUp => VK_VOLUME_UP,
                VolumeDown => VK_VOLUME_DOWN,
                VolumeMute => VK_VOLUME_MUTE,
            }])
        }
        System { action } => system(*action),
        TextMacro { text } => {
            let mut batch = Vec::with_capacity(128);
            for unit in text.encode_utf16() {
                batch.push(input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
                batch.push(input(
                    VIRTUAL_KEY(0),
                    unit,
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                ));
                if batch.len() == 128 {
                    send(&batch);
                    batch.clear()
                }
            }
            send(&batch)
        }
        LaunchCommand { program, args } => {
            let _ = std::process::Command::new(program).args(args).spawn();
        }
        Device { action } => {
            if let Some(cmd) = hardware(shared, action) {
                (shared.callback)(RemapUiEvent::HardwareAction(cmd))
            }
        }
        OpenActionsRing => {
            let (center_x, center_y) = cursor();
            let foreground_exe = shared.state.lock().unwrap().exe.clone();
            (shared.callback)(RemapUiEvent::OpenActionsRing {
                center_x,
                center_y,
                foreground_exe,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_names() {
        for (s, k) in [
            ("a", VK_A),
            ("0", VK_0),
            ("f24", VK_F24),
            ("PgDn", VK_NEXT),
            ("=", VK_OEM_PLUS),
            ("Esc", VK_ESCAPE),
        ] {
            assert_eq!(parse_key(s), Some(k));
        }
        for s in ["F0", "F25", "", "abc"] {
            assert_eq!(parse_key(s), None);
        }
    }
}
