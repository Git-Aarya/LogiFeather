use crate::types::{
    GesturePreset, HapticWaveform, KeyMod, MacroRepeatMode, MediaAction, MouseButtonKind,
    PressKind, RemapAction, RgbEffectKind, SmartAction, SmartActionStep, SysAction,
};

/// Expands a preset into the five directions of a gesture. `None` for [`GesturePreset::Custom`].
pub fn gesture_preset_action(preset: GesturePreset, threshold_px: i32) -> Option<RemapAction> {
    use SysAction::*;
    let system = |action| RemapAction::System { action };
    let media = |action| RemapAction::Media { action };
    let keys = |modifiers: &[KeyMod], key: &str| RemapAction::KeyChord {
        modifiers: modifiers.to_vec(),
        key: key.into(),
    };
    let [click, up, down, left, right] = match preset {
        GesturePreset::Custom => return None,
        GesturePreset::WindowManagement => [
            system(TaskView),
            system(MaximizeWindow),
            system(MinimizeWindow),
            system(SnapWindowLeft),
            system(SnapWindowRight),
        ],
        GesturePreset::VirtualDesktops => [
            system(TaskView),
            system(TaskView),
            system(ShowDesktop),
            system(VirtualDesktopLeft),
            system(VirtualDesktopRight),
        ],
        GesturePreset::MediaControls => [
            media(MediaAction::PlayPause),
            media(MediaAction::VolumeUp),
            media(MediaAction::VolumeDown),
            media(MediaAction::PrevTrack),
            media(MediaAction::NextTrack),
        ],
        GesturePreset::Navigation => [
            system(TaskView),
            system(PrevTab),
            system(NextTab),
            system(BrowserBack),
            system(BrowserForward),
        ],
        // Ctrl+Shift+Plus and Ctrl+Shift+Minus rotate pages in the common PDF readers.
        GesturePreset::ZoomRotate => [
            keys(&[KeyMod::Ctrl], "0"),
            system(ZoomIn),
            system(ZoomOut),
            keys(&[KeyMod::Ctrl, KeyMod::Shift], "Minus"),
            keys(&[KeyMod::Ctrl, KeyMod::Shift], "Plus"),
        ],
    }
    .map(Box::new);
    Some(RemapAction::Gesture {
        click,
        up,
        down,
        left,
        right,
        threshold_px,
    })
}

/// Ready-made smart actions. Bindings may name these IDs without copying them into the config.
pub fn smart_action_presets() -> Vec<SmartAction> {
    use SmartActionStep::*;
    let chord = |modifiers: &[KeyMod], key: &str| KeyChord {
        modifiers: modifiers.to_vec(),
        key: key.into(),
    };
    let preset = |id: &str, name: &str, category: &str, steps| SmartAction {
        id: format!("preset:{id}"),
        name: name.into(),
        category: category.into(),
        steps,
        ..Default::default()
    };
    vec![
        preset(
            "meeting-ready",
            "Meeting Ready",
            "Productivity",
            vec![
                LaunchApp {
                    program: "ms-teams.exe".into(),
                    args: vec![],
                },
                LightingPreset {
                    effect: RgbEffectKind::Static,
                    rgb: [220, 235, 255],
                    brightness: 50,
                },
            ],
        ),
        preset(
            "coding-setup",
            "Coding Setup",
            "Development",
            vec![
                LaunchApp {
                    program: "code".into(),
                    args: vec![],
                },
                LaunchApp {
                    program: "wt.exe".into(),
                    args: vec![],
                },
            ],
        ),
        preset(
            "gaming-mode",
            "Gaming Mode",
            "Gaming",
            vec![
                LightingPreset {
                    effect: RgbEffectKind::Breathing,
                    rgb: [255, 55, 25],
                    brightness: 75,
                },
                HapticPulse {
                    waveform: HapticWaveform::Completed,
                },
            ],
        ),
        preset(
            "window-tidy",
            "Window Tidy",
            "Productivity",
            vec![
                System {
                    action: SysAction::SnapWindowLeft,
                },
                DelayMs { ms: 200 },
                chord(&[], "Esc"),
            ],
        ),
        preset(
            "creative-export",
            "Creative Export",
            "Editing",
            vec![
                chord(&[KeyMod::Ctrl, KeyMod::Shift, KeyMod::Alt], "W"),
                HapticPulse {
                    waveform: HapticWaveform::Completed,
                },
            ],
        ),
        preset(
            "focus-work",
            "Focus Work Mode",
            "Productivity",
            vec![
                Media {
                    action: MediaAction::VolumeMute,
                },
                LightingPreset {
                    effect: RgbEffectKind::Static,
                    rgb: [0x00, 0x47, 0xFF],
                    brightness: 40,
                },
                HapticPulse {
                    waveform: HapticWaveform::Completed,
                },
            ],
        ),
        // Windows 11 mutes the microphone in every call app that supports the shortcut.
        preset(
            "meeting-mute",
            "Meeting Mute",
            "Productivity",
            vec![
                chord(&[KeyMod::Win, KeyMod::Alt], "K"),
                HapticPulse {
                    waveform: HapticWaveform::SharpStateChange,
                },
            ],
        ),
        preset(
            "vscode-terminal",
            "VS Code Terminal",
            "Development",
            vec![chord(&[KeyMod::Ctrl], "`")],
        ),
        preset(
            "clean-paste",
            "Copy-Paste Clean",
            "Editing",
            vec![
                chord(&[KeyMod::Ctrl], "C"),
                DelayMs { ms: 120 },
                chord(&[KeyMod::Ctrl, KeyMod::Shift], "V"),
            ],
        ),
        preset(
            "private-tab",
            "Browser New Private Tab",
            "Browsing",
            vec![chord(&[KeyMod::Ctrl, KeyMod::Shift], "N")],
        ),
        SmartAction {
            repeat_mode: MacroRepeatMode::RepeatWhileHolding,
            ..preset(
                "rapid-tap",
                "Gaming Rapid-Tap",
                "Gaming",
                vec![
                    MouseButton {
                        button: MouseButtonKind::Left,
                        press: PressKind::Click,
                    },
                    DelayMs { ms: 50 },
                ],
            )
        },
        preset(
            "snap-left",
            "Window Snap Left",
            "Windows",
            vec![System {
                action: SysAction::SnapWindowLeft,
            }],
        ),
        preset(
            "snap-right",
            "Window Snap Right",
            "Windows",
            vec![System {
                action: SysAction::SnapWindowRight,
            }],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remap::executor::parse_key;

    #[test]
    fn gesture_presets_are_complete() {
        assert_eq!(gesture_preset_action(GesturePreset::Custom, 38), None);
        for &preset in GesturePreset::all() {
            let Some(RemapAction::Gesture {
                click,
                up,
                down,
                left,
                right,
                threshold_px,
            }) = gesture_preset_action(preset, 50)
            else {
                assert_eq!(preset, GesturePreset::Custom);
                continue;
            };
            assert_eq!(threshold_px, 50);
            for action in [click, up, down, left, right] {
                if let RemapAction::KeyChord { key, .. } = &*action {
                    assert!(parse_key(key).is_some(), "{key}");
                }
            }
        }
    }

    #[test]
    fn smart_presets_are_valid() {
        let presets = smart_action_presets();
        for (i, action) in presets.iter().enumerate() {
            assert!(presets[..i].iter().all(|p| p.id != action.id));
            assert!(!action.steps.is_empty());
            for step in &action.steps {
                if let SmartActionStep::KeyChord { key, .. } = step {
                    assert!(parse_key(key).is_some(), "{key}");
                }
            }
        }
    }
}
