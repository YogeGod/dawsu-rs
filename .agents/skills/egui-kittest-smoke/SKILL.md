---
name: egui-kittest-smoke
description: Headless dawsu-native UI smoke tests and screenshots: writing or debugging apps/native/src/smoke_tests/*.rs with egui_kittest, running DAWSU_SHOTS=1 screenshot captures, or inspecting deterministic fixtures in apps/ui-workbench.
---

# `egui_kittest` Smoke Tests & UI Workbench

Authoritative helpers live in `apps/native/src/smoke_tests/mod.rs`, `apps/native/src/smoke_tests/zz_screenshot_capture.rs`, `apps/ui-workbench/src/main.rs`, and `.config/nextest.toml`. This skill captures the non-obvious harness contracts, lock guards, and exact commands.

## 1. Write a new smoke test module

1. Add a focused `#[cfg(test)]` submodule under `apps/native/src/smoke_tests/` and declare `mod <name>;` in `apps/native/src/smoke_tests/mod.rs` (keep standalone test files `<= 1,200` LOC per `architecture.rs`).
2. Isolate every test in a `Scratch::new("<slug>")` directory so tests never touch `%LOCALAPPDATA%` or real osu! folders.
3. Build the harness with shared helpers from `super::*`:
   - `build_harness(&scratch)` (`DEFAULT_SIZE` = `1600×900`) or `build_harness_with_size(&scratch, CRAMPED_SIZE)` (`1024×640`, or `DEFAULT_WITH_OVERVIEW` = `1600×1024`).
   - Always route fixture maps through `copy_fixture_map(...)` or `copy_synthetic_multi_diff(&scratch)`.
4. Pick the right map-open helper:
   - `open_copied_map(&mut harness, path)` opens the map and switches to the **Editor** screen.
   - `open_copied_map_to_overview(&mut harness, path)` stays on the default **Mapset Overview** landing screen.
5. Wait on real state rather than fixed sleeps:
   - Use `step_until(&mut harness, Duration::from_secs(10), |n| ...)` for async opens/exports/saves.
   - Use `settle_jobs(&mut harness, "<label>")` whenever background jobs (such as Drum Map Setup preset listing) hold `app.is_busy()` — it requires two consecutive non-busy frames so follow-up refreshes settle too.
6. Drive menus and text inputs through the shared helpers:
   - Use `open_menu(&mut harness, "File")` and `click_menu_item(&mut harness, "File", "Export…")` — they handle both full menu bars and narrow-window `"Menus"` folding (`CRAMPED_SIZE`), plus shortcut suffixes appended to AccessKit labels.
   - Use `replace_focused_text`, `scroll_at`, `assert_rect_in_viewport`, `assert_label_in_viewport`, and `CTRL` (`Modifiers::CTRL.plus(Modifiers::COMMAND)`) for cross-platform shortcuts.

### Mandatory concurrency guards

- **`warp_snapshot_guard()`:** Acquire at the top of any test that calls `harness.render()` or exercises Windows 11 WARP `wgpu` rendering so parallel test threads never race on the software adapter (`emilk/egui#8918`). Under `cargo nextest`, name GPU/render tests with `kittest`, `snapshot`, or `render` so `.config/nextest.toml` routes them into the serialized `gpu` group (`max-threads = 1`).
- **`palette_lock()`:** Acquire for the full test body (and **before** any drop-guard that restores the palette) in any test that mutates or asserts process-global `theme::palette()`.

### Run targeted smoke tests

```
cargo test -p dawsu-native --lib --locked smoke_tests::<module_name>
```

**Done when:** The new smoke module runs green via `cargo test -p dawsu-native --lib --locked smoke_tests::<module>`, passes alongside the full `smoke_tests` suite with no lock/palette flakes, stays `<= 1,200` LOC, and leaves `tests/fixtures/` untouched.

## 2. Retake headless README/wiki screenshots (`DAWSU_SHOTS=1`)

`apps/native/src/smoke_tests/zz_screenshot_capture.rs` renders exact `1600×900` PNGs into `docs/screenshots/`: the wiki's with the bundled practice mapset, the README's Overview (`readme/overview.png`) with a made-up song of the mockup gallery, and the README's song list (`readme/start-screen.png`) with the owner's real Songs folder when `DAWSU_SHOTS_SONGS` names it (read only; the owner chose this picture on 2026-12-23), and a neutral public data folder (guarded by `.dawsu-shots-harness` so it refuses to delete real user data).

- Run with `cargo test` (not parallel multi-process without `gpu` serialization) so `warp_snapshot_guard()` serializes the shared neutral data folder:
  - POSIX: `DAWSU_SHOTS=1 cargo test -p dawsu-native --lib --locked zz_screenshot_capture -- --nocapture`
  - PowerShell: `try { $env:DAWSU_SHOTS="1"; cargo test -p dawsu-native --lib --locked zz_screenshot_capture -- --nocapture } finally { Remove-Item Env:DAWSU_SHOTS -ErrorAction SilentlyContinue }; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }`
- Expected headless artifact: status bar shows `"Audio unavailable"` because headless runs have no audio device or VST3 scan.

**Done when:** All `render_*` tests exit `0`, every generated PNG under `docs/screenshots/` is `1600×900`, and visual inspection confirms no clipping, overlap, or personal paths in rendered text.

## 3. Inspect deterministic layouts in `apps/ui-workbench`

Use `dawsu-ui-workbench` for fast zero-audio visual inspection across viewport presets (`1280×720`, `1600×900`, `1920×1080`), DPI zooms (`1.0`–`2.0`), and 4 built-in mock fixtures (`SixDiffMapset`, `ZeroTrackKeysounds`, `TwentyStripMixer`, `LongTitles` in `apps/ui-workbench/src/fixtures.rs`):

- Launch interactively:
  ```
  cargo run -p dawsu-ui-workbench --locked
  ```
- Launch with the optional `egui_mcp` inspection server (`127.0.0.1:5719`):
  - POSIX: `EGUI_INSPECTION=1 cargo run -p dawsu-ui-workbench --locked --features inspection`
  - PowerShell: `try { $env:EGUI_INSPECTION="1"; cargo run -p dawsu-ui-workbench --locked --features inspection } finally { Remove-Item Env:EGUI_INSPECTION -ErrorAction SilentlyContinue }; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }`

**Done when:** Every inspected viewport/DPI/fixture renders cleanly with zero layout clipping, and any real window/picker/audio/save changes are also verified against the manual copied-map checklist in `dawsu-native`.
