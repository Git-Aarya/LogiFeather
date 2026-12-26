## What changes

<!-- What does this pull request change, and why? Link the issue if there is one: Fixes #123 -->

## How it was tested

<!-- Name the devices and connections you tried it with. Say so if you had no hardware to test. -->

## Checklist

- [ ] `cargo test` passes
- [ ] `cargo clippy --all-targets -- -D warnings` reports nothing
- [ ] `cargo build --release` works, and the executable stays under 12 MB
- [ ] Memory stays under 10 MB in the tray and under 15 MB with the window open (if the change affects the window or background work)
- [ ] The change contains no firmware update or DFU commands, and onboard memory is written only when the user asks for it
- [ ] New product IDs name their source, such as `--status` output
- [ ] `README.md` and `CHANGELOG.md` are up to date (if users will notice the change)
- [ ] Pictures of visible changes are attached
