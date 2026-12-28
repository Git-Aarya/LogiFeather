<p align="center">
  <img src="assets/logo-banner.svg" alt="LogiFeather: settings for Logitech mice and keyboards in one small Windows app" width="100%">
</p>

# LogiFeather

**A lightweight alternative to Logitech G HUB, Logi Options+ and Onboard Memory Manager for Windows.** LogiFeather sets up gaming and productivity devices in the same window: DPI stages, button remapping, LIGHTSYNC lighting, macros, onboard profiles and more. It is one native Rust executable of 1.6 MB that uses about 6.5 MB of memory in the tray. It needs no account and sends no telemetry.

[![CI](https://github.com/Git-Aarya/LogiFeather/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Git-Aarya/LogiFeather/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Git-Aarya/LogiFeather?color=0047FF&labelColor=17191D)](https://github.com/Git-Aarya/LogiFeather/releases)
[![License: PolyForm Noncommercial 1.0.0](https://img.shields.io/badge/license-PolyForm_Noncommercial_1.0.0-0047FF?labelColor=17191D)](LICENSE.md)
[![Windows x64](https://img.shields.io/badge/Windows-x64-0047FF?labelColor=17191D)](#quick-start)
[![Rust](https://img.shields.io/badge/Rust-2021-0047FF?labelColor=17191D&logo=rust)](Cargo.toml)
[![Executable size: 1.6 MB](https://img.shields.io/badge/executable-1.6_MB-0047FF?labelColor=17191D)](#comparison)
[![Memory in the tray: about 6.5 MB](https://img.shields.io/badge/idle_RAM-~6.5_MB-0047FF?labelColor=17191D)](#comparison)
[![Stars](https://img.shields.io/github/stars/Git-Aarya/LogiFeather?style=flat&color=0047FF&labelColor=17191D)](https://github.com/Git-Aarya/LogiFeather)
[![Issues](https://img.shields.io/github/issues/Git-Aarya/LogiFeather?color=0047FF&labelColor=17191D)](https://github.com/Git-Aarya/LogiFeather/issues)

![Sensitivity & Scroll page with an MX Master 4, five DPI stages, SmartShift, thumbwheel and Easy-Switch settings](assets/studio-sensitivity.png)

| Assignments & G-Shift | Onboard Memory |
| --- | --- |
| ![Drawing of a mouse with the function of every button and the gesture editor](assets/studio-assignments.png) | ![Five onboard profile slots with DPI stages and buttons](assets/studio-onboard.png) |
| **LIGHTSYNC & Keys** | **Actions Ring** |
| ![Lighting effects, color picker and a keyboard with single painted keys](assets/studio-lighting.png) | ![Editor for the eight bubbles of the Actions Ring](assets/studio-ring.png) |

<sub>The pictures show the real interface with sample devices.</sub>

## Contents

[Quick start](#quick-start) · [Features](#features) · [Comparison](#comparison) · [Supported devices](#supported-devices) · [Configuration](#configuration) · [Privacy and device safety](#privacy-and-device-safety) · [Build from source](#build-from-source) · [Architecture](#architecture) · [Contributing](#contributing)

## Quick start

1. Download `logifeather-windows-x64.exe` and its `.sha256` file from [Releases](https://github.com/Git-Aarya/LogiFeather/releases).
2. Compare the checksum. The output of this command must match the content of the `.sha256` file. Upper and lower case make no difference.

   ```powershell
   Get-FileHash .\logifeather-windows-x64.exe -Algorithm SHA256
   ```

3. Connect the receiver or cable, or pair the device in the Bluetooth settings of Windows. Then run the executable as a normal user and click the feather in the tray.

There is no installer. The executable is not signed, so Windows SmartScreen may ask before the first start. Close G HUB, Logi Options+ and Onboard Memory Manager while you use LogiFeather, because two programs that control the same device disturb each other.

| Option | Purpose |
| --- | --- |
| `--open` | Opens the window right away. |
| `--portable` | Keeps the settings in `logifeather.portable.toml` next to the executable. If that file exists, portable mode is on without the option. |
| `--minimized` | Starts in the tray. The startup entry of Windows uses this option. |
| `--status` | Lists receivers and devices, then exits. In PowerShell, add <code>&#124; Out-String</code> to see the output. |

## Features

LogiFeather shows a function only if the connected device supports it.

| Page | Functions |
| --- | --- |
| **Sensitivity & Scroll** | Up to five DPI stages with a default and a DPI shift stage, separate X and Y speed, report rate, angle snapping, lift-off distance, SmartShift, high-resolution and inverted scrolling, thumbwheel functions, haptic strength and events, Easy-Switch |
| **Assignments & G-Shift** | A drawing of the device with every button that can be changed, a second G-Shift layer, five-way gestures with presets, and separate assignments per device, for all devices or per program |
| **Onboard Memory** | Switching between software and onboard mode, editing, enabling, copying, writing and restoring the profile slots, and import and export of a slot as a file |
| **LIGHTSYNC & Keys** | Effects, color picker, painting of single keys, screen sampler, the same lighting on all devices, Fn key behavior and the keys that Game Mode disables |
| **Smart Actions** | Recording of keys, clicks and pauses, a step editor, repeat modes, and templates to start from |
| **Actions Ring** | Eight bubbles around the pointer, folders with up to eight more, icons, and a separate ring per program |
| **App Profiles** | Profiles from running programs, a file or a preset, each with its own DPI, lighting, thumbwheel function, gestures and assignments |
| **Pairing, Flow & Settings** | Pairing and unpairing on Logi Bolt, LIGHTSPEED and Unifying receivers, Flow between two computers, startup, battery warnings, import and export of all settings |

The tray icon shows the battery level, and a notification warns you when a battery runs low.

## Comparison

LogiFeather uses about **6.5 MB of private memory in the tray** and about **10.5 MB with its window open** [^memory]. The Details tab of Task Manager shows how much your current software uses.

| | LogiFeather | Logitech G HUB | Logi Options+ | Onboard Memory Manager |
| --- | --- | --- | --- | --- |
| Made for | Gaming and productivity devices | Gaming devices | Productivity devices | Onboard memory of gaming mice |
| Size on disk | 1.6 MB, one file | about 650 MB [^size] | about 535 MB [^size] | 12.7 MB download [^omm] |
| Telemetry | None | Can be turned off [^ghub-data] | Can be turned off [^options-data] | Not stated |
| Account | None | Optional, for sync [^ghub-account] | Optional, for backup and sync [^options-account] | None |
| Edits onboard profiles | Yes | Yes | No [^options-account] | Yes |
| Per-app profiles | Yes | Yes | Yes | No |
| Actions Ring and Flow | Yes | No | Yes | No |
| Firmware updates | No, on purpose | Yes | Yes | No |
| Source available | Yes, noncommercial | No | No | No |

Keep the vendor software at hand for firmware updates. LogiFeather never installs firmware.

[^size]: Size of the program folder on one Windows 11 PC in December 2026, with G HUB 2026.8 and Logi Options+ 3.10. Data that the programs store elsewhere is not included.
[^omm]: Version 2.6 according to its [download page](https://support.logi.com/hc/en-hk/articles/38103470390935-Onboard-Memory-Manager).
[^memory]: Private memory of version 1.0.0 on Windows 11 at 125% scaling with an MX Master 4 and a G515 LIGHTSPEED TKL connected. It depends on the devices and the display scaling.
[^ghub-data]: See the [Logitech G product privacy policy](https://www.logitechg.com/en-au/legal/product-privacy-policy.html).
[^options-data]: See [Share diagnostics and usage data](https://support.logi.com/hc/en-001/articles/4404742257047-How-to-change-the-Share-diagnostics-and-usage-data-settings-in-the-Logi-Options-app).
[^ghub-account]: See the [G HUB support page](https://support.logi.com/hc/en-001/articles/4461144061975-What-is-G-HUB-and-how-do-I-set-up-customize-and-troubleshoot-my-Logitech-G-devices).
[^options-account]: See [Options+ account and application settings](https://hub.sync.logitech.com/options/post/options-account-application-settings-4KdikxeEw74Uydc).

## Supported devices

LogiFeather talks HID++ 1.0 and 2.0 (including protocol 4.x) over receivers, USB and Bluetooth LE. Its catalog knows 84 product IDs of receivers and these models:

| Kind | Models in the catalog |
| --- | --- |
| Gaming mice | G Pro Wireless, G Pro X Superlight, G Pro X Superlight 2, G203, G303 Shroud, G305 LIGHTSPEED, G502 HERO, G502 LIGHTSPEED, G502 X, G502 X LIGHTSPEED, G502 X PLUS, G703, G903 |
| Productivity mice | MX Master 4, MX Master 3S, MX Master 3, MX Master 2S, MX Anywhere 3S, MX Anywhere 3, MX Vertical, Lift, M720 |
| Trackballs | MX Ergo |
| Gaming keyboards | G515 LIGHTSPEED TKL, G Pro Mechanical, G Pro X, G Pro X TKL, G Pro X 60, G613, G715, G815, G915, G915 TKL, G915 X |
| Productivity keyboards | MX Keys S, MX Keys, MX Keys Mini, MX Mechanical, MX Mechanical Mini, Craft, Ergo K860, K380 |
| Receivers | Logi Bolt, LIGHTSPEED, Unifying, Nano |

Devices that are missing here are asked which HID++ features they have, so many of them work with a generic drawing.

> [!NOTE]
> **Version 1.0 needs testers.** Detection, battery level and feature discovery are confirmed on real hardware with an MX Master 4 over Logi Bolt and a G515 LIGHTSPEED TKL over LIGHTSPEED. Most other functions and models have only been tested with simulated devices. Please [report how your device works](https://github.com/Git-Aarya/LogiFeather/issues/new?template=device_support.yml).

Game Mode disables single keys in the hardware. It cannot disable combinations such as Alt+Tab or Alt+F4.

## Configuration

Everything can be set in the window. The settings are stored in `%APPDATA%\LogiFeather\config.toml`, or next to the executable in portable mode. After editing the file by hand, choose Reload under Settings file. A file with an error is not loaded, and the message says where the error is.

<details>
<summary><strong>Sections of the settings file</strong></summary>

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

The first enabled profile that matches the program in front wins. Upper and lower case make no difference in program names. Missing bindings fall back to the device and then to the global map. The profiles for editors, browsers, video and games are examples and are off at first.

This profile maps the back button to the previous tab in Firefox:

```toml
[[app_profiles]]
name = "Firefox tabs"
executables = ["firefox.exe"]
enabled = true

[app_profiles.bindings.mouse_back]
kind = "system"
action = "prev_tab"
```

This macro copies the selected text, waits 150 ms and pastes it. Replace an existing table for the same trigger.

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

</details>

<details>
<summary><strong>Gestures, Actions Ring and Smart Actions</strong></summary>

**Gestures.** Tapping the gesture button opens Task View. Hold it and move left or right to switch desktops, up to maximize the window, or down to show the desktop. The action runs when you release the button.

**Actions Ring.** Click a bubble or press its number from 1 to 8. The first bubble is at the top and the others follow clockwise. A click on the center, a right-click, Escape and Backspace leave a folder or close the ring. The ring does not take the keyboard focus, so a chosen shortcut goes to the program you were using.

**Smart Actions.** Create one from a template or record it. The recorder stops after two minutes or 500 steps. An action can run once, repeat while the button is held, repeat until the next press, or run separate steps on press and on release. Input goes to the focused window, even if the focus changes during a pause.

</details>

<details>
<summary><strong>Flow between two computers</strong></summary>

Flow links two computers on the same local network that both run LogiFeather. Rest the pointer against the chosen screen edge to move the linked devices to the other computer, together with the text on the clipboard if you turn that on.

Enter the same shared key of at least 12 characters on both computers, the address of the other one, and the Easy-Switch channel under which your devices know it. Windows may ask whether LogiFeather may accept connections. Flow is off by default, and no port is open while it is off.

</details>

## Privacy and device safety

- **No administrator rights, no telemetry, no account.** The only network function is Flow, which is off by default and links two computers on your local network.
- **No firmware changes.** LogiFeather contains no firmware update function.
- **Onboard profiles are written only when you ask for it**, by writing, copying or restoring a slot. They stay on the device without LogiFeather.
- **App profiles stay on your PC.** LogiFeather compares the name of the program in front with your profiles and does not store or send it.

Flow encrypts the clipboard text with a key derived from the shared key. The settings file and its exports contain that key in plain text, so treat them as private. Import only files you trust, because an action can start programs with the permissions of your account.

[SECURITY.md](SECURITY.md) explains how to report a vulnerability.

## Build from source

Install stable [Rust](https://rustup.rs) 1.94 or newer for `x86_64-pc-windows-msvc`, and the Visual Studio Build Tools with "Desktop development with C++" and a Windows SDK.

```powershell
git clone https://github.com/Git-Aarya/LogiFeather.git
cd LogiFeather
cargo test
cargo build --release
.\target\release\logifeather.exe --open --portable
```

## Architecture

LogiFeather uses the Win32 API directly through the [`windows`](https://crates.io/crates/windows) crate. It has no web view, no UI framework and no background service.

| Path | Contents |
| --- | --- |
| [`src/main.rs`](src/main.rs) | Start, command line, tray controller, and the connection between all parts |
| [`src/hid/`](src/hid) | Device discovery, HID and Bluetooth LE transport, the HID++ protocol, and one module per group of features |
| [`src/catalog.rs`](src/catalog.rs) | Product IDs, control names, and the button positions in the device drawings |
| [`src/remap/`](src/remap) | Input hooks, gestures, macros, Smart Actions and the program in front |
| [`src/ui/`](src/ui) | Software renderer, widgets, tray icon, Actions Ring overlay, and the pages in `studio/` |
| [`src/flow.rs`](src/flow.rs) | Encrypted link to a second computer |
| [`src/config.rs`](src/config.rs) | Settings file, profiles and saved device settings |
| [`src/types.rs`](src/types.rs) | Types shared by all parts |

## Contributing

Reports from devices we cannot test are the most useful contribution. [CONTRIBUTING.md](CONTRIBUTING.md) explains the workflow, how to add a device, and the rules that keep hardware safe. Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md). The [changelog](CHANGELOG.md) lists what is new.

## License

Free to use, change and share for anything that isn't commercial, under the [PolyForm Noncommercial License 1.0.0](LICENSE.md). Selling it, or using it to make money, isn't allowed. Contributions are welcome and are published under the same terms.

LogiFeather is an independent source-available project and is not affiliated with or endorsed by Logitech. Logitech, Logi, G HUB, Logi Options+, LIGHTSPEED, LIGHTSYNC, Logi Bolt and the product names are trademarks of their owner.
