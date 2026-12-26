# Changelog

All notable changes to this project are listed in this file. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the version numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
