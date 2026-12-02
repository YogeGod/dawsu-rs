# Beta Release Batch Wave 2 — Workspace Layout & UI Redesign Plan (Revised After `/plan-review`)

- **Date:** 2026-12-02
- **Spec:** `E:/Obsidian/Workspace/dawsu-rewrite/design/beta-release-batch-spec.md` (Wave 2, locked decisions `W2-Q1`..`W2-Q4`)
- **Visual Plates:** `E:/Obsidian/Workspace/dawsu-rewrite/design/beta-release-batch-plates/w2-q1-zones.png`, `w2-q2-inspector.png`, `w2-q3-selection.png`, `w2-q4-toolbar.png`
- **Target Branch / Base:** `t3/beta-batch-wave2-ui` -> `release/v1.4.0-alpha.1` (post-PR #193 `6a3c49b`)
- **Review Status:** Red-teamed by independent Neon `/plan-review` (`08753d80-071d-45f9-b179-5ba17f1b322d`); all 2 Critical, 9 Major, and 5 Minor findings verified against the live codebase and mitigated below.
- **Delivery Shape:** Single cohesive feature PR built via disjoint parallel subagent tracks.

---

## 1. Goal and Non-Goals

### Goal
Redesign the `dawsu-native` workspace shell, Inspector hierarchy, Selection Inspector, and top ribbon to match the locked Wave 2 Cubase + `shadcn-egui` (`byHD6g8iA` dark Mira) specification:
1. **Cubase 3-Zone Workspace (`W2-Q1`):** Move **Inspector** to the **Left** edge (`panel_rects.0`) and unify **Media**, **History**, **Bookmarks**, and **Difficulty** inside a **Right Zone** (`panel_rects.1`) with a proportional top horizontal tab bar (`Media | History | Bookmarks | Difficulty`). Map `PanelLeft` -> Left Inspector, `Sliders` -> Volume and Mixer, `PanelRight` -> Right Zone.
2. **Inspector Visual Hierarchy & Track Header Strip (`W2-Q2`):** Upgrade Inspector collapsible sections to high-contrast full-width Cubase header bars (elevated fill + `1 px` Cyan border when open; subtle fill + border when closed; left chevron, sentence-case title, right-aligned Lucide-style icon, stable `id_salt`) and add a sticky compact top **Track Header strip** (`M` / `S` / `Aud`, custom-painted volume slider with drag-coalescing, mode-aware Track Presets menu).
3. **Decluttered Selection Inspector (`W2-Q3`):** Refactor Selection into 3 collapsible sub-sections (`Selection · N hits` open by default with gradient volume slider, `▶` audition, `−5`/`+5`, sample set + addition pills, and action bar; `Batch Volume & Scale` collapsed by default with `Set all` / selection-scoped `Scale %` / `Add delta` + `Scale by volume…`; `Rhythm Gallery` collapsed by default) and remove ribbon duplicates (`Insert volume`, `Audition`).
4. **Compact Icon-Only Toolbar + Edge Pinning (`W2-Q4`):** Add a persisted **Compact toolbar** toggle switching Modes, Tools (`Select`/`Draw`/`Erase`), Audition/Object lines, Playhead label, and Ghosts/Typing to icon-only pills with tooltips while keeping **Snap** (`1/4` + slider + `Grid`/`Objects` + `▾`) and **Vol** (`Vol 80%` + presets `▾`) full. Pin **Modes** far left and **Compact + Zone switches** far right outside the center horizontal `ScrollArea`.

### Non-Goals
- **Zero new Cargo dependencies:** Do **not** add `shadcn-egui` or any new crate; build custom `egui` widgets using existing `theme::Palette` and `chrome.rs` patterns (`apps/native/AGENTS.md`).
- **No Wave 3 or Wave 4 scope:** Do not build Wave 3 Cubase 2-pane Drum Map Setup, Alt-click 8×2 Track/Event Colorizing popovers, or Wave 4 Media wildcard/filter-drawer/waveform-previewer overhaul. Do not invent tools not in `dawsu-editor` (`Split`/`Glue` shown in plate `w2-q4-toolbar.png` do not exist — compact mode uses real `Select`/`Draw`/`Erase` + `▾` overflow `Grab`/`Range`/`Mute`/`Ramp`).
- **No breaking changes to `preferences.json` or `inspector-order.json`:** Existing persisted files load cleanly via `#[serde(default)]`, unknown-enum fallback deserialization, and unknown-section filtering.
- **No edits to `DARK` Obsidian hex parity** (`apps/native/src/theme.rs:231-251` vs `cases/tokens.css`, `apps/native/src/schemes.rs:631-633`).

---

## 2. Hardened Guardrails & Invariants (Post-Review)

### Non-Test LOC Budget (`crates/dawsu-application/tests/architecture.rs:16-66`)
`MAX_NON_TEST_LOC = 800`; **zero** >800-LOC legacy files may grow:
- `crates/dawsu-application/src/lib.rs` (`1,377/1,387`): **shrinks ~40 LOC** by moving `impl Default for Preferences` (`lib.rs:323-370`) into `preferences.rs` (`130` LOC).
- `crates/dawsu-application/src/keysound_session.rs` (`2,511/2,513`): **shrinks** by moving `toggle_mute`/`toggle_solo` handlers into `keysound_ops.rs` (`~165` LOC) alongside `set_track_gain` / `track_gain_linear` / `apply_track_gain`.
- `apps/native/src/main.rs` (`1,535/1,573`): **shrinks** by extracting `workspace.rs` (`<=350` LOC) and `ribbon.rs` (`<=400` LOC).
- `apps/native/src/inspector.rs` (`1,462/1,486`): **shrinks below 800 LOC** by extracting `inspector_chrome.rs` (`<=450` LOC), `inspector_selection.rs` (`<=500` LOC), and moving History/Bookmarks/Difficulty to `right_zone.rs` (`<=450` LOC).
- `apps/native/src/roll.rs` (`1,164/1,165`): **0 net LOC delta** (`inspector::collapsing` upgrades it automatically, `inspector::static_grip` becomes a no-op).
- `apps/native/src/smoke_tests/wave1_bugs.rs` (`1,188/1,200`): **untouched**; new Wave 2 suite goes into `apps/native/src/smoke_tests/wave2_layout.rs`.

### AccessKit Uniqueness Invariants (Zero Duplicate-Node Panics)
1. **Exactly 1 `Role::Button`** for each of: `"Volume and Mixer"`, `"Audition"`, `"Object lines"`, `"Hitsounds"`, `"Drums"`, `"Keysounds"`, `"Compact toolbar"`, `"Inspector"`, `"Right Zone"`, `"Scale by volume…"`.
   - Remove the redundant 3-icon switch block + dangling divider from `header.rs:93-115` (and unused `Right::toggle_mixer`, adjusting `main.rs:883` right reserve from `316.0` to `208.0`).
   - Map `inspector::collapsing` AccessKit label `"Keysounds"` -> `"Keysounds section"` (visual text stays `"Keysounds"`, `roll.rs` unchanged).
   - Show `"Scale by volume…"` in the 0-hit Selection utility row **only when `selection.is_none()`**, and inside `Batch Volume & Scale` **only when `selection.is_some()`**.
2. **Keep modal ellipses:** Selection action bar uses `"Quantize…"` and `"Repeat…"` (never colliding with modal submit `"Quantize"` / `"Repeat"` in `edit_dialogs.rs:98-99`).
3. **Separate gain labels:** Track Header Strip gain readout paints with AccessKit label `format!("Track gain {text}")` (never colliding with Selection's `Role::Label` `"100%"`).
4. **Combined Selection summary label:** Emit `"1 hit selected · {sounds}"` / `"{N} hits selected · {sounds}"` as a single accessible label (`timeline_inspector_edit.rs:152, 215`).
5. **Stable section collapse IDs:** `inspector_chrome::section_header` takes `id_salt: &str` separate from dynamic `title: &str` (`"Selection · N hits"` uses `id_salt = "selection"` so selecting/deselecting never resets collapse state).

### Data Integrity & Audio Invariants
1. **Selection-scoped `Scale %` (`C1`):** Inline `Batch Volume & Scale` `Scale %` calls a new selection-scoped `Composer::scale_selection_volume` / `Application::scale_selection_volume` matching `SelectionVolumeScope` (`SelectedHits`, `AllLanes` at selected times, `SelectedLanes(lanes)` at selected times), clamping non-zero hits to `SAVED_VOLUME_FLOOR..=100` (keeping `0` silent), rejecting non-finite/`< 0.0`, recording 1 Undo step, bumping `view_revision`, and calling `refresh_recovery_edit()`. `TimelineEdit::Scale` stays exclusively for the range-filtered `Scale by volume…` modal.
2. **Keysounds track gain consistency (`C2`):**
   - Range: **`-48.0..=6.0 dB`** (matching Mixer's `+6 dB` ceiling; `<= -48.0 dB` or `-Inf` -> linear `0.0` silence; `NaN`/`+Inf` -> `1.0`).
   - Applied uniformly with NaN/Inf sample sanitization in: `scheduled_keysound_cues`, `preview_note` (SoundFont, standalone VST3, fallback synth), `render_manifest_clips`, AND `prepare_keysound_render_job` / `render_manifest_clips_standalone` (before `uniform_batch_normalize`). (Live VST3 sidecar MIDI audition ignores `gain_db` — documented hardware/sidecar limitation.)
   - Track Header slider holds a local draft during drag and commits `set_track_gain` **once** on `drag_stopped()` / click (1 Undo step, no 60 Hz undo flood).
3. **`Preferences` load resilience (`M8`):** `RightZoneTab` uses a fallback deserializer (`#[serde(rename_all = "snake_case")]`, any unknown string -> `RightZoneTab::Media`, never failing `serde_json::from_slice` and never wiping existing user preferences).

### Layout Fit & Responsive Invariants
- **Ribbon order (`M2`):** Pinned Left (`Modes`: `Hitsounds | Drums | Keysounds`) | Center `ScrollArea` (`drum_instrument_well` -> `Tools` -> **`Vol` (`insert_volume_well`, always full)** -> `Audition/Object lines` -> `Playhead` -> **`Snap` (always full)** -> `Ghosts/Typing`) | Pinned Right (`Compact toolbar` + `Inspector` / `Volume and Mixer` / `Right Zone`). Keeping `Vol` right after `Tools` preserves `"Insert volume presets"` inside `1024×640` full mode AND fits the full compact ribbon in `<= 1024 px` with zero scroll.
- **Left Inspector `~194 px` card width (`M4`):**
  - Selection `Vol` row keeps `"Vol"` + separate `Role::Label` `"{lo}%"`/`"{lo}–{hi}%"` + right-aligned `▶`, `−5`, `+5`; Drums `"Vel {v} ({tier})"` sits on a compact caption line below.
  - `Soft | Normal | Drum` and `W | F | C` use `horizontal_wrapped` / 2 tight rows; action bar uses `item_spacing.x = 4.0` + `horizontal_wrapped`.
  - Track Header Strip (`<= 62 px` tall, sticky above `ScrollArea`) uses `22×22` `M`/`S`/`Aud` buttons + custom-painted horizontal slider (no `DragValue` box) + `38 px` readout.
- **Right Zone `240 px` tab bar (`M4`):** Content-proportional tab widths at `11.5 px` font (NOT equal `60 px` cells, so `"Bookmarks"` never clips).
- **Fold buttons & dock grips (`M5`):** Fold icons mutate local `show_inspector`/`show_browser` before post-panel sync (fixing `main.rs:1179` overwrite bug); dock grips sit on timeline-facing edges (right of Left Inspector, left of Right Zone); `take_bookmark_step()` and `colour_unsaved` flush run unconditionally in `workspace.rs` even when Left Inspector is closed.
- **`chrome::Pill::icon_only` & `browser.rs` (`M9`):** `icon_only` suppresses text only when `p.icon.is_some()`; `browser.rs` uses responsive search width `(ui.available_width() - 72.0).max(96.0)`, 4-edge drag-chip clamping inside `content_rect().shrink(4.0)`, and `.max(60.0)` scroll height clamp.

---

## 3. Architecture Diagram

```mermaid
flowchart TD
    Prefs["dawsu-application::Preferences\n(show_inspector, show_browser, show_controller,\ncompact_toolbar, right_zone_tab fallback serde)"] --> Main["apps/native/src/main.rs (SHRUNK)"]
    Header["header.rs\n(Brand | Menu | Map Chip | Transport | Save | Export)"] --> Main
    Main --> Ribbon["ribbon.rs (NEW)\nPinned Left: Modes | Center Scroll: DrumInst, Tools, Vol, Aud+Obj, Playhead, Snap, Ghosts | Pinned Right: Compact + 3 Zones"]
    Ribbon --> Tools["tools.rs / drums.rs / transport.rs\n(compact: bool icon-only; Vol & Snap always full)"]
    Main --> Workspace["workspace.rs (NEW)\nUnconditional bookmark-step + colour flush\nLeft Zone + Right Zone shells + fold sync"]
    Workspace --> LeftZone["Left Zone: Panel::left('inspector') · panel_rects.0\nSticky Track Header Strip + ScrollArea + Sticky Keysounds Footer"]
    Workspace --> RightZone["right_zone.rs (NEW)\nPanel::right('right_zone') · panel_rects.1\nProportional Tabs: Media | History | Bookmarks | Difficulty"]
    LeftZone --> InspChrome["inspector_chrome.rs (NEW)\nTrack Header Strip (M/S/Aud/Vol/Presets)\nCubase Section Bars + Gradient Volume Slider"]
    LeftZone --> InspSel["inspector_selection.rs (NEW)\nSelection Core (open) | Batch Volume & Scale (closed) | Rhythm Gallery (closed)"]
    LeftZone --> InspCore["inspector.rs (SHRUNK <800 LOC)\nState + Lane/Sample & Routing + Modals"]
    LeftZone --> RollInsp["roll.rs (0 NET LOC)\nKeysounds Inspector + Footer"]
    RightZone --> Browser["browser.rs (Media tab: responsive search, 4-edge drag clamp)"]
    RightZone --> HistBmkDiff["History · Bookmarks · Difficulty views"]
    Backend["dawsu-editor-composer::workflows (scale_selection_volume)\ndawsu-application::keysound_ops (set_track_gain + render scaling)"] --> LeftZone
```

---

## 4. Ordered Implementation Tasks (With Parallel Tracks)

### Stage A — Parallel Backend + Shared Chrome Prep (Disjoint Crates & Target Dirs)

#### Task 1 (Subagent 1A — `crates/`) — Preferences, Selection-Scoped Volume Scale & Keysounds Track Gain
- **Files:**
  - `crates/dawsu-application/src/preferences.rs`: `RightZoneTab` enum + fallback deserializer, moved `impl Default for Preferences`, `Application::set_compact_toolbar`, `Application::set_right_zone_tab`.
  - `crates/dawsu-application/src/lib.rs`: `pub use preferences::RightZoneTab;`, add `compact_toolbar` & `right_zone_tab` fields on `Preferences`, remove `impl Default for Preferences` (net ~-40 LOC).
  - `crates/dawsu-editor-composer/src/workflows.rs` + `crates/dawsu-application/src/edit_workflows.rs`: `scale_selection_volume(percent)` mirroring `SelectionVolumeScope`, clamping non-zero hits to `SAVED_VOLUME_FLOOR..=100`, 1 Undo step, `view_revision` bump, `refresh_recovery_edit()`.
  - `crates/dawsu-application/src/keysound_ops.rs` + `crates/dawsu-application/src/keysound_session.rs`: `track_gain_linear` (`-48..=6 dB`, `<= -48/-Inf -> 0`, `NaN/+Inf -> 1`), `apply_track_gain` (with NaN/Inf sanitization), `set_track_gain`, migrated `toggle_mute`/`toggle_solo` (net negative LOC on `keysound_session.rs`), `"gainDb"` in `summary()`, gain applied across `scheduled_keysound_cues`, `preview_note` (SF/standalone VST3/fallback), `render_manifest_clips`, and `prepare_keysound_render_job`/`render_manifest_clips_standalone`.
- **Verification:** Unit tests for fallback serde, `scale_selection_volume` (all 3 scopes + silent preservation + Undo), `track_gain_linear`/`set_track_gain`/bounce scaling + `cargo test -p dawsu-editor-composer -p dawsu-application --locked`.

#### Task 2 (Subagent 1B — `apps/native/` Shared Chrome & Stubs) — Chrome Primitives, Cubase Inspector Chrome & Parallel Stubs
- **Files:**
  - `apps/native/src/chrome.rs`: `Pill::icon_only` (suppresses text only when `icon.is_some()`, preserves full `WidgetInfo` label + hover tooltip), fix `panel_title` inset + `"Hide {title}"` AccessKit label.
  - `apps/native/src/keysounds.rs`: `#[serde(default)] pub gain_db: f64` on `Track`.
  - `apps/native/src/inspector_chrome.rs` (NEW, `<=450` non-test LOC): `section_header` (stable `id_salt`, Cubase open/closed styling via `Palette`, custom `a11y_label`), `section_card`, `track_header_strip` (`TrackStripCtx`, merged-row `r.members.contains(&active)`, lazy `sound_set_library()` inside popup only, `drum_view.presets`, keysound `soundfont_presets`, `22×22` `M`/`S`/`Aud`, custom-painted draft-on-drag slider committing 1 undo step on `drag_stopped`, `"Track gain ..."` painted readout), `gradient_volume_slider` (`5..=100%`, `theme::volume_colour`, drag + keyboard + `Role::Slider`).
  - `apps/native/src/inspector.rs` (interface prep only): make shared fields/methods `pub(crate)`, wire `collapsing` through `inspector_chrome::section_header` (mapping `"Keysounds"` AccessKit label -> `"Keysounds section"`), make `static_grip` a no-op.
  - `apps/native/src/main.rs`: declare compile-clean `mod inspector_chrome; mod inspector_selection; mod right_zone; mod ribbon; mod workspace;` (with tiny stubs for Tasks 3–6 so parallel workers compile & test independently).
- **Verification:** `cargo test -p dawsu-native --bin dawsu-native --locked -- inspector_chrome chrome`.

### Stage B — 3 Disjoint Parallel `apps/native/` Feature Tracks

#### Task 3 (Subagent 2A) — Decluttered 3-Sub-Section Selection Inspector & Left Dock
- **Files:** `apps/native/src/inspector_selection.rs` (NEW), `apps/native/src/inspector.rs` (SHRUNK `<800` non-test LOC), `apps/native/src/dock.rs`.
- **Details:** 3 collapsible Cubase sub-sections (`Selection` open with combined summary, `Start`/`Move`, `Vol` + separate `Role::Label` + `▶`/`−5`/`+5` + Drums caption line below, `gradient_volume_slider`, wrapped `Soft/Normal/Drum` + `W/F/C`, `"Quantize…"`, `"Repeat…"`, `"Dup"`, `"Delete"`, conditional `Slider body sounds`; `Batch Volume & Scale` closed with `"Set all"`/`"Scale %"` (`app.scale_selection_volume`)/`"Add delta"` + `"Scale by volume…"` when `selection.is_some()`; `Rhythm Gallery` closed). Remove duplicate `Insert volume` & `Audition` rows; move `Protect normals` cleanly into `Sample & Routing` (`Lane`). Keep `dock::tests::the_dock_helpers_equal_the_recorded_js` green via `Section::LEFT_INSPECTOR`, add legacy 5-section migration test, fix `dock.grip` overlap with Cubase header chevron. Update `VolumeChangeMode` unit test.
- **Verification:** `cargo test -p dawsu-native --bin dawsu-native --locked -- inspector dock`.

#### Task 4 (Subagent 2B) — Unified Tabbed Right Zone & Media Polish
- **Files:** `apps/native/src/right_zone.rs` (NEW), `apps/native/src/browser.rs`.
- **Details:** Proportional 4-tab bar (`Media | History | Bookmarks | Difficulty`, `11.5 px` font, Cyan `2 px` underline, `Role::Tab`, persisted via `app.set_right_zone_tab`) + subtle `24×24` `"Hide Right Zone"` collapse button. Full-height `History`, `Bookmarks` (top `+ Add` + actions), `Difficulty` (problems, coverage, action buttons returning `Option<inspector::Ask>`, diff list), and `Media` (`browser::show`). Fix `browser.rs` responsive search width, 4-edge `SampleDrag` chip clamping, and `.max(60.0)` scroll height clamp.
- **Verification:** `cargo test -p dawsu-native --bin dawsu-native --locked -- right_zone browser`.

#### Task 5 (Subagent 2C) — Compact Icon-Only Toolbar & Edge-Pinned Ribbon
- **Files:** `apps/native/src/ribbon.rs` (NEW), `apps/native/src/tools.rs`, `apps/native/src/drums.rs`, `apps/native/src/transport.rs`, `apps/native/src/header.rs`, `apps/native/src/menus.rs`, `apps/native/src/menus_data.rs`, `apps/native/src/prefs.rs`.
- **Details:** 3-region pinned ribbon (`Pinned Left: Modes` | `Center Scroll: drum_instrument_well -> Tools -> Vol -> Audition+Object lines -> Playhead -> Snap -> Ghosts+Typing` | `Pinned Right: Compact toolbar + Inspector/Volume and Mixer/Right Zone`). Split `drums::mode_bar` and `drums::drum_instrument_well`. Remove duplicate 3-icon block + dangling divider + dead `toggle_mixer` from `header.rs`. Update `menus_data.rs`/`menus.rs` (`"Right Zone (Media)"`, `View > Compact toolbar`, `KEYSOUNDS_SAFE`, remove `classic_browser` side-effect, update toggle count `10 -> 11`) and `prefs.rs` label (`0` net LOC).
- **Verification:** `cargo test -p dawsu-native --bin dawsu-native --locked -- menus tools transport drums ribbon`.

### Stage C — Workspace Shell Wiring, Smoke Tests & Full Verification Gate

#### Task 6 — `workspace.rs`, `main.rs`, `architecture.rs` Ratchets & `smoke_tests/wave2_layout.rs`
- **Files:** `apps/native/src/workspace.rs` (NEW), `apps/native/src/main.rs` (SHRUNK), `crates/dawsu-application/tests/architecture.rs` (ratchet down shrunk baselines), `apps/native/src/smoke_tests/timeline_inspector_edit.rs` (`panel_rects.0`, expand `"Batch Volume & Scale"` before `"Apply"`), `apps/native/src/smoke_tests/wave2_layout.rs` (NEW, wired in `smoke_tests/mod.rs`).
- **Details:** Wire Left Inspector (`panel_rects.0`, right dock grip, sticky Track Header, sticky Keysounds footer) and Right Zone (`panel_rects.1`, left dock grip, `Ask` dispatch), unconditional `take_bookmark_step()` + `colour_unsaved` flush, fold-button preference sync bugfix, status-bar hover hint mapping (`Media` -> `"browser"`, other Right Zone tabs -> `"inspector"`), `main.rs:883` `chip_max` right-reserve `316 -> 208`.
- **Verification:**
  - `node tools/verify-handoff.mjs --auto` on `E:\dev-caches\cargo-target` (`Clippy -D warnings` 0 warnings, `cargo test --workspace --locked --no-fail-fast` 0 failures, `cargo build -p dawsu-native --locked` exit 0).
  - Independent fresh Neon `/ready-review` auditing the final commit + structured `READY` comment posted on the Wave 2 PR.

---

## 5. Remaining Risks & Caveats

1. **Live VST3 sidecar MIDI audition gain:** Direct MIDI audition to a live VST3 sidecar bypasses Rust clip scaling; scheduled playback, SoundFont/fallback/standalone-VST3 preview, `preview_bounce`, and `generate_keysounds` all honor `track.instrument.gain_db`.
2. **Cross-platform font metrics:** Pixel budgets (`~194 px` Left Inspector card, `240 px` Right Zone 4-tab bar, `<= 1024 px` Compact ribbon) will be asserted directly in headless `egui_kittest` (`rect.right() <= panel.right()`, zero scroll in Compact at `1024×640`).
3. **Manual visual/audio smoke check:** After automated tests and `/ready-review` pass, a quick copied-map check in built `dawsu-native.exe` confirms visual fidelity against plates `w2-q1..q4` and live audio/drag ergonomics.
