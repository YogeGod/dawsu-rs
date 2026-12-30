---
name: egui-kittest-smoke
description: Write and debug dawsu-native egui_kittest tests, capture headless screenshots or inspect layouts in the UI workbench.
---

# Test the editor UI

Use the [GUI harness](../../../apps/gui/AGENTS.md) for editor workflows and [dawsu-ui](../../../crates/dawsu-ui/AGENTS.md) for isolated widget and palette tests. See [AGENTS.md](../../../AGENTS.md) for manual checks. Run commands from the checkout root.

## Exercise a workflow

Register the test module in [smoke_tests/mod.rs](../../../apps/gui/src/smoke_tests/mod.rs). Import the shared helpers with `use super::*;`. See the [architecture tests](../../../tests/architecture/architecture.rs) for file limits.

1. Create a fresh `Scratch::new("slug")` and use `build_harness(&scratch)`. For narrow layouts use `build_harness_with_size(&scratch, CRAMPED_SIZE)`.
2. Use `copy_fixture_map` or `copy_synthetic_multi_diff`. Choose `open_copied_map` for the editor or `open_copied_map_to_overview` for the default landing screen.
3. Call `finish_opening` before changing scene or lane state that late jobs could overwrite. Use `step_until` for a specific result. Use `settle_jobs` when a follow-up refresh could block the next action. It waits for two idle frames and checks for widget ID clashes.
4. Use `open_menu` and `click_menu_item` for folded menus and shortcut suffixes. Use `CTRL` for shortcuts, `replace_focused_text` for typing and `scroll_at` for scrolling. Check bounds with `assert_label_in_viewport` or `assert_rect_in_viewport`.

Hold `warp_snapshot_guard()` across rendering to prevent Windows WARP races. For nextest, include `kittest`, `snapshot` or `render` in the test path so the [GPU group](../../../.config/nextest.toml) serializes separate processes. For tests that set or assert `theme::palette()`, acquire `palette_lock()` before creating the palette restore guard and hold it through restoration.

Run a focused filter, then the suite. Replace the first filter with your test path and check that it matched.

```
cargo test -p dawsu-native --lib --locked smoke_tests::open_copied_fixture_edit_undo_redo_and_save_on_disk
cargo test -p dawsu-native --lib --locked smoke_tests::
```

## Retake documentation screenshots

The [capture tests](../../../apps/gui/src/smoke_tests/zz_screenshot_capture.rs) overwrite PNGs in [docs/screenshots](../../../docs/screenshots/) without comparing pixels. Check for local edits first. Set `DAWSU_SHOTS=1` only for this command. Without it, the tests return successfully without writing anything.

```
cargo test -p dawsu-native --lib --locked zz_screenshot_capture -- --ignored --nocapture
```

- Run one capture at a time across checkouts. The [shared harness](../../../apps/gui/src/mockups/harness.rs) reuses a data directory and its lock is process-local. If that directory already exists without `.dawsu-shots-harness`, stop. Never add the marker yourself.
- The song list also requires `DAWSU_SHOTS_SONGS` pointing to copied songs. Leave it unset to preserve that image. Keep generated `readme/*.png` and `sample-editor.png` out of commits. The README uses live captures.
- Check the printed `saved` paths and dimensions against the capture constants. Inspect each new PNG for clipping, overlap and private paths. “Audio unavailable” is expected without an audio device or VST3 scan.

## Inspect layouts interactively

Run `cargo run -p dawsu-ui-workbench --locked`. Switch [fixtures](../../../tests/ui-workbench/src/fixtures.rs), [viewport and zoom presets](../../../tests/ui-workbench/src/main.rs) to reproduce the layout. Record the combination that clips or overlaps. The [workbench](../../../tests/ui-workbench/AGENTS.md) runs without audio.

For optional local inspection, set `EGUI_INSPECTION=1` for `cargo run -p dawsu-ui-workbench --locked --features inspection`.
