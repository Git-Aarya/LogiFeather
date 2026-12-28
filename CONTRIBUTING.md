# Contributing to LogiFeather

Thank you for helping. Reports from real hardware are as valuable as code, because nobody owns every device.

- **Your device is missing or behaves oddly:** use the [device support form](https://github.com/Git-Aarya/LogiFeather/issues/new?template=device_support.yml).
- **Something is broken:** use the [bug report form](https://github.com/Git-Aarya/LogiFeather/issues/new?template=bug_report.yml).
- **You have an idea:** use the [feature request form](https://github.com/Git-Aarya/LogiFeather/issues/new?template=feature_request.yml) before you write a large change, so that nobody works in vain.
- **You found a security problem:** follow [SECURITY.md](SECURITY.md) instead of opening an issue.

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Set up

You need Windows 10 or 11 on x64, stable Rust 1.94 or newer for `x86_64-pc-windows-msvc`, and the Visual Studio Build Tools with "Desktop development with C++" and a Windows SDK.

```powershell
git clone https://github.com/Git-Aarya/LogiFeather.git
cd LogiFeather
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

CI runs the same three checks with the Rust version named in [`ci.yml`](.github/workflows/ci.yml). A newer clippy may report more.

The tests need no Logitech hardware. One test that does is ignored by default.

### Run a development build

Only one copy of LogiFeather can run at a time. A second start brings the first one to the front, so close it in the tray before you test. Copy the build to a folder of its own and use portable mode to keep your own settings unchanged:

```powershell
New-Item -ItemType Directory -Force "$env:TEMP\logifeather-dev" | Out-Null
Copy-Item target\release\logifeather.exe "$env:TEMP\logifeather-dev"
& "$env:TEMP\logifeather-dev\logifeather.exe" --open --portable
```

`cargo run -- --status` lists receivers and devices in the console.

### Look at the pages without a device

The interface tests draw every page with sample devices. Set `LOGIFEATHER_SNAPSHOT_DIR` to an existing folder to save the results as bitmaps:

```powershell
$env:LOGIFEATHER_SNAPSHOT_DIR = (New-Item -ItemType Directory -Force "$env:TEMP\logifeather-pages").FullName
cargo test ui::studio
```

## Add a device

Everything is in [`src/catalog.rs`](src/catalog.rs).

1. **Find the IDs.** Close G HUB and Logi Options+, connect the device and run `cargo run -- --status`. It shows `pid=` for USB and Bluetooth and `wpid=` for devices on a receiver. The same model has a different ID for each connection.
2. **Add one `entry!` line per ID** to `CATALOG`. The fields are ID, name, name without spaces, kind and connection.

   ```rust
   entry!(0xB034, "MX Master 3S", "MXMaster3S", Mouse, BluetoothHid),
   entry!(0x40A3, "MX Master 3S", "MXMaster3S", Mouse, LogiBolt),
   ```

   The kinds are `Mouse`, `Trackball`, `Keyboard` and `Receiver`. The connections are `UsbWired`, `BluetoothHid`, `LogiBolt`, `Lightspeed` and `Unifying`. A test fails if an ID is listed twice.
3. **Check the drawing.** `silhouette()` selects the shape from the kind and the name.
4. **Place the buttons.** In the same function, `add(cid, x, y)` places a button. `cid` is the control ID that the device reports. `x` and `y` go from 0.0 at the top left to 1.0 at the bottom right of the drawing. Buttons that the device reports and the function does not place appear in a row at the bottom.
5. **Name new controls** in `lookup_cid_name()`, and connect them to a trigger in `cid_to_logical_trigger()`.
6. Add the model to the list in `README.md` and run the tests.

Name the source of every ID in the pull request, for example your own `--status` output. Please do not guess IDs.

## Rules for device access

A wrong command can leave a device unusable. These rules have no exceptions:

- **No firmware.** Do not add commands for firmware updates, DFU or bootloaders, and do not send commands from such feature pages.
- **Ask before you use.** Look up the index of a HID++ feature on the device first. Never assume an index or write to a feature that the device does not report.
- **Read before you write.** Read the state, change only the wanted fields and keep unknown bytes as they are.
- **Onboard memory is read-only when in doubt.** If the layout is unknown, a checksum is wrong or the profile directory comes from the read-only area, the slot stays read-only. Write only when the user asks for it, then read the sector back and compare it.
- **No undocumented commands without evidence.** Explain in the pull request where the format of a new command comes from.
- **Leave the device usable.** Return diverted buttons and lighting control to the device when a function is turned off or LogiFeather exits.
- **Test with a simulated device.** Implement `HidppChannel` in a test and check the bytes that are sent, including the answers for errors and timeouts.

## Limits

| | Limit |
| --- | --- |
| Private memory in the tray | under 10 MB |
| Private memory with the window open | under 15 MB |
| CPU time while idle | practically none, so no fast timers or polling loops |
| Release executable | under 12 MB, checked by CI |

- Think twice before adding a crate. Win32 has most of what is needed.
- The interface is drawn by `SoftwareCanvas`. Do not add a web view, a UI framework or a GPU context.
- Use the colors in [`src/ui/theme.rs`](src/ui/theme.rs).
- Do not add telemetry, automatic downloads, or functions that need administrator rights.

## Pull requests

- Keep each pull request to one topic and describe how you tested it. Say so if you had no hardware.
- Write tests for new behavior where it is possible without hardware.
- Match the style of the code around your change. Avoid reformatting unrelated lines.
- Add a line under "Unreleased" in [`CHANGELOG.md`](CHANGELOG.md) if users will notice the change.
- Go through the checklist in the pull request template.

Contributions are published under the [PolyForm Noncommercial License 1.0.0](LICENSE.md) of the project.
