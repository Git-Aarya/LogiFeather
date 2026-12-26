# LogiFeather

A featherweight Windows alternative to Logitech G HUB, Logi Options+ and Onboard Memory Manager. It is one small native executable without Electron, a web view or a background service. LogiFeather targets **under 10 MB of private memory in the tray** and under 15 MB with its window open. Actual memory use depends on connected devices and display scaling.

Click the tray icon to open the studio. Its left side lists the connected devices with their battery level. The pages below it cover everything from pointer speed to receiver pairing.

## Getting started

1. Download `logifeather-windows-x64.exe` and its `.sha256` file from [Releases](https://github.com/Git-Aarya/LogiFeather/releases).
2. Compare the digest from `Get-FileHash .\logifeather-windows-x64.exe -Algorithm SHA256` with the downloaded checksum.
3. Connect the receiver or USB cable, or pair the peripheral in Windows Bluetooth settings. Run the executable as a standard user.

If the device is busy, exit other utilities that control the same receiver and refresh. Features vary by firmware, connection, and which HID++ interfaces Windows exposes.

## What it does

Each function appears only when the connected device supports it.

| Page | Functions |
| --- | --- |
| Sensitivity & Scroll | Up to five DPI stages with a default and a DPI shift stage, separate X and Y speed, report rate, angle snapping, lift-off distance, SmartShift, high-resolution and inverted scrolling, thumbwheel functions, haptic strength and events, Easy-Switch |
| Assignments & G-Shift | A drawing of the device with every button that can be changed, a second G-Shift layer, five-way gestures with presets, and separate assignments per device, for all devices or per program |
| Onboard Memory | Switch between software and onboard mode, edit, enable, copy, write and restore the profile slots, and import or export a slot as a file |
| LIGHTSYNC & Keys | Effects, color picker, painting of single keys, screen sampler, the same lighting on all devices, Fn key behavior and the keys that Game Mode disables |
| Smart Actions | Recording of keys, clicks and pauses, a step editor, repeat modes, and templates to start from |
| Actions Ring | Eight bubbles around the pointer, folders with up to eight more, icons, and a separate ring per program |
| App Profiles | Profiles from running programs, a file or a preset, each with its own DPI, lighting, thumbwheel function, gestures and assignments |
| Pairing, Flow & Settings | Pairing and unpairing on Logi Bolt, LIGHTSPEED and Unifying receivers, Flow between two computers, startup, battery warnings, import and export of all settings |

LogiFeather talks HID++ 1.0 and 2.0 over Windows HID and over Bluetooth LE.

Live checks confirmed the MX Master 4 over Logi Bolt and the G515 LIGHTSPEED TKL over LIGHTSPEED. The G Pro Mechanical and G305 are also in the device catalog. Other HID++ 1.0 and 2.0 devices are probed for the features they report.

The hardware functions of Game Mode cover single keys. Combinations such as Alt+Tab and Alt+F4 cannot be disabled that way.

## Command line

| Flag | Purpose |
| --- | --- |
| `--status` | Probe attached devices and exit. Use `cargo run -- --status` for console output in a development build. |
| `--open` | Open the window even when the settings say to start hidden. |
| `--minimized` | Start in the tray. The Windows startup entry uses this flag. |
| `--portable` | Use settings beside the executable. An existing `logifeather.portable.toml` there also selects portable mode. |

## Configuration

The default file is `%APPDATA%\LogiFeather\config.toml`. Use a writable directory for portable mode. After editing the file by hand, choose Reload under Settings file. A file with an error is not loaded, and the message says where the error is.

| TOML section | Contents |
| --- | --- |
| `[general]` | Startup, polling interval (90 seconds), battery alerts (15%), remapping, synced lighting and visual effects |
| `[devices."<device ID>"]` | Saved DPI stages, report rate, scroll, haptic, lighting, keyboard and onboard settings, plus `bindings` and `gshift_bindings` of that device |
| `[global_bindings.<trigger>]` | One action per trigger, including `mouse_back`, `gesture_button`, `action_button`, `haptic_panel`, `"cid:0x00c3"` and `"g_key:1"` |
| `[global_gshift_bindings.<trigger>]` | The same while a button with the G-Shift action is held |
| `[[app_profiles]]` | Executable names, enabled state, and optional DPI, lighting, thumbwheel mode, gestures, bindings and ring |
| `[[actions_ring]]` | Exactly eight entries with a label, icon and action. An entry with `folder_children` opens a second ring. |
| `[[smart_actions]]` | Steps, release steps and repeat mode of each smart action |
| `[flow]` | Address, screen edge, port and shared key of the other computer |

The first enabled profile matching the foreground executable wins. Name matching ignores ASCII case. Missing bindings fall back to the device and then to the global map. The editor, browser, video and gaming examples are disabled initially.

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

### Actions Ring

Click a bubble or press its number from 1 to 8. The first bubble is at the top and the others follow clockwise. Clicking the center, a right-click, Escape and Backspace leave a folder or close the ring. The ring does not take the keyboard focus, so a chosen shortcut goes to the program you were using.

### Smart actions

Create one from a template or record it. The recorder stops after two minutes or 500 steps. An action can run once, repeat while the button is held, repeat until the next press, or run separate steps on press and on release.

Timed macros can also be written into the TOML file. This example copies selected text, waits 150 ms and pastes it. Replace any existing table for the same trigger.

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

Input goes to the focused window, even if the focus changes during a delay.

### Flow

Flow links two computers on the same local network that both run LogiFeather. Rest the pointer against the chosen screen edge to move the linked devices to the other computer, and the text on the clipboard if that is enabled.

Enter the same shared key of at least 12 characters on both computers, the address of the other one, and the Easy-Switch channel under which your devices know it. Windows may ask whether LogiFeather may accept connections. Flow is off by default, and no port is open while it is off.

## Privacy and device safety

LogiFeather requires no administrator privileges, collects no telemetry and does not flash firmware. Onboard profiles are written to the device only when you choose to write, copy or restore a slot, and they stay there without LogiFeather. Per-app matching reads the foreground executable name locally.

Flow encrypts clipboard text with a key derived from the shared key. The settings file and its exports contain that key in plain text, so treat them as private. Only import files you trust, because an action can run programs with your account's permissions.

## Build on Windows

Install stable Rust for `x86_64-pc-windows-msvc`, Visual Studio Build Tools with Desktop development with C++, and a Windows SDK.

```powershell
cargo test
cargo clippy --all-targets
cargo build --release
```

The executable is `target\release\logifeather.exe`. CI checks that it is smaller than 12 MB. Version tags matching `v*` publish the x64 executable and SHA256 checksum.

Licensed under MIT.
