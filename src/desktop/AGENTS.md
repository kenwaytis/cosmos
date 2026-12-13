# Desktop UI conventions

- Read `../../docs/themes.md` before changing visuals. Local GUI only: do not add theme data to host configuration, requests, snapshots, SSH, journals or drafts.
- Read semantic `Hsla` fields through `cx.ink()` in render/paint. Reuse `Desk::button`, `Desk::primary`, `click`, `label`, `glyph` and shared settings controls. Do not infer appearance from RGB, add color literals or fork the UI by theme ID. Brand assets and explicitly colored user content are exceptions.
- The resolver is pure. Only the theme adapter projects colors into gpui-component. Never install a second theme watcher or bypass `publish`. Keep inputs, focus, list anchors, element IDs, geometry, motion epochs and connection state stable across palette changes.
- New roles require a real semantic use, deterministic defaults, tests and updates to `docs/theme-v1.schema.json`, `tests/diagnostic-theme.json` and `docs/themes.md`. Keep public JSON sparse. Validate all built-ins, same-mode switches, invalid edits and personal accents. Do not ship the diagnostic theme in the picker.
- Run `cargo test --locked --bin cosmos-desktop` and inspect a real GPUI session. On an interactive Windows desktop also run `cargo test --locked --bin cosmos-desktop native_windows_keep -- --ignored --test-threads=1` in isolation. See `docs/verification.md` for the scope of that probe.
