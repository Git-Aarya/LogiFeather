use super::{brightness, cursor, foreground, smart, RemapUiEvent, Shared, SYNTHETIC_EXTRA_INFO};
use crate::types::{
    DeviceControlAction, HapticEvent, HapticTriggerConfig, HardwareCommand, KeyMod, LogicalTrigger,
    MacroStep, MediaAction, MouseButtonKind, PluginAction, RemapAction, RgbEffectKind,
    RingDialKind, SmartActionStep, SysAction, ThumbwheelMode,
};
use std::sync::Arc;
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            },
            Shutdown::LockWorkStation,
        },
        UI::{
            Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

const WHEEL_NOTCH: i32 = 120;
const BRIGHTNESS_STEP: i32 = 5;

pub(super) fn mouse_input(data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: data as u32,
                dwFlags: flags,
                dwExtraInfo: SYNTHETIC_EXTRA_INFO,
                ..Default::default()
            },
        },
    }
}

pub(super) fn button_input(button: MouseButtonKind, down: bool) -> INPUT {
    let (data, press, release) = match button {
        MouseButtonKind::Left => (0, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButtonKind::Right => (0, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButtonKind::Middle => (0, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        MouseButtonKind::Back => (1, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP),
        MouseButtonKind::Forward => (2, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP),
    };
    mouse_input(data, if down { press } else { release })
}

/// `dx` and `dy` are wheel units, 120 per notch. Positive values scroll right and up.
pub(super) fn scroll_inputs(dx: i32, dy: i32) -> Vec<INPUT> {
    [(dx, MOUSEEVENTF_HWHEEL), (dy, MOUSEEVENTF_WHEEL)]
        .into_iter()
        .filter(|(amount, _)| *amount != 0)
        .map(|(amount, flags)| mouse_input(amount, flags))
        .collect()
}

/// Repeats what a diverted control does on its own when nothing is assigned to it.
pub(super) fn passthrough(shared: &Shared, trigger: LogicalTrigger, down: bool) {
    let button = match trigger {
        LogicalTrigger::MouseMiddle => MouseButtonKind::Middle,
        LogicalTrigger::MouseBack => MouseButtonKind::Back,
        LogicalTrigger::MouseForward => MouseButtonKind::Forward,
        LogicalTrigger::SmartShiftButton if down => {
            return shared.command(HardwareCommand::ToggleSmartShiftMode { device_id: None })
        }
        LogicalTrigger::DpiButton if down => {
            return shared.command(HardwareCommand::CycleDpiStage { device_id: None })
        }
        _ => return,
    };
    send(&[button_input(button, down)]);
}

/// Key names accepted in bindings. The first name of a key is the one that recordings use.
const KEYS: &[(&str, VIRTUAL_KEY)] = &[
    ("Ctrl", VK_CONTROL),
    ("Control", VK_CONTROL),
    ("Alt", VK_MENU),
    ("Shift", VK_SHIFT),
    ("Win", VK_LWIN),
    ("LWin", VK_LWIN),
    ("RCtrl", VK_RCONTROL),
    ("RAlt", VK_RMENU),
    ("RShift", VK_RSHIFT),
    ("RWin", VK_RWIN),
    ("Tab", VK_TAB),
    ("Enter", VK_RETURN),
    ("Return", VK_RETURN),
    ("Space", VK_SPACE),
    ("Esc", VK_ESCAPE),
    ("Escape", VK_ESCAPE),
    ("Backspace", VK_BACK),
    ("Delete", VK_DELETE),
    ("Del", VK_DELETE),
    ("Insert", VK_INSERT),
    ("Ins", VK_INSERT),
    ("Home", VK_HOME),
    ("End", VK_END),
    ("PageUp", VK_PRIOR),
    ("PgUp", VK_PRIOR),
    ("PageDown", VK_NEXT),
    ("PgDn", VK_NEXT),
    ("Up", VK_UP),
    ("Down", VK_DOWN),
    ("Left", VK_LEFT),
    ("Right", VK_RIGHT),
    ("CapsLock", VK_CAPITAL),
    ("NumLock", VK_NUMLOCK),
    ("ScrollLock", VK_SCROLL),
    ("PrintScreen", VK_SNAPSHOT),
    ("Pause", VK_PAUSE),
    ("Menu", VK_APPS),
    ("Plus", VK_OEM_PLUS),
    ("+", VK_OEM_PLUS),
    ("=", VK_OEM_PLUS),
    ("Minus", VK_OEM_MINUS),
    ("-", VK_OEM_MINUS),
    ("Period", VK_OEM_PERIOD),
    (".", VK_OEM_PERIOD),
    (",", VK_OEM_COMMA),
    (";", VK_OEM_1),
    ("/", VK_OEM_2),
    ("`", VK_OEM_3),
    ("[", VK_OEM_4),
    ("\\", VK_OEM_5),
    ("]", VK_OEM_6),
    ("'", VK_OEM_7),
    ("Num0", VK_NUMPAD0),
    ("Num1", VK_NUMPAD1),
    ("Num2", VK_NUMPAD2),
    ("Num3", VK_NUMPAD3),
    ("Num4", VK_NUMPAD4),
    ("Num5", VK_NUMPAD5),
    ("Num6", VK_NUMPAD6),
    ("Num7", VK_NUMPAD7),
    ("Num8", VK_NUMPAD8),
    ("Num9", VK_NUMPAD9),
    ("NumPlus", VK_ADD),
    ("NumMinus", VK_SUBTRACT),
    ("NumMultiply", VK_MULTIPLY),
    ("NumDivide", VK_DIVIDE),
    ("NumPeriod", VK_DECIMAL),
];

pub(super) fn parse_key(key: &str) -> Option<VIRTUAL_KEY> {
    let key = key.trim();
    if let [c] = key.as_bytes() {
        if c.is_ascii_alphanumeric() {
            return Some(VIRTUAL_KEY(c.to_ascii_uppercase().into()));
        }
    }
    let function_key = key
        .strip_prefix(['F', 'f'])
        .and_then(|n| n.parse::<u16>().ok())
        .filter(|n| (1..=24).contains(n));
    if let Some(n) = function_key {
        return Some(VIRTUAL_KEY(VK_F1.0 + n - 1));
    }
    KEYS.iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, vk)| *vk)
}

/// The usual spelling of a key name that the user typed.
pub(crate) fn parse_key_name(name: &str) -> Option<String> {
    parse_key(name).and_then(key_name)
}

/// The inverse of [`parse_key`]. `None` for keys that bindings cannot name.
pub(crate) fn key_name(key: VIRTUAL_KEY) -> Option<String> {
    // Low-level hooks report which side a modifier is on.
    let key = match key {
        VK_LCONTROL => VK_CONTROL,
        VK_LSHIFT => VK_SHIFT,
        VK_LMENU => VK_MENU,
        other => other,
    };
    if let Some(c) = u8::try_from(key.0).ok().map(char::from) {
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c.into());
        }
    }
    if (VK_F1.0..=VK_F24.0).contains(&key.0) {
        return Some(format!("F{}", key.0 - VK_F1.0 + 1));
    }
    KEYS.iter()
        .find(|(_, vk)| *vk == key)
        .map(|(name, _)| (*name).into())
}

pub(super) fn input(vk: VIRTUAL_KEY, mut scan: u16, mut flags: KEYBD_EVENT_FLAGS) -> INPUT {
    if matches!(
        vk,
        VK_LWIN
            | VK_RWIN
            | VK_RCONTROL
            | VK_RMENU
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
            | VK_NUMLOCK
            | VK_DIVIDE
            | VK_SNAPSHOT
            | VK_APPS
    ) || (VK_BROWSER_BACK.0..=VK_MEDIA_PLAY_PAUSE.0).contains(&vk.0)
    {
        flags |= KEYEVENTF_EXTENDEDKEY
    }
    if vk.0 != 0 {
        // Games often read the scan code and ignore the virtual key.
        scan = unsafe { MapVirtualKeyW(vk.0.into(), MAPVK_VK_TO_VSC) } as u16;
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
pub(super) fn send(events: &[INPUT]) {
    if !events.is_empty() {
        unsafe {
            SendInput(events, std::mem::size_of::<INPUT>() as i32);
        }
    }
}
pub(super) fn chord_inputs(keys: &[VIRTUAL_KEY]) -> Vec<INPUT> {
    let press = keys.iter().map(|&k| input(k, 0, KEYBD_EVENT_FLAGS(0)));
    let release = keys.iter().rev().map(|&k| input(k, 0, KEYEVENTF_KEYUP));
    press.chain(release).collect()
}

/// `None` for actions that key presses cannot trigger.
pub(super) fn system_keys(action: SysAction) -> Option<&'static [VIRTUAL_KEY]> {
    use SysAction::*;
    Some(match action {
        TaskView => &[VK_LWIN, VK_TAB],
        ShowDesktop => &[VK_LWIN, VK_D],
        VirtualDesktopLeft => &[VK_LWIN, VK_CONTROL, VK_LEFT],
        VirtualDesktopRight => &[VK_LWIN, VK_CONTROL, VK_RIGHT],
        SnapWindowLeft => &[VK_LWIN, VK_LEFT],
        SnapWindowRight => &[VK_LWIN, VK_RIGHT],
        MaximizeWindow => &[VK_LWIN, VK_UP],
        MinimizeWindow => &[VK_LWIN, VK_DOWN],
        ScreenshotSnip => &[VK_LWIN, VK_SHIFT, VK_S],
        ClipboardHistory => &[VK_LWIN, VK_V],
        EmojiPicker => &[VK_LWIN, VK_OEM_PERIOD],
        // Windows ignores a simulated Win+L.
        LockWorkstation => return None,
        BrowserBack => &[VK_BROWSER_BACK],
        BrowserForward => &[VK_BROWSER_FORWARD],
        NextTab => &[VK_CONTROL, VK_TAB],
        PrevTab => &[VK_CONTROL, VK_SHIFT, VK_TAB],
        CloseTab => &[VK_CONTROL, VK_W],
        Copy => &[VK_CONTROL, VK_C],
        Paste => &[VK_CONTROL, VK_V],
        Undo => &[VK_CONTROL, VK_Z],
        Redo => &[VK_CONTROL, VK_Y],
        ZoomIn => &[VK_CONTROL, VK_OEM_PLUS],
        ZoomOut => &[VK_CONTROL, VK_OEM_MINUS],
    })
}

pub(super) fn media_key(action: MediaAction) -> VIRTUAL_KEY {
    use MediaAction::*;
    match action {
        PlayPause => VK_MEDIA_PLAY_PAUSE,
        NextTrack => VK_MEDIA_NEXT_TRACK,
        PrevTrack => VK_MEDIA_PREV_TRACK,
        Stop => VK_MEDIA_STOP,
        VolumeUp => VK_VOLUME_UP,
        VolumeDown => VK_VOLUME_DOWN,
        VolumeMute => VK_VOLUME_MUTE,
    }
}

fn system(shared: &Shared, action: SysAction) {
    if matches!(
        action,
        SysAction::VirtualDesktopLeft | SysAction::VirtualDesktopRight
    ) {
        haptic(shared, HapticEvent::DesktopSwitch)
    }
    match system_keys(action) {
        Some(keys) => send(&chord_inputs(keys)),
        None => unsafe {
            let _ = LockWorkStation();
        },
    }
}

/// Plays the haptic feedback configured for `event`, if it is turned on. Commands that change a
/// device setting play their own feedback, so this is only for the other events.
pub(super) fn haptic(shared: &Shared, event: HapticEvent) {
    let waveform = {
        let state = shared.state.lock().unwrap();
        let device = state.targets.haptic.as_ref();
        match device.and_then(|id| state.config.devices.get(id)) {
            Some(saved)
                if !matches!(event, HapticEvent::LowBattery | HapticEvent::TimerAlarm)
                    && saved.haptic_battery_saver_pct > 0
                    && state
                        .targets
                        .haptic_battery
                        .is_some_and(|pct| pct <= saved.haptic_battery_saver_pct) =>
            {
                None
            }
            Some(saved) => saved.haptic_triggers.waveform_for(event),
            None => HapticTriggerConfig::default().waveform_for(event),
        }
    };
    if let Some(waveform) = waveform {
        shared.command(HardwareCommand::PlayHapticWaveform {
            device_id: None,
            waveform,
        });
    }
}

/// Moves every linked device to `host_index`, or just the default one when none are linked.
pub(super) fn switch_host(shared: &Shared, host_index: u8) {
    let device_ids = shared.state.lock().unwrap().linked_hosts();
    shared.command(if device_ids.is_empty() {
        HardwareCommand::SwitchHost {
            device_id: None,
            host_index,
        }
    } else {
        HardwareCommand::SwitchLinkedHosts {
            device_ids,
            host_index,
        }
    });
}

fn step_dpi(shared: &Shared, delta: i8) {
    shared.command(HardwareCommand::StepDpiStage {
        device_id: None,
        delta,
    });
}

fn toggle_game_mode(shared: &Shared) {
    let target = shared.state.lock().unwrap().targets.game_mode.clone();
    if let Some((device_id, enabled)) = target {
        shared.command(HardwareCommand::SetGameMode {
            device_id,
            enabled: !enabled,
        });
    }
}

fn set_lighting(shared: &Shared, effect: RgbEffectKind, rgb: [u8; 3], brightness: u8) {
    let (sync, target) = {
        let state = shared.state.lock().unwrap();
        (
            state.config.general.lightsync_sync_all,
            state.targets.lighting.clone(),
        )
    };
    let Some((device_id, current)) = target else {
        return;
    };
    let speed = current.speed;
    shared.command(if sync {
        HardwareCommand::SyncLighting {
            effect,
            rgb,
            brightness,
            speed,
        }
    } else {
        HardwareCommand::SetLighting {
            device_id,
            effect,
            rgb,
            brightness,
            speed,
        }
    });
}

fn device(shared: &Shared, action: &DeviceControlAction) {
    use DeviceControlAction::*;
    match *action {
        CycleDpi => {
            shared.command(HardwareCommand::CycleDpiStage { device_id: None });
        }
        SetDpi(dpi) => {
            let target = shared.state.lock().unwrap().targets.dpi.clone();
            if let Some(device_id) = target {
                shared.command(HardwareCommand::SetDpi { device_id, dpi });
            }
        }
        ToggleSmartShift => {
            shared.command(HardwareCommand::ToggleSmartShiftMode { device_id: None });
        }
        SwitchHost(host_index) => switch_host(shared, host_index),
        PlayHaptic(waveform) => shared.command(HardwareCommand::PlayHapticWaveform {
            device_id: None,
            waveform,
        }),
        CycleLightingEffect => {
            let target = shared.state.lock().unwrap().targets.lighting.clone();
            if let Some((_, l)) = target {
                let effects = RgbEffectKind::all();
                let next = effects
                    .iter()
                    .position(|e| *e == l.effect)
                    .map_or(0, |i| (i + 1) % effects.len());
                set_lighting(shared, effects[next], l.rgb, l.brightness);
            }
        }
    }
}

pub(super) fn type_text(text: &str, mut emit: impl FnMut(&[INPUT])) {
    let mut batch = Vec::with_capacity(128);
    for unit in text.encode_utf16() {
        batch.push(input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
        batch.push(input(
            VIRTUAL_KEY(0),
            unit,
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
        ));
        if batch.len() == 128 {
            emit(&batch);
            batch.clear()
        }
    }
    emit(&batch)
}
pub(super) fn tap(
    modifiers: &[KeyMod],
    key: &str,
    held: &[VIRTUAL_KEY],
    emit: impl FnOnce(&[INPUT]),
) {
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
    keys.retain(|k| !held.contains(k));
    emit(&chord_inputs(&keys))
}

const MAX_STEPS: usize = 64;

fn run_sequence(
    steps: &[MacroStep],
    mut emit: impl FnMut(&[INPUT]),
    mut sleep: impl FnMut(std::time::Duration),
) {
    let mut remaining = 5000;
    let mut held = Vec::new();
    for step in steps.iter().take(MAX_STEPS) {
        match step {
            MacroStep::KeyDown { key } => {
                if let Some(k) = parse_key(key).filter(|k| !held.contains(k)) {
                    held.push(k);
                    emit(&[input(k, 0, KEYBD_EVENT_FLAGS(0))]);
                }
            }
            MacroStep::KeyUp { key } => {
                if let Some(k) = parse_key(key).filter(|k| held.contains(k)) {
                    held.retain(|v| *v != k);
                    emit(&[input(k, 0, KEYEVENTF_KEYUP)]);
                }
            }
            MacroStep::DelayMs { ms } => {
                let delay = remaining.min(*ms);
                remaining -= delay;
                sleep(std::time::Duration::from_millis(delay.into()));
            }
            MacroStep::Text { text } => type_text(text, &mut emit),
            MacroStep::KeyTap { modifiers, key } => tap(modifiers, key, &held, &mut emit),
        }
    }
    for k in held.into_iter().rev() {
        emit(&[input(k, 0, KEYEVENTF_KEYUP)]);
    }
}

fn launch(program: &str, args: &[String]) {
    let _ = std::process::Command::new(program).args(args).spawn();
}

fn is_web_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
    })
}

/// Opens web addresses only: the shell would run a local path.
pub(super) fn open_url(url: &str) {
    let url = url.trim();
    if !is_web_url(url) {
        return;
    }
    open_path(url);
}
pub(super) fn open_path(url: &str) {
    let url = HSTRING::from(url);
    // Starting a browser can take a while, and the shell wants a COM apartment.
    let _ = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            ShellExecuteW(
                HWND::default(),
                w!("open"),
                &url,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if com.is_ok() {
                CoUninitialize();
            }
        });
}

fn thumbwheel_inputs(mode: ThumbwheelMode, steps: i32) -> Vec<INPUT> {
    let forward = steps > 0;
    let repeat = |keys: &[VIRTUAL_KEY]| {
        (0..steps.unsigned_abs())
            .flat_map(|_| chord_inputs(keys))
            .collect()
    };
    match mode {
        ThumbwheelMode::HorizontalScroll => scroll_inputs(steps * WHEEL_NOTCH, 0),
        ThumbwheelMode::Zoom => {
            let mut events = chord_inputs(&[VK_CONTROL]);
            events.splice(1..1, scroll_inputs(0, steps * WHEEL_NOTCH));
            events
        }
        ThumbwheelMode::TabSwitch if forward => repeat(&[VK_CONTROL, VK_TAB]),
        ThumbwheelMode::TabSwitch => repeat(&[VK_CONTROL, VK_SHIFT, VK_TAB]),
        ThumbwheelMode::Volume if forward => repeat(&[VK_VOLUME_UP]),
        ThumbwheelMode::Volume => repeat(&[VK_VOLUME_DOWN]),
        ThumbwheelMode::BrushSize if forward => repeat(&[VK_OEM_6]),
        ThumbwheelMode::BrushSize => repeat(&[VK_OEM_4]),
        ThumbwheelMode::TimelineScrub if forward => repeat(&[VK_RIGHT]),
        ThumbwheelMode::TimelineScrub => repeat(&[VK_LEFT]),
        ThumbwheelMode::WindowCycle if forward => repeat(&[VK_MENU, VK_TAB]),
        ThumbwheelMode::WindowCycle => repeat(&[VK_MENU, VK_SHIFT, VK_TAB]),
        ThumbwheelMode::Brightness | ThumbwheelMode::Custom | ThumbwheelMode::CustomAdjustment => {
            Vec::new()
        }
    }
}

/// Positive steps turn the wheel to the right.
pub(super) fn thumbwheel(mode: ThumbwheelMode, steps: i32) {
    match mode {
        ThumbwheelMode::Brightness => brightness::adjust(steps * BRIGHTNESS_STEP),
        _ => send(&thumbwheel_inputs(mode, steps)),
    }
}

/// Performs the smart action steps that are more than keyboard or mouse input.
pub(super) fn effect(shared: &Arc<Shared>, step: &SmartActionStep, depth: u8) {
    use SmartActionStep::*;
    match step {
        LaunchApp { program, args } => launch(program, args),
        OpenUrl { url } => open_url(url),
        System { action } => system(shared, *action),
        Device { action } => device(shared, action),
        HapticPulse { waveform } => shared.command(HardwareCommand::PlayHapticWaveform {
            device_id: None,
            waveform: *waveform,
        }),
        SwitchProfile { profile } => foreground::toggle_forced_profile(shared, profile),
        LightingPreset {
            effect,
            rgb,
            brightness,
        } => set_lighting(shared, *effect, *rgb, *brightness),
        Action { action } => nested(shared, action, depth + 1),
        _ => {}
    }
}

fn plugin_keys(action: PluginAction) -> &'static [VIRTUAL_KEY] {
    use PluginAction::*;
    match action {
        Dictation => &[VK_LWIN, VK_H],
        WindowsSettings => &[VK_LWIN, VK_I],
        NewVirtualDesktop => &[VK_CONTROL, VK_LWIN, VK_D],
        CloseVirtualDesktop => &[VK_CONTROL, VK_LWIN, VK_F4],
        FileExplorer => &[VK_LWIN, VK_E],
        NotificationCenter => &[VK_LWIN, VK_N],
        BrowserNewTab => &[VK_CONTROL, VK_T],
        BrowserReopenTab => &[VK_CONTROL, VK_SHIFT, VK_T],
        BrowserIncognito => &[VK_CONTROL, VK_SHIFT, VK_N],
        BrowserFind => &[VK_CONTROL, VK_F],
        BrowserDevTools => &[VK_F12],
        BrowserBookmark => &[VK_CONTROL, VK_D],
        BrowserReload => &[VK_CONTROL, VK_R],
        BrowserZoomReset => &[VK_CONTROL, VK_0],
        VscodeCommandPalette => &[VK_CONTROL, VK_SHIFT, VK_P],
        VscodeQuickOpen => &[VK_CONTROL, VK_P],
        VscodeToggleTerminal => &[VK_CONTROL, VK_OEM_3],
        VscodeFormatDoc => &[VK_SHIFT, VK_MENU, VK_F],
        VscodeFindInFiles => &[VK_CONTROL, VK_SHIFT, VK_F],
        VscodeToggleSidebar => &[VK_CONTROL, VK_B],
        VscodeSplitEditor => &[VK_CONTROL, VK_OEM_5],
        VscodeCommentLine => &[VK_CONTROL, VK_OEM_2],
        VscodeGoToDef => &[VK_F12],
        PhotoshopBrushUp => &[VK_OEM_6],
        PhotoshopBrushDown => &[VK_OEM_4],
        PhotoshopNewLayer => &[VK_CONTROL, VK_SHIFT, VK_N],
        PhotoshopMergeVisible => &[VK_CONTROL, VK_SHIFT, VK_MENU, VK_E],
        PhotoshopZoomFit => &[VK_CONTROL, VK_0],
        PhotoshopDeselect => &[VK_CONTROL, VK_D],
        PhotoshopCrop => &[VK_C],
        PhotoshopExport => &[VK_CONTROL, VK_SHIFT, VK_MENU, VK_W],
        PremiereRazor => &[VK_C],
        PremiereRippleDelete => &[VK_SHIFT, VK_DELETE],
        PremiereAddMarker => &[VK_M],
        PremiereFrameBack => &[VK_LEFT],
        PremiereFrameForward => &[VK_RIGHT],
        ZoomToggleMute => &[VK_MENU, VK_A],
        ZoomToggleVideo => &[VK_MENU, VK_V],
        ZoomShareScreen => &[VK_MENU, VK_S],
        ZoomRaiseHand => &[VK_MENU, VK_Y],
        TeamsToggleMute => &[VK_CONTROL, VK_SHIFT, VK_M],
        TeamsToggleVideo => &[VK_CONTROL, VK_SHIFT, VK_O],
        DiscordToggleMute => &[VK_CONTROL, VK_SHIFT, VK_M],
        DiscordToggleDeafen => &[VK_CONTROL, VK_SHIFT, VK_D],
        ExcelAutoSum => &[VK_MENU, VK_OEM_PLUS],
        ExcelFilterToggle => &[VK_CONTROL, VK_SHIFT, VK_L],
        ExcelInsertRow => &[VK_CONTROL, VK_SHIFT, VK_OEM_PLUS],
        PptStartSlideShow => &[VK_F5],
        PptNextSlide => &[VK_RIGHT],
        PptPrevSlide => &[VK_LEFT],
        SpotifyLike => &[VK_MENU, VK_SHIFT, VK_B],
        SpotifyShuffle => &[VK_CONTROL, VK_S],
        SpotifyRepeat => &[VK_CONTROL, VK_R],

        ToggleMicMute | Calculator | PromptBuilder => &[],
    }
}

fn dial_inputs(dial: RingDialKind, steps: i32) -> Vec<INPUT> {
    use RingDialKind::*;
    let mode = match dial {
        Volume => ThumbwheelMode::Volume,
        Brightness => ThumbwheelMode::Brightness,
        Zoom => ThumbwheelMode::Zoom,
        BrushSize => ThumbwheelMode::BrushSize,
        HorizontalScroll => ThumbwheelMode::HorizontalScroll,
        TimelineScrub => {
            return (0..steps.unsigned_abs())
                .flat_map(|_| chord_inputs(&[if steps > 0 { VK_RIGHT } else { VK_LEFT }]))
                .collect()
        }
    };
    thumbwheel_inputs(mode, steps)
}

/// Runs an action from start to finish, as if its control had been tapped.
pub(super) fn execute(shared: &Arc<Shared>, action: &RemapAction) {
    nested(shared, action, 0)
}
pub(super) fn nested(shared: &Arc<Shared>, action: &RemapAction, depth: u8) {
    if depth > 6 {
        return;
    }
    use RemapAction::*;
    match action {
        // Holding has no meaning for a tap; `State::apply` handles these for real controls.
        Passthrough | Disabled | GShiftHold | DpiShiftHold => {}
        Gesture { click, .. } => nested(shared, click, depth + 1),
        KeyChord { modifiers, key } => tap(modifiers, key, &[], send),
        Media { action } => send(&chord_inputs(&[media_key(*action)])),
        System { action } => system(shared, *action),
        TextMacro { text } => type_text(text, send),
        MacroSequence { steps, .. } => {
            let steps = &steps[..steps.len().min(MAX_STEPS)];
            if steps.iter().any(|s| matches!(s, MacroStep::DelayMs { .. })) {
                let steps = steps.to_vec();
                let _ = std::thread::Builder::new()
                    .stack_size(128 * 1024)
                    .spawn(move || run_sequence(&steps, send, std::thread::sleep));
            } else {
                run_sequence(steps, send, std::thread::sleep);
            }
        }
        SmartAction { id } => {
            if let Some(action) = shared.smart_action(id) {
                smart::start_nested(shared, None, action, depth + 1)
            }
        }
        LaunchCommand { program, args } => launch(program, args),
        OpenUrl { url } => open_url(url),
        Device { action } => device(shared, action),
        DpiCycleUp => step_dpi(shared, 1),
        DpiCycleDown => step_dpi(shared, -1),
        SwitchHost { host_index } => switch_host(shared, *host_index),
        ToggleGameMode => toggle_game_mode(shared),
        HapticTest { waveform } => shared.command(HardwareCommand::PlayHapticWaveform {
            device_id: None,
            waveform: *waveform,
        }),
        OpenActionsRing => {
            let (center_x, center_y) = cursor();
            let foreground_exe = shared.state.lock().unwrap().exe.clone();
            (shared.callback)(RemapUiEvent::OpenActionsRing {
                center_x,
                center_y,
                foreground_exe,
            })
        }
        Plugin {
            action: PluginAction::ToggleMicMute,
        }
        | ToggleMicMute => {
            let _ = super::audio::toggle_default_mic_mute();
        }
        Plugin {
            action: PluginAction::Calculator,
        } => launch("calc.exe", &[]),
        Plugin {
            action: PluginAction::PromptBuilder,
        } => {
            let url = shared
                .state
                .lock()
                .unwrap()
                .config
                .general
                .prompt_builder_url
                .clone();
            open_url(&url);
        }
        Plugin { action } => send(&chord_inputs(plugin_keys(*action))),
        SwitchKeyLayer { layer } => shared.state.lock().unwrap().layer2 = *layer == 1,
        RingDial { dial, step } if *step != 0 => {
            let steps = i32::from(*step);
            if *dial == RingDialKind::Brightness {
                thumbwheel(ThumbwheelMode::Brightness, steps)
            } else {
                send(&dial_inputs(*dial, steps))
            }
        }
        RingDial { .. } => {}
        _ => super::actions_v4::run(shared, action, depth),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_macro_releases_held_keys_and_caps_delays() {
        use MacroStep::*;
        let mut steps = vec![
            KeyDown { key: "ctrl".into() },
            KeyDown {
                key: "shift".into(),
            },
            KeyUp {
                key: "control".into(),
            },
            DelayMs { ms: 4900 },
        ];
        steps.resize(MAX_STEPS, DelayMs { ms: u32::MAX });
        steps.push(KeyDown { key: "alt".into() });
        let mut events = vec![];
        let mut elapsed = 0;
        run_sequence(
            &steps,
            |batch| {
                for event in batch {
                    let k = unsafe { event.Anonymous.ki };
                    events.push((k.wVk, k.dwFlags.contains(KEYEVENTF_KEYUP)));
                }
            },
            |d| elapsed += d.as_millis(),
        );
        assert_eq!(elapsed, 5000);
        assert_eq!(
            events,
            [
                (VK_CONTROL, false),
                (VK_SHIFT, false),
                (VK_CONTROL, true),
                (VK_SHIFT, true)
            ]
        );
    }
    #[test]
    fn plugin_chords_and_dials() {
        use PluginAction::*;
        assert_eq!(plugin_keys(VscodeToggleTerminal), &[VK_CONTROL, VK_OEM_3]);
        assert_eq!(
            plugin_keys(PhotoshopExport),
            &[VK_CONTROL, VK_SHIFT, VK_MENU, VK_W]
        );
        assert_eq!(plugin_keys(TeamsToggleMute), plugin_keys(DiscordToggleMute));
        assert!(plugin_keys(ToggleMicMute).is_empty());
        unsafe {
            let events = dial_inputs(RingDialKind::TimelineScrub, -2);
            assert_eq!(events.len(), 4);
            assert_eq!(events[0].Anonymous.ki.wVk, VK_LEFT);
            assert_eq!(
                dial_inputs(RingDialKind::HorizontalScroll, -2)[0]
                    .Anonymous
                    .mi
                    .mouseData as i32,
                -240
            );
            assert_eq!(
                dial_inputs(RingDialKind::Zoom, 2)[1].Anonymous.mi.mouseData,
                240
            );
        }
    }
    #[test]
    fn key_names() {
        for (s, k) in [
            ("a", VK_A),
            ("0", VK_0),
            ("f24", VK_F24),
            ("PgDn", VK_NEXT),
            ("=", VK_OEM_PLUS),
            ("Esc", VK_ESCAPE),
            ("`", VK_OEM_3),
        ] {
            assert_eq!(parse_key(s), Some(k));
        }
        for s in ["F0", "F25", "", "abc", "é"] {
            assert_eq!(parse_key(s), None);
        }
        for (_, vk) in KEYS {
            assert_eq!(parse_key(&key_name(*vk).unwrap()), Some(*vk));
        }
        assert_eq!(key_name(VK_LSHIFT).as_deref(), Some("Shift"));
        assert_eq!(key_name(VK_F24).as_deref(), Some("F24"));
        assert_eq!(key_name(VIRTUAL_KEY(0xff)), None);
    }
    #[test]
    fn thumbwheel_modes() {
        use ThumbwheelMode::*;
        /// Virtual key and direction, or wheel flags and amount.
        fn seen(mode: ThumbwheelMode, steps: i32) -> Vec<(u32, i32)> {
            let describe = |event: INPUT| unsafe {
                if event.r#type == INPUT_KEYBOARD {
                    let k = event.Anonymous.ki;
                    let down = !k.dwFlags.contains(KEYEVENTF_KEYUP);
                    (k.wVk.0.into(), down.into())
                } else {
                    let m = event.Anonymous.mi;
                    (m.dwFlags.0, m.mouseData as i32)
                }
            };
            thumbwheel_inputs(mode, steps)
                .into_iter()
                .map(describe)
                .collect()
        }
        let key = |vk: VIRTUAL_KEY| u32::from(vk.0);
        let (ctrl, shift, tab) = (key(VK_CONTROL), key(VK_SHIFT), key(VK_TAB));
        assert_eq!(
            seen(HorizontalScroll, -2),
            [(MOUSEEVENTF_HWHEEL.0, -2 * WHEEL_NOTCH)]
        );
        assert_eq!(
            seen(Zoom, -1),
            [(ctrl, 1), (MOUSEEVENTF_WHEEL.0, -WHEEL_NOTCH), (ctrl, 0)]
        );
        assert_eq!(
            seen(TabSwitch, 1),
            [(ctrl, 1), (tab, 1), (tab, 0), (ctrl, 0)]
        );
        assert_eq!(seen(TabSwitch, -1)[..3], [(ctrl, 1), (shift, 1), (tab, 1)]);
        let up = key(VK_VOLUME_UP);
        assert_eq!(seen(Volume, 2), [(up, 1), (up, 0), (up, 1), (up, 0)]);
        assert_eq!(seen(Volume, -1)[0].0, key(VK_VOLUME_DOWN));
        assert_eq!(seen(BrushSize, 1)[0].0, key(VK_OEM_6));
        assert_eq!(seen(BrushSize, -1)[0].0, key(VK_OEM_4));
        assert!(seen(Custom, 3).is_empty());
    }
    #[test]
    fn only_web_urls_open() {
        for (url, web) in [
            ("https://example.com/a?b=c", true),
            ("HTTP://example.com", true),
            ("https://", false),
            ("file:///C:/Windows/notepad.exe", false),
            ("C:\\Windows\\notepad.exe", false),
            ("notepad", false),
        ] {
            assert_eq!(is_web_url(url), web, "{url}");
        }
    }
}
