# LogiFeather

A featherweight, zero-Electron Windows alternative to Logitech G HUB and Logi Options+. LogiFeather targets **under 10 MB of private working set in the tray**. Actual memory use depends on connected devices and whether the control window is open.

The interface pairs a dark obsidian background with electric cobalt controls. Open the Control Deck from the tray to inspect devices. The eight-slice Actions Ring puts shortcuts around the pointer.

## Getting started

1. Download `logifeather-windows-x64.exe` and its `.sha256` file from [Releases](https://github.com/Git-Aarya/LogiFeather/releases).
2. Compare the digest from `Get-FileHash .\logifeather-windows-x64.exe -Algorithm SHA256` with the downloaded checksum.
3. Connect the receiver or USB cable, or pair the peripheral in Windows Bluetooth settings. Run the executable as a standard user.

If the device is busy, exit other utilities that control the same receiver and refresh. Features vary by firmware, connection, and which HID++ interfaces Windows exposes.

| Area | Supported operations on compatible devices |
| --- | --- |
| Connection | HID++ 1.0 and 2.0 over Windows HID, plus native WinRT Bluetooth LE direct GATT |
| Battery | Unified Battery, legacy status and voltage reports, BLE battery percentage |
| Pointer | DPI stages, report rate, high-resolution scrolling, MagSpeed SmartShift and thumbwheel direction |
| MX Master 4 | Separate thumb action button and Haptic Sense Panel bindings, haptic feedback and Actions Ring shortcuts |
| G305 LIGHTSPEED | Receiver detection, battery readings and pointer settings when exposed |
| G515 LIGHTSPEED TKL and G Pro Mechanical | RGB effects, onboard profiles and keyboard settings when exposed |
| Easy-Switch | Select a paired host. A host change can disconnect the current PC. |
| Remapping | Per-app profiles, four-way gestures, media controls, key chords, text and timed macros |

Live checks confirmed the MX Master 4 over Logi Bolt and the G515 LIGHTSPEED TKL over LIGHTSPEED. The G Pro Mechanical and G305 are also in the device catalog. LogiFeather probes other HID++ 1.0 and 2.0 devices for available features, including over BLE GATT on compatible devices.

## Command line

| Flag | Purpose |
| --- | --- |
| `--status` | Probe attached devices and exit. Use `cargo run -- --status` for console output in a development build. |
| `--minimized` | Start in the tray. The Windows startup entry uses this flag. |
| `--portable` | Use settings beside the executable. An existing `logifeather.portable.toml` there also selects portable mode. |

## Configuration

The default file is `%APPDATA%\LogiFeather\config.toml`. Use a writable directory for portable mode. Close the application before editing settings by hand.

| TOML section | Contents |
| --- | --- |
| `[general]` | Startup, polling interval (90 seconds), battery alerts (15%), remapping and visual effects |
| `[devices."<device ID>"]` | Optional DPI, report rate, scroll, haptic, lighting, keyboard and profile overrides |
| `[global_bindings.<trigger>]` | One action per trigger, including `mouse_back`, `gesture_button`, `action_button`, `haptic_panel`, `"cid:0x00c3"` and `"g_key:1"` |
| `[[app_profiles]]` | Executable names, enabled state, optional DPI, bindings and optional ring override |
| `[[actions_ring]]` | Exactly eight entries with a label, subtitle and action |

The first enabled profile matching the foreground executable wins. Name matching ignores ASCII case. Missing bindings fall back to the global map. The editor, browser, video and gaming examples are disabled initially.

Append this profile to map the back button to the previous tab in Firefox.

```toml
[[app_profiles]]
name = "Firefox tabs"
executables = ["firefox.exe"]
enabled = true

[app_profiles.bindings.mouse_back]
kind = "system"
action = "prev_tab"
```

By default, tapping the gesture button opens Task View. Hold and move left or right to switch desktops, up to maximize, or down to show the desktop. Release to execute. The default threshold is 38 pixels when using cursor movement. Supported devices can supply raw motion instead.

### Shortcuts and timed macros

In builds with interactive shortcut recording, select a binding in the Control Deck, start recording and press the key combination you want to assign. For a sequence of actions, edit the TOML file.

This example copies selected text, waits 150 ms and pastes it. On an MX Master 4, it changes the thumb action button without changing the Haptic Sense Panel. Replace any existing table for the same trigger.

```toml
[global_bindings.action_button]
kind = "macro_sequence"
name = "Copy and paste"
steps = [
    { step = "key_tap", modifiers = ["ctrl"], key = "C" },
    { step = "delay_ms", ms = 150 },
    { step = "key_tap", modifiers = ["ctrl"], key = "V" },
]
```

Use `key_down` and `key_up` with a `key` field to hold and release a key, or `{ step = "text", text = "Hello" }` to type text. Each run executes up to 64 steps, waits at most 5,000 ms in total and releases keys still held by the sequence. Timed macros run in the background. Input goes to the focused window, even if the focus changes during a delay.

## Privacy and device safety

LogiFeather requires no administrator privileges, collects no telemetry and does not flash firmware. Hardware changes such as onboard profiles can persist on the device. Per-app matching reads the foreground executable name locally. Only import trusted TOML files. A `launch_command` binding can run programs with your account's permissions.

## Build on Windows

Install stable Rust for `x86_64-pc-windows-msvc`, Visual Studio Build Tools with Desktop development with C++, and a Windows SDK.

```powershell
cargo test
cargo clippy --all-targets
cargo build --release
```

The executable is `target\release\logifeather.exe`. CI checks that it is smaller than 12 MB. Version tags matching `v*` publish the x64 executable and SHA256 checksum.

Licensed under MIT.
