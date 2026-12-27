# Changelog

All notable changes to this project are listed in this file. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the version numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Full AI Assistant Suite (Free Web Auto-Paste, Direct Cloud API & Local Models + Screenshots):**
  - **Multi-Provider Support:** choose your preferred AI tool globally or per action — **ChatGPT, Claude, Gemini, Grok, Perplexity, Ollama (Local), LM Studio (Local), Custom API, or Custom Web URL**.
  - **Free Web Auto-Paste Mode (No API Key):** automatically copies the selected text (`Ctrl+C`), optionally attaches a screenshot via `CF_DIB`, opens the chosen AI web app in your browser, pastes the screenshot + pre-built/custom prompt + selected text after a configurable load delay, and optionally submits (`Enter`).
  - **Direct Cloud API & Local Model Mode:** masked API key entry encrypted locally per-user with Windows **DPAPI** (automatically redacted on config export) plus environment-variable fallback; one-click **Detect Local Models** discovery for local **Ollama** and **LM Studio** servers; native Vision PNG image uploads; and configurable output delivery (**Floating Popup**, **Paste Into App**, or **Copy to Clipboard**).
  - **Native DPI-Aware Screenshot Capture (`src/ui/capture.rs`):** attach **Active Window**, **Full Screen**, **Interactive Select Screen Area** (dimmed full-desktop drag snip overlay), or **Interactive Select a Window** (live window hover highlight picker) with a zero-dependency pure-Rust compressed PNG encoder and Win32 `CF_DIB` clipboard output.
  - **Floating AI Response Popup (`src/ui/ai_popup.rs`):** lightweight non-focus-stealing dark popup near the cursor with word-wrapped scrollable responses, **Copy**, **Paste Into App**, and `Esc`/Close.
  - **Per-Action AI Editor & Catalog Presets:** configure any AI action with quick prompt chips (*Summarize, Rewrite, Fix Grammar, Explain Code, Explain Screenshot, Extract Text (OCR)*), AI tool override, execution mode, selected text toggle, screenshot mode, and auto-submit, plus built-in *Ask About Area*, *Ask About Window*, *Extract Text (OCR)*, and per-provider presets.
- **Redesigned, Physically Accurate MX Master 4 Visuals & Assignments:**
  - Bespoke sculpted MX Master 4 vector illustration with metallic MagSpeed scroll wheel, Mode Shift pill & status LED, knurled horizontal Thumbwheel, and dotted tactile Haptic Sense Panel.
  - Fixed real-world MX Master 4 button order (**Gesture Button** in front of **Forward** → **Back** → **Haptic Sense Panel**), filtered virtual HID++ `0x1B04` controls (e.g., virtual `0x00D7`) and duplicate alias CIDs from physical diagram hotspots, and arranged uncluttered side-aligned callouts with a docked Thumbwheel bar below.
  - Added detailed HID++ `0x1B04` control reporting to `--probe`.
- **Universal Searchable Action & Automation Engine (140+ Built-In Actions):** live multi-word search, Favorites, and 13 categorized action families available across the Actions Ring, Mouse Buttons, 5-Way Gestures, Thumbwheel, Keyboard KEYCONTROL, and Smart Actions:
  - **Composable Automations:** Multi-Action inline sequences, Multi-Toggle multi-state cyclers (with live state banners & haptic feedback), Delayed & Repeating Timers, Custom Adjustments (arbitrary CW / CCW / Press scroll-dial actions), hidden PowerShell / CMD / Script runner with optional clipboard output capture, native WinHTTP Webhooks (`GET`/`POST`/`PUT`/`PATCH`/`DELETE` with `{{clipboard}}` substitution), vendor-agnostic AI Assistant & Clipboard Prompt Actions (custom endpoint URL + model + env-var key), and custom Toast Notifications.
  - **Windows Settings & Direct OS Controls:** 38+ `ms-settings:` deep links (plus custom URIs), WMI/DDC-CI Screen Brightness Up/Down/Set/Reset, WASAPI Per-App Active-Window Volume & Mute, Default Audio Output Switcher, Dark/Light Theme toggle, Power Plans (Balanced / High Performance / Power Saver), Display Off, Sleep, Hibernate, Empty Recycle Bin, Window Always-On-Top, Center Window, Move to Next Monitor, Activate Menu Bar, Virtual Desktop management, and Keyboard Layout switcher.
  - **15 Clipboard Transforms:** Clear, Unformat, Paste Plain Text, Lowercase, UPPERCASE, Title Case, Toggle Case, Trim Whitespace, URL Encode/Decode, HTML Encode/Decode, Base64 Encode/Decode, and Pretty-Print JSON.
  - **Date, Time & Live Widgets:** Date, Time, Date & Time, ISO Date, Day of Year, ISO Week Number, astronomical Moon Phase, Unix Timestamp, Stopwatch (Start/Pause/Lap/Reset), Countdown & Pomodoro Timers, Beats Per Minute (BPM) Tap Tempo, Bell / Chime, and WAV Play Sound.
  - **Mouse & Keyboard Primitives:** Mouse Click (Single/Double/Triple + optional coordinates), Mouse Scroll, Relative/Absolute Cursor Move, and arbitrary UTF-16 Unicode Character injection (`U+XXXX`).
- **Complete Keyboard Parity (Dedicated Game Mode, KEYCONTROL & LIGHTSYNC):**
  - Dedicated **Game Mode** sidebar page for keyboards with live hardware badge, Auto-Enable on Fullscreen/Game Profile, interactive 87-key click-to-disable diagram, quick presets, saved custom key-mask presets, and software key-blocking fallback alongside HID++ `0x4522` hardware masking.
  - Full **KEYCONTROL** with glowing G-Shift toggle, configurable keyboard **G-Shift trigger key**, All Keys / Function Keys (`Fn` invert) / Macros tabs, and 6 assignment layers.
  - **LIGHTSYNC** with 7 built-in Preset Animations (*Ocean Wave, Red Alert, Vertigo, Contrast, Lightning, Fire, Rainbow Wave*), saved named custom animations, Freestyle per-key **Zone Brushes** (`WASD`, `Arrows`, `F-Row`, `Numbers`, `Modifiers`), and live **Inactivity Dim & Sleep** lighting timers.
- **Complete Mouse Parity:** dedicated Haptics Studio expanded to all 14 event triggers (including App Switch, Desktop Switch, Timer Alarm, Toggle State Changed, Copy/Paste) with per-event 16-waveform pickers, live Test buttons, and Battery Saver auto-mute threshold; Scroll Speed multiplier, Thumbwheel sensitivity & Custom Adjustments, and full 5-way Gesture customization.
- **Device-Dependent Studio Navigation:** sidebar splits into `DEVICE` and `GLOBAL` sections and only shows pages supported by the currently selected device (e.g., selecting a keyboard hides Sensitivity, Actions Ring, and Haptics; selecting a productivity mouse hides LIGHTSYNC and Gaming OMM).
- **Floating Actions Ring & Studio:** rebuilt radial overlay with detached circular floating bubbles, translucent center gap, soft drop shadows, directional hub indicator arc, hover scale-up, 9-bubble nested folders, Hold-and-Flick & Tap-to-Toggle trigger modes, live scroll-wheel dials (Volume, Zoom, Brush Size, Timeline Scrub, Tab Switch, Brightness, Horizontal Scroll, Window Cycle), 60+ built-in Plugin Actions across 9 app categories, 6 curated per-app ring presets, and a split drag-and-drop Actions Ring Studio.
- **Dedicated Haptics Studio:** dedicated page for tactile-feedback mice with 4 presets, intensity slider, 16-waveform live test grid, 9 event triggers, and haptic thumb-button configuration.
- **87-Key KEYCONTROL & Visual Game Mode:** full TKL keyboard layout with 6 assignment layers (`Base`, `G-Shift`, `Layer 2`, `Shift`, `Ctrl`, `Alt`), on-demand low-level keyboard hook, and click-to-disable Game Mode key masking.
- **LIGHTSYNC Animations & WASAPI Audio Visualizer:** added Starlight and EchoPress presets, a multi-frame Custom Animation editor (up to 16 frames, 50–3000 ms), and a native Windows WASAPI loopback Audio Visualizer running inside the existing HID worker thread (0% CPU when off).
- **Global Mic Mute, Power Mode & Smart Action Triggers:** added native Windows WASAPI default microphone mute toggle, HI/LO report-rate Power Mode for gaming mice, `OnAppFocus` and `Hotkey` Smart Action triggers, and 11 new built-in templates.

## [1.0.0] - 2026-12-26

First release. Detection, battery level and feature discovery are confirmed on real hardware with an MX Master 4 and a G515 LIGHTSPEED TKL. Most other functions and models have only been tested with simulated devices, so please [report how your device works](https://github.com/Git-Aarya/LogiFeather/issues/new?template=device_support.yml).

### Added

- **Devices:** discovery over Logi Bolt, LIGHTSPEED, Unifying and Nano receivers, USB and Bluetooth LE, with a catalog of 84 product IDs and generic HID++ 1.0 and 2.0 support for other models. Battery level in the tray icon and warnings for low batteries. Saved settings return when a device wakes up.
- **Sensitivity & Scroll:** up to five DPI stages with default and DPI shift stage, separate X and Y speed, report rate, angle snapping, lift-off distance, SmartShift, high-resolution and inverted scrolling, thumbwheel functions, haptic feedback and Easy-Switch.
- **Assignments & G-Shift:** device drawings with all buttons that can be changed, a G-Shift layer, five-way gestures, and assignments per device, for all devices or per program.
- **Onboard Memory:** software and onboard mode, editing, enabling, copying, writing and restoring of profile slots, and import and export of slots.
- **LIGHTSYNC & Keys:** effects, painting of single keys, screen sampler, synchronized lighting, Fn key behavior and Game Mode keys.
- **Smart Actions:** recorder, step editor, repeat modes and templates.
- **Actions Ring:** eight bubbles at the pointer, folders, icons and a separate ring per program.
- **App Profiles:** DPI, lighting, thumbwheel function, gestures and assignments that follow the program in front.
- **Pairing and Flow:** pairing and unpairing on receivers, and an encrypted link that moves devices and clipboard text to a second computer.
- **Settings:** portable mode, start with Windows, import and export, and the options `--open`, `--minimized`, `--portable` and `--status`.

[Unreleased]: https://github.com/Git-Aarya/LogiFeather/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/Git-Aarya/LogiFeather/releases/tag/v1.0.0
