# Plan: UX & User-Friendliness Polish (3 Waves)

**Date:** 2026-12-09
**Baseline:** Verified against `main` at `b2cf0bf` (post-`62b74e4` Shared Base).
**Status:** Revised after `/plan-review` — ready for implementation approval.
**Size:** Architectural (multi-module across `crates/dawsu-hitsounding`, `crates/dawsu-application`, and `apps/native`, plus backward-compatible `Preferences::workspace_preset`).
**Delivery:** Three cohesive waves, each shippable on its own PR with full verification (`node tools/verify-handoff.mjs --auto` + `egui_kittest` smoke tests at `1024×720`, `1280×720`, and `1440×900`).

---

## 1. Goal and non-goals

### Goal
Make `dawsu-native` immediately approachable for osu! mappers without weakening its full DAW depth, across three independent, shippable waves:

1. **Wave 1 — Quick Wins (Discoverability & Instant Feedback):**
   - Upgrade the existing Song header stem control (`timeline_ux.rs`) into a title-row `Song | Drums` segmented pill with zero-I/O live progress (`Drums 42%`) and a 2-option setup popup when no stem exists.
   - Add a geometry-driven `Search… Ctrl+K` pill on the top bar that shrinks to an icon and yields cleanly before menus fold, never shifting the centered transport.
   - Add context-aware tooltips (`ux_hints.rs`) explaining **consequences** on save/export/copy/revert items and **why disabled controls are unavailable** (plus how to unlock them).
   - Add a Start-screen OS file-drop overlay (`start_drop.rs`), extend Drum view audio drop to unmapped `HeaderRow::Drum` rows (with merged-row clarity, `.mp3` warning parity, and Drum VST3 override toast), and add a non-clipped clickable Tap-Record status pill with accurate `A–;` / MIDI copy and `Esc` disarm.
2. **Wave 2 — osu! Mapper QoL (Native Mapping Habits):**
   - Wire **`Ctrl+G`** (focus + select-all clock box) and **`Ctrl+Shift+C`** (`Copy osu! timestamp`) reusing existing `presentation::selection_timestamp` and `presentation::modding_timestamp` across Editor, Overview, and Keysounds.
   - Add a compact **"What plays here?"** summary card in the Selection Inspector showing resolved sample files (`(skin)` vs custom `.wav`/`.ogg`), effective `%` volume, live Drum VST3 override truth, and `needs mix on Save` set-merge notes (consolidating the existing audition button).
   - Add a unified length-scaled Bancho `.osz` size budget helper (`5 MB + 10 MB/min`, capped at `100 MB`, NTFS-safe & off UI thread) rendered in **Bounce** (`KitBounce` + `KeyBounce`, keeping Drum Bounce's secondary 10 MB drum-only ceiling), **Export…**, **Export .osz…** (bar when dirty, size readout in status on clean 1-click export), and **Make hitsound pack from kit** (corrected WAV upper-bound estimate).
   - Extract a shared, idempotent slider-end mute core (`crates/dawsu-hitsounding/src/slider_end_mute.rs`) powering both `Export…`'s existing top-level checkbox (adding live affected-tail count + compact disclosure) and a new 1-click **"Mute empty slider ends (N)"** button in the Difficulty inspector tab (single Undo step, no-op when `0`).
3. **Wave 3 — Cockpit Simplification (Progressive Disclosure):**
   - Organize dense `File` (21 items) and `View` (25 items) menus with recursive submenus (`Import ▸`, `Export more ▸`, `Backups & Revert ▸`, `Lanes ▸`, `Workspace ▸`) keeping `Export…` top-level, zero items lost, and full Command Palette category preservation.
   - Hoist `vst3_pack_dialog` onto `DrumUi`, add a **`Kit ▾`** dropdown next to the Drum VST3 ribbon slot (`Rebuild from instrument…`, `Make hitsound pack from kit…`, `Drum Map Setup…`, `Open plugin editor`), and expose Pack/Rebuild via `Ctrl+K` even when Drums view is off.
   - Add a **Focus vs. Studio** workspace preset (`Studio` default for existing installs; combined 2-section first-launch dialog in `prompts.rs`; bidirectional switching via ribbon `Studio ▸` pill, `View > Workspace ▸`, and `Preferences…`).
   - Upgrade the 5-card **Quick Start** tour (`quick_start.rs`) with non-focus-stealing **"Show me"** buttons that exit Overview/Keysounds, open the real panel/tool, and pan/seek cleanly (with safe fallback when a map has no empty moments).

### Non-goals
- Redesigning `View > Edit layout…` (frozen per `AGENTS.local.md`).
- Replacing `dawsu!`'s direct `.osu` save model or implementing `.dawsuproj` (covered separately by `docs/plans/2026-12-08-project-wrapper.md`).
- Changing Shared Base projection, Reference Guide, or Sets merged markers (already landed in `62b74e4`).
- Adding third-party dependencies or changing `.osu` compilation/save semantics.

---

## 2. Current state & LOC pre-split budget

Verified against `main` (`b2cf0bf`):

- **Existing Song stem button & 60 Hz trap:** [apps/native/src/timeline_ux.rs](../../apps/native/src/timeline_ux.rs#L142-L176) already renders `+ Stem` / `Song` / `Drums` (`x = 146..192`) beside `M/S/Wf/Music`. [apps/native/src/timeline.rs](../../apps/native/src/timeline.rs#L930-L932) clamps `header_width` to `170..=250 px`, leaving only `42–63 px` on that button row at `1024–1280 px`. Meanwhile [crates/dawsu-application/src/stem_separation.rs](../../crates/dawsu-application/src/stem_separation.rs#L206-L252) `stem_separation_status(&mut self)` performs synchronous `fs::metadata` + SHA-256 and cannot run inside `eframe::App::update`.
- **Top bar folding geometry:** [apps/native/src/top_bar.rs](../../apps/native/src/top_bar.rs#L30-L61) folds the 6 menus into `≡` around `~1600 px` (`tests` line 146) to keep the centered transport aligned and `map_chip >= 120 px`.
- **Tap record & Drum drops:** [apps/native/src/input.rs](../../apps/native/src/input.rs#L101-L110) maps only home-row `A`–`;` (no Numpad 1–9 in native), and `Escape` runs `deselect` ([apps/native/src/lib.rs](../../apps/native/src/lib.rs#L797-L804)) rather than disarming recording. Mapped drum rows already accept audio drops (`HeaderRow::Lane(i)`), whereas unmapped `HeaderRow::Drum` rows fall through to `AddNewLane` ([apps/native/src/timeline_dnd.rs](../../apps/native/src/timeline_dnd.rs#L55-L84)).
- **Existing timestamp & slider-end helpers:** [crates/dawsu-application/src/presentation.rs](../../crates/dawsu-application/src/presentation.rs#L106-L150) already implements `modding_timestamp` and `selection_timestamp`. Slider-end muting lives in [crates/dawsu-hitsounding/src/copy.rs](../../crates/dawsu-hitsounding/src/copy.rs#L740-L834) (not `slider_export.rs`), and [apps/native/src/export/options_card.rs](../../apps/native/src/export/options_card.rs#L105-L156) already surfaces the top-level `EXPORT_MUTE_UNMATCHED` checkbox. The Difficulty tab lives in [apps/native/src/inspector.rs](../../apps/native/src/inspector.rs#L599-L641).
- **Modal ownership & onboarding:** [apps/native/src/prompts.rs](../../apps/native/src/prompts.rs#L131-L153) skips the `ExportOszDialog` modal on clean maps (`smoke_tests/export_osz.rs:47` asserts `!open`), and [apps/native/src/prompts.rs](../../apps/native/src/prompts.rs#L533-L550) owns the `first_launch` dialog (cleared immediately by `choose_key_preset` at `app_editing.rs:697`). [apps/native/src/drum_setup.rs](../../apps/native/src/drum_setup.rs#L151-L155) resets `presets.pack = None` whenever `state.setup == false`.
- **Practice mapset & Quick Start parity:** [crates/dawsu-application/src/practice.rs](../../crates/dawsu-application/src/practice.rs#L23-L33) opens `[Hard].osu`, where every hit object already has hitsounds (0 empty moments); `open_mapset_in_overview` defaults `true` (`preferences.rs:252`); `quick_start::steps_for` is locked to `cases/quick-start.json` (`quick_start.rs:164-185`).
- **LOC ratchets ([architecture.rs](../../crates/dawsu-application/tests/architecture.rs#L16-L56)):** `commands.rs` sits at **805 / 820** (15 LOC headroom), `inspector_selection.rs` at **720 / 800**, and legacy `>800`-LOC files (`lib.rs`, `start.rs`, `timeline.rs`, `export.rs`, `inspector.rs`, `prefs.rs`) must never grow for new features.

### Pre-split module boundaries (new focused files `<= 600` non-test LOC)
- `crates/dawsu-hitsounding/src/slider_end_mute.rs` — shared slider/spinner-end mute predicate & idempotent mutation core (reused by `copy.rs` and open-difficulty action).
- `crates/dawsu-application/src/osz_budget.rs` — Bancho limit formula, NTFS-safe mapset byte scan mirroring `dawsu_osu_format::osz::collect`, and export delta calculation.
- `crates/dawsu-application/src/commands_catalogue.rs` — extracted command-table entries from `commands.rs` before registering new commands.
- `apps/native/src/ux_hints.rs` — consequence and disabled-prerequisite tooltip catalog.
- `apps/native/src/start_drop.rs` — Start-screen OS file-drop overlay.
- `apps/native/src/inspector_playback_summary.rs` — `"What plays here?"` card and Difficulty 1-click slider-end mute button.
- `apps/native/src/budget_bar.rs` — shared Bancho `.osz` size gauge widget.
- `apps/native/src/workspace_preset.rs` — `Focus` vs. `Studio` ribbon visibility helpers.

---

## 3. Design

### Architecture overview

```mermaid
flowchart TD
    subgraph Core["dawsu-hitsounding & dawsu-application"]
        MuteCore["slider_end_mute.rs\nIdempotent predicate + single-Undo mute"]
        Budget["osz_budget.rs\n5 MB + 10 MB/min (cap 100 MB) +\nasync NTFS-safe folder scan"]
        Cat["commands_catalogue.rs\njumpToTime, copyOsuTimestamp,\nmakeHitsoundPack, rebuildFromInstrument"]
        Summary["selection.rs\ncompact resolved_sounds + VST3 truth"]
        StemProg["stem_separation.rs\nzero-I/O job progress accessor"]
        Prefs["preferences.rs\nWorkspacePreset (Studio default)"]
    end

    subgraph W1["Wave 1: Quick Wins"]
        StemPill["timeline_ux.rs\nTitle-row Song | Drums pill"]
        Hints["ux_hints.rs + start_drop.rs\nTooltips + Start overlay"]
        SearchBtn["top_bar.rs\nGeometry-driven Ctrl+K pill"]
        TapDnd["status.rs + timeline_dnd.rs\nRight-band Tap pill + Drum drop"]
    end

    subgraph W2["Wave 2: osu! Mapper QoL"]
        JumpCopy["transport.rs + lib.rs\nCtrl+G select-all + Ctrl+Shift+C"]
        PlaysHere["inspector_playback_summary.rs\n'What plays here?' + Mute ends btn"]
        BudgetBar["budget_bar.rs\nBounce / Export / .osz / Pack"]
        MuteUI["export/options_card.rs\nTop-level count + disclosure"]
    end

    subgraph W3["Wave 3: Cockpit Simplification"]
        Menus["menus_data.rs + menus.rs + palette.rs\nRecursive submenus (Export top-level)"]
        Kit["drums.rs + drum_setup.rs\nHoisted PackDialog + Kit menu"]
        Focus["workspace_preset.rs + prompts.rs + ribbon.rs\nCombined onboarding + Focus/Studio"]
        Tour["quick_start.rs + lib.rs\n5-card 'Show me' actions + pan/seek"]
    end

    StemProg --> StemPill
    Cat --> JumpCopy
    Cat --> Kit
    Summary --> PlaysHere
    Budget --> BudgetBar
    MuteCore --> MuteUI
    MuteCore --> PlaysHere
    Prefs --> Focus
    W1 --> W2 --> W3
```

### Wave 1 — Quick Wins
1. **Upgrade Song header stem control (`crates/dawsu-application/src/stem_separation.rs`, `apps/native/src/timeline_ux.rs`, `apps/native/src/editor_screen.rs`):**
   - Upgrade the existing `+ Stem` / `Song` / `Drums` button in `timeline_ux.rs:142-176` (do not duplicate in `timeline.rs`).
   - Place the segmented `Song | Drums` pill right-aligned on the **Song title row** so `M / S / Wf / Music` never clip even at minimum `header_width = 170 px`. When `header_width < 190 px`, collapse to a compact single toggle chip (`Song` / `Drums` / `+ Stem`) with full tooltip.
   - **Loaded stem:** toggles `toggleStemMonitor` (`T`) immediately with teal/amber active fill; tooltip shows stem filename + `T`.
   - **Separation running:** expose a **zero-I/O**, read-only `Application::stem_separation_job_progress(&self) -> Option<(StemSeparationJobState, Option<f32>)>` reading only in-memory job state matched to the open song path (never calling `stem_separation_status(&mut self)` inside 60 Hz draw). Display `Drums 42%` (or `Drums…` when indeterminate), request repaint every `400 ms`, open `StemWindow` on click, and revert cleanly to `+ Stem` on failure or cancellation.
   - **No stem:** clicking opens a 2-option popup right at the button — **"Separate drums with AI…"** (`Action::OpenStemWindow`, hidden/disabled with clear explanation when `#[cfg(not(feature = "stem-separation"))]`) and **"Attach stem file…"** (`Action::AttachDrumStem` -> existing file picker).
2. **Geometry-driven Top-Bar `Ctrl+K` Search pill (`apps/native/src/top_bar.rs`, `apps/native/src/lib.rs`, `apps/native/src/palette.rs`):**
   - Add one unified width-budget helper in `top_bar.rs` coordinating `search_pill_width`, `chip_max`, and `fold_menus` so the centered transport never shifts and `map_chip` never drops below `120 px`.
   - When unfolded menus leave room for `map_chip >= 180 px` + `156 px` pill before transport, render `Search… Ctrl+K`; when room is tighter, shrink to a `28×24 px` magnifying-glass icon button (`"Search commands (Ctrl+K)"`), hiding cleanly before forcing the 6 menus to fold (and re-appearing as the `28×24 px` icon after menus fold to `≡` whenever `≡ + map_chip(120) + 28` fits before transport). Clicking opens `palette` identically to `Ctrl+K`.
3. **Consequence & prerequisite tooltips (`apps/native/src/ux_hints.rs`, `apps/native/src/menus.rs`, `apps/native/src/ribbon.rs`):**
   - Central lookup table mapping menu/ribbon IDs to:
     - `enabled_hover(&str, &HintContext) -> Option<String>` (e.g. `save` -> `"Writes your edits into [Hard].osu only."`, `export` -> `"Copies hitsounds into other difficulties with preview and backups."`, `exportOsz` -> `"Packages the saved mapset folder into a .osz archive."`, `revert` -> `"Discards unsaved edits and reloads the last saved .osu file."`).
     - `disabled_reason(&str, &HintContext) -> Option<&'static str>` (e.g. `toggleStemMonitor` -> `"No drum stem yet — click Drums on the Song header or Playback › Separate drums (AI)…"`).
   - Wired via `.on_hover_text(...)` / `.on_disabled_hover_text(...)` in `menus.rs` and `ribbon.rs` (zero allocations when unhovered).
4. **Start drop overlay, Drum lane audio drop, and accurate Tap-Record hint (`apps/native/src/start_drop.rs`, `apps/native/src/start.rs`, `apps/native/src/timeline_dnd.rs`, `apps/native/src/editor_screen.rs`, `crates/dawsu-application/src/lane_bulk.rs`, `apps/native/src/status.rs`, `apps/native/src/lib.rs`, `apps/native/src/menus_data.rs`, `apps/native/src/transport.rs`, `crates/dawsu-application/src/app_save_io/midi_and_instruments.rs`):**
   - **Start drop overlay (`start_drop.rs`):** When `ctx.input(|i| !i.raw.hovered_files.is_empty())` on Start screen and `!app.is_busy()`, paint a non-blocking translucent dashed overlay: *"Drop a `.osu`, `.osz`, or mapset folder to open"* (muted *"Wait for the current operation to finish…"* while busy), reusing `lib.rs:575-582`.
   - **Drum view audio drop:** Keep existing mapped `HeaderRow::Lane(i)` drop behavior; add `DropTarget::ReplaceDrumRow` for **unmapped `HeaderRow::Drum`** rows (`timeline.rs:353`) so dropping `.wav`/`.ogg` binds/creates that piece's canonical lane in 1 Undo step instead of falling through to `AddNewLane`. On merged multi-lane rows (`members.len() > 1`), replace the primary lane and show status `"Replaced primary lane ({name}); {k} velocity layers unchanged"`. Ensure `.mp3` drops trigger the same hitsound health warning as Inspector Replace (`inspector_track_header.rs`), and when `app.drum_vst().is_some_and(|v| v.is_enabled())` append `"Sample replaced on lane; Drum VST3 still overrides live playback until bounced or bypassed."` Slider-body drops remain out of scope.
   - **Tap-Record hint pill (`status.rs`, `lib.rs`):** Render in the **non-clipped right-to-left band** of `status.rs:150-161` beside `Typing`, clickable to disarm & commit:
     - Hardware MIDI armed (`midi_recorder.armed`): `"Recording MIDI ({port}) · Esc or Click to stop & commit"`.
     - Keyboard tap-record armed: `"Recording taps · Press A–; while playing (Space commits pass) · Esc or Click to stop"`.
     - Wire `Escape` in `lib.rs` (when `!stroke_active && app.tap_recording_armed()`) to call `toggle_tap_recording()` before falling through to `deselect`.
     - Clean up stale `"Numpad 1–9"` text in `menus_data.rs:74`, `transport.rs:359`, and `midi_and_instruments.rs:254, 355` so copy matches `input.rs:101-110` (`A–;`).

### Wave 2 — osu! Mapper QoL
1. **`Ctrl+G` jump & `Ctrl+Shift+C` Copy osu! timestamp (`crates/dawsu-application/src/commands_catalogue.rs`, `commands.rs`, `shortcuts.rs`, `apps/native/src/transport.rs`, `lib.rs`, `input.rs`, `menus_data.rs`):**
   - **Reuse** existing `presentation::selection_timestamp(app)` and `presentation::modding_timestamp(app.position_ms(), &[])` (`presentation.rs:106-150`); do not create a duplicate formatter.
   - Register `jumpToTime` (`Ctrl+G`) and `copyOsuTimestamp` (`Ctrl+Shift+C`) in both `osu!` and `DAW` presets as read-only/navigation commands (working in Editor, Overview, and Keysounds), dispatched via `requested_edit()` in `lib.rs` so keyboard, `Edit` menu, and `Ctrl+K` behave identically.
   - `transport.rs`: add a one-shot `select_all_on_open: bool` flag that sets `CCursorRange::two(0, char_len)` on the opening frame of `TextEdit` so typing or pasting `01:23:456 (1,2) -` replaces immediately; `Enter` seeks via `parse_time` and pans the playhead into view; `Esc` cancels.
   - `copyOsuTimestamp`: copies `selection_timestamp(&app).unwrap_or_else(|| modding_timestamp(app.position_ms(), &[]))` to clipboard and posts toast `"Copied {stamp}"`. Verify `Event::Copy` vs `Event::Key` when `Shift` is held (`input.rs:154-156`).
2. **"What plays here?" Inspector summary (`crates/dawsu-application/src/selection.rs`, `view.rs`, `apps/native/src/inspector_playback_summary.rs`, `inspector_selection.rs`):**
   - Extend `SelectionSummary` with a compact `#[serde(skip_serializing_if = "Vec::is_empty")] pub resolved_sounds: Vec<ResolvedSoundSummary>` (capped at 8 entries + `overflow_count: usize`) holding filename, origin (`Custom` / `Skin` / `AutoFallback`), effective volume (`played_volume`), `muted_by_mixer: bool`, `vst_note: Option<u8>` (when active Drum VST3 routes that lane per `app_playback.rs:505-513`), and `set_merge_note: Option<String>` (reusing `set_merges`, e.g. `"needs mix on Save"`).
   - Render the read-only `"What plays here?"` summary inside `apps/native/src/inspector_playback_summary.rs` (keeping `inspector_selection.rs` under 800 LOC). When Drum VST3 overrides live playback, state both truths (`"In osu!: drum-hitnormal.wav (skin) · Live: VST3 note 36"`). On multi-selection, show the first moment plus `(+N more)` and consolidate with the existing inline audition button (`inspector_selection.rs:468`) instead of adding a duplicate Play button.
3. **Unified Bancho `.osz` size budget gauge (`crates/dawsu-application/src/osz_budget.rs`, `app_save_io/osz_export.rs`, `apps/native/src/budget_bar.rs`, `bounce.rs`, `export.rs`, `prompts.rs`, `vst3_pack_dialog.rs`):**
   - Pure helper `bancho_osz_limit_bytes(longest_diff_ms: f64) -> u64`: `((5.0 + 10.0 * (longest_diff_ms.max(0.0) / 60_000.0)).min(100.0) * 1_048_576.0).round() as u64` (`0 ms -> 5 MB`, `60 s -> 15 MB`, `90 s -> 20 MB`, `>= 9.5 min -> 100 MB` cap; `>= 85%` caution, `> 100%` over; always advisory, never hard-blocks export).
   - Mapset byte scan mirrors `dawsu_osu_format::osz::collect` (`osz.rs:278-308`: skips `.dawsu-*`, `dawsu-backup*`, `.importing-*`, `.partial-*`, `.tmp`, symlinks), uses `entry.file_type()` + `fs::metadata(&path)` (never `DirEntry::metadata()`), and runs off the 60 Hz UI thread (cached per open mapset / export preview revision).
   - Embedded across all four surfaces:
     - **Bounce (`KitBounce` AND `KeyBounce` in `bounce.rs`):** show length-scaled Bancho total alongside Drum Bounce's conservative 10 MB drum-only ceiling; keep `budget_tone` parameterized so `cases/bounce.json` stays green.
     - **Export… (`export.rs`):** show projected post-export size (`current_mapset_bytes + staged_mix_bytes - stale_removed_bytes`, labeled `"est. uncompressed"`) against Bancho limit in the review header.
     - **Export .osz… (`prompts.rs` + `osz_export.rs`):** show the gauge inside `ExportOszDialog` when dirty; keep clean 1-click export instant (`smoke_tests/export_osz.rs:47` intact) and report final compressed size vs Bancho limit in completion status (`"Exported beatmap.osz (14.2 / 20.0 MB Bancho limit)"`, warning tone if over).
     - **Make hitsound pack from kit (`vst3_pack_dialog.rs`):** compute `selected_count * (44 + ((sample_rate as f64 * (max_length_ms as f64 / 1000.0)).round() as u64 * 4))` (or actual trimmed preview bytes once rendered), labeled clearly as `"Max un-trimmed WAV estimate: ~X.X MB (external folder)"` since `start_vst3_pack` never writes inside the open mapset.
4. **Prominent 1-click "Mute empty slider ends" (`crates/dawsu-hitsounding/src/slider_end_mute.rs`, `copy.rs`, `crates/dawsu-application/src/app_editing.rs`, `apps/native/src/export/options_card.rs`, `inspector_playback_summary.rs`, `inspector.rs`):**
   - Extract shared `find_unmuted_empty_slider_ends(...)` and `apply_slider_end_mute(...)` into `crates/dawsu-hitsounding/src/slider_end_mute.rs` and call from `copy.rs::mute_ends`.
   - Add `Application::count_unmuted_empty_slider_ends(&self, opts: &SliderEndMuteOptions) -> usize` and `Application::mute_empty_slider_ends(&mut self, opts: &SliderEndMuteOptions) -> Result<usize, String>`:
     - Canonical defaults for open-diff 1-click: `min_beats: 0.5`, `only_unhit: true`, `mute_spinner_ends: false`, `divisors: []`.
     - Skips moments already set to `[hitnormal(set, index)]` at `MINIMUM_PLAYED_VOLUME` (`5`), guaranteeing idempotency.
     - When `count == 0` (including `[Hitsounds]` diffs with 0 gameplay sliders or already-muted diffs), returns `Ok(0)` with status `"No unmuted empty slider ends found"` without pushing an Undo step or dirtying the map.
     - When `count > 0`, applies all changes inside one `composer.history.begin("Mute empty slider ends")` / `commit()` step.
   - **Export… (`export/options_card.rs`):** keep the existing top-level `EXPORT_MUTE_UNMATCHED` checkbox, display `"Affects N unaccented tails"` (computed asynchronously for the active export source — current diff or Shared Base — even before checking), and fold fine-grained sub-options (`Min length`, divisor presets, spinner ends, only unmatched) under an expandable `"Divisors & min length…"` disclosure.
   - **Difficulty tab (`inspector.rs` via `inspector_playback_summary.rs`):** add `"Mute empty slider ends (N)"` button (disabled with tooltip when `N == 0` or on a `[Hitsounds]` diff).

### Wave 3 — Cockpit Simplification
1. **Grouped `File` & `View` submenus (`apps/native/src/menus_data.rs`, `menus.rs`, `palette.rs`, `smoke_tests/mod.rs`):**
   - Add `Row::Submenu { label: &'static str, rows: &'static [Row] }` and a recursive `iter_items()` helper used by `menus.rs` (renderer + all 5 exhaustive tests) AND `palette::entries` (`palette.rs:126-129`) so moved items preserve their `"File"` / `"View"` category in `Ctrl+K`.
   - Keep **`Export…` top-level** in `File` (primary workflow exit; avoids 3-level hover cascades when menus fold into `≡` and preserves 12 existing `Export…` smoke tests). Account for **all 21** existing `File` items verbatim:
     - `Open map…`, `Open from osu!`, `Import ▸` (`Import .osz…`, `Import MIDI…`, `Import mania hitsounds…`, `Open keysound project…`), `Open map folder`, `---`, `Save`, `Save keysound project`, `Reload in osu!`, `Export…`, `Export more ▸` (`Export .osz…`, `Export MIDI…`), `Backups & Revert ▸` (`Revert to saved…`, `Revert mapset to original…`, `Undo revert`), `---`, `Start screen`, `Folders…`, `---`, `Preferences…`.
   - In `View`: group the 5 lane-filter/height controls (`Used lanes only`, `Collapse sample layers`, `Filter lanes…`, `Taller lanes`, `Shorter lanes`) under `Lanes ▸`, and add `Workspace ▸` (`Focus mode`, `Studio mode`), leaving all remaining `View` toggles one click away and `Edit layout…` untouched.
   - Keep submenus openable even when all children are disabled (e.g. `Backups & Revert ▸` on Overview) so mappers can hover disabled children to read why they are unavailable. Add `click_submenu_item` in `smoke_tests/mod.rs` and update moved-item smoke tests (`export_osz.rs`).
2. **`Kit ▾` shortcut on the Drum VST3 ribbon slot & `Ctrl+K` access (`apps/native/src/drums.rs`, `drum_setup.rs`, `drum_setup_presets.rs`, `lib.rs`, `crates/dawsu-application/src/commands_catalogue.rs`):**
   - Hoist `pack: Option<vst3_pack_dialog::PackDialog>` from `drum_setup_presets::PresetUi` onto `drums::DrumUi`, render it in `drums::windows` outside `if state.setup`, add `self.pack.is_some()` to `DrumUi::modal()` (`drums.rs:250`), and clear it on map close/change.
   - When a Drum VST3 is loaded (`live.is_some()`, even if bypassed), render a compact `Kit ▾` button next to the Drum VST3 slot with: `Rebuild from instrument…`, `Make hitsound pack from kit…`, `Drum Map Setup…`, and `Open plugin editor`.
   - Register `makeHitsoundPack` and `rebuildFromInstrument` in `commands_catalogue.rs` (`requested_edit()` dispatch in `lib.rs`), searchable in `Ctrl+K` even when Drums view is off. Before opening either modal, guard: require open map, Editor mode (not Overview/Keysounds), and loaded Drum VST3 (else toast `"Load a Drum VST3 instrument first"`), then call `self.drums.ensure_initialized(&self.app, &map)`.
3. **`Focus` vs. `Studio` workspace preset (`crates/dawsu-application/src/preferences.rs`, `app_editing.rs`, `apps/native/src/workspace_preset.rs`, `prompts.rs`, `ribbon.rs`, `prefs.rs`, `menus_data.rs`):**
   - Add `#[serde(default = "WorkspacePreset::studio")] pub workspace_preset: WorkspacePreset` (`Focus | Studio`) so existing `preferences.json` upgrades stay on `Studio` unchanged.
   - Combine Keyboard Preset (`DAW-like` / `osu! Editor`) and Workspace Mode (`Focus` / `Studio`) into one clean 2-section first-launch dialog in `apps/native/src/prompts.rs:533-550` (clearing `first_launch` only when both choices are confirmed; independent of shortcut preset; never altering `start.rs` or `cases/start.json`).
   - **Focus mode behavior:** on the `Hitsounds` tab, ribbon simplifies to `Select / Draw / Erase`, `Vol`, `Audition`, and `Snap + Grid` (hiding `Event Color`, `Object lines`, `Playhead` follow well, and `Drum VST3` well); `Hitsounds | Drums | Keysounds` tabs remain visible, and switching to `Drums` or `Keysounds` shows that tab's own essential controls (`drum_instrument_well` / `keysounds_toggles_well`). All menus, shortcuts, and `Ctrl+K` remain active.
   - **Bidirectional switching:** `Focus` displays a 1-click `Studio ▸` pill on the right of the ribbon (using dynamic `ribbon::right_group_width(preset)` instead of hardcoded `RIGHT_GROUP_WIDTH` so `compact_toolbar` and `1024 px` never collide); both directions are reachable anytime via `View > Workspace ▸` and `Preferences…`. `View > Edit layout…` stays untouched.
4. **Interactive Quick Start tour (`apps/native/src/quick_start.rs`, `lib.rs`):**
   - Keep `steps_for(...)` text and signature unchanged so `cases/quick-start.json` (`quick_start.rs:164-185`) stays green. Return `Option<QuickStartAsk>` (`OpenMediaPanel`, `SelectDrawTool`, `OpenMixer`, `OpenDifficultyTab`, `OpenExport`) wired to a `"Show me"` secondary button on all 5 cards.
   - On any `"Show me"` click: call `.surrender_focus()`, exit Overview (`self.overview.set_editor()`) and Keysounds (`self.keys_mode = false`), perform the UI action, and when seeking also center `self.view.start_ms` around `target_ms`.
   - **Seek targets:** Step 2 seeks to the first hit object (`1000 ms` on bundled practice `[Hard].osu`); Step 4 seeks to the first unhitsounded/problem moment if one exists, else falls back cleanly to the first slider tail or first hit object (because practice `[Hard].osu` has 0 empty moments).

---

## 4. Tasks (in execution order)

### Task 1 (Wave 1) — Title-row `Song | Drums` pill, top-bar `Ctrl+K` trigger, and tooltip catalog
- **Files:**
  - New: `apps/native/src/ux_hints.rs`
  - Updated: `crates/dawsu-application/src/stem_separation.rs` (zero-I/O progress accessor), `apps/native/src/timeline_ux.rs`, `apps/native/src/editor_screen.rs`, `apps/native/src/top_bar.rs`, `apps/native/src/menus.rs`, `apps/native/src/ribbon.rs`, `apps/native/src/lib.rs` (minimal hook)
- **Acceptance criteria:**
  1. Song title row shows segmented `Song | Drums` pill (`>= 190 px` header) or compact toggle (`170..190 px`) without colliding with `M/S/Wf/Music`; clicking toggles stem monitoring when loaded, shows live `%` progress with zero disk I/O while separating (resetting cleanly on failure/cancel), or opens the 2-option setup popup when absent.
  2. Top bar renders a clickable Search trigger budgeted jointly with `map_chip >= 120 px` and `fold_menus`, never shifting the centered transport (`1024×720`, `1280×720`, `1440×900`, `1920×1080`).
  3. Save/Export/Copy/Revert items display consequence tooltips and disabled items display prerequisite unlock tooltips on hover.
- **Verification:** Unit tests in `ux_hints.rs` and `top_bar.rs`; `egui_kittest` smoke tests at `1024×720`, `1280×720`, `1440×900` for pill bounds, stem popup, failure/cancel reset, and Search trigger; `architecture.rs`.

### Task 2 (Wave 1) — Start-screen drop overlay, Drum lane audio drop, and accurate Tap-Record pill
- **Files:**
  - New: `apps/native/src/start_drop.rs`
  - Updated: `apps/native/src/start.rs` (minimal hook), `apps/native/src/timeline_dnd.rs`, `apps/native/src/editor_screen.rs`, `crates/dawsu-application/src/lane_bulk.rs`, `apps/native/src/status.rs`, `apps/native/src/lib.rs`, `apps/native/src/menus_data.rs`, `apps/native/src/transport.rs`, `crates/dawsu-application/src/app_save_io/midi_and_instruments.rs`
- **Acceptance criteria:**
  1. Drag-hovering files over Start renders the non-blocking drop overlay (or muted busy notice when `app.is_busy()`); non-audio/corrupt drops fail gracefully without corrupting state.
  2. Dropping `.wav`/`.ogg` onto a mapped OR unmapped `HeaderRow::Drum` binds/replaces that row's lane in 1 Undo step (never falling through to `AddNewLane`), notes merged velocity layers when `members.len() > 1`, preserves `.mp3` health warning parity, and shows the VST3 override toast when Drum VST3 is enabled.
  3. Arming Tap Record displays the clickable pill in the non-clipped right band of `status.rs` with accurate `A–;` or MIDI port copy; `Esc` or clicking the pill disarms & commits; stale `"Numpad 1–9"` copy is scrubbed.
- **Verification:** Unit + `egui_kittest` tests for Start overlay (normal + busy), mapped/unmapped/merged/`.mp3`/VST3 Drum drops + Undo, and `1024×720` Tap-Record pill + `Esc`/click disarm; `architecture.rs`.

### Task 3 (Wave 2) — `commands_catalogue.rs` split, `Ctrl+G` / `Ctrl+Shift+C`, and `"What plays here?"` card
- **Files:**
  - New: `crates/dawsu-application/src/commands_catalogue.rs`, `apps/native/src/inspector_playback_summary.rs`
  - Updated: `crates/dawsu-application/src/commands.rs`, `shortcuts.rs`, `selection.rs`, `view.rs`, `apps/native/src/transport.rs`, `input.rs`, `lib.rs`, `menus_data.rs`, `inspector_selection.rs`
- **Acceptance criteria:**
  1. `commands.rs` drops well below its legacy ceiling via `commands_catalogue.rs` before new commands are added.
  2. `Ctrl+G` focuses & selects all text in `transport.rs` (instant overwrite + Enter seek & viewport pan + Esc cancel), and `Ctrl+Shift+C` copies `selection_timestamp` / `modding_timestamp` with toast across Editor, Overview, and Keysounds (via keyboard, `Edit` menu, and `Ctrl+K`).
  3. `"What plays here?"` renders compact resolved samples (`Custom`/`Skin`/`AutoFallback`), effective `%` volume, live Drum VST3 override truth, `set_merges` conflict note, and multi-selection `(+N more)` without duplicating the existing audition button.
- **Verification:** Unit tests for chord conflict checks and `SelectionSummary::resolved_sounds` (custom, skin, fallback, muted, active VST3, set-merge, multi-select); `egui_kittest` tests for `Ctrl+G` overwrite/seek, `Ctrl+Shift+C` in Editor & Overview, and Inspector summary; `architecture.rs`.

### Task 4 (Wave 2) — Unified Bancho `.osz` budget bar and idempotent 1-click `"Mute empty slider ends"`
- **Files:**
  - New: `crates/dawsu-hitsounding/src/slider_end_mute.rs`, `crates/dawsu-application/src/osz_budget.rs`, `apps/native/src/budget_bar.rs`
  - Updated: `crates/dawsu-hitsounding/src/copy.rs`, `crates/dawsu-application/src/app_editing.rs`, `app_save_io/osz_export.rs`, `apps/native/src/bounce.rs`, `export.rs`, `export/options_card.rs`, `prompts.rs`, `vst3_pack_dialog.rs`, `inspector_playback_summary.rs`, `inspector.rs` (minimal hook)
- **Acceptance criteria:**
  1. `bancho_osz_limit_bytes` computes `min(5 MB + 10 MB/min, 100 MB)` (`0 s -> 5 MB`, `60 s -> 15 MB`, `90 s -> 20 MB`, `600 s -> 100 MB`), folder scan mirrors `osz::collect` exclusions off the UI thread with zero `DirEntry::metadata()`, and renders across `KitBounce` (alongside its 10 MB drum-only ceiling), `KeyBounce`, `Export…`, `Export .osz…` (bar when dirty, size vs limit in clean export status), and `Make hitsound pack from kit` (fixed `/ 1000` WAV estimate).
  2. `Export…` shows affected-tail count for active source (current diff or Shared Base) beside the top-level checkbox with expandable `"Divisors & min length…"` disclosure.
  3. Difficulty tab button `"Mute empty slider ends (N)"` mutes unaccented tails (`>= 0.5` beats) in 1 Undo step, preserves accented/reverse/short sliders, and is strictly idempotent (second click or `[Hitsounds]` diff returns `0` with no Undo entry and no dirty flag).
- **Verification:** Unit tests in `osz_budget.rs` and `slider_end_mute.rs` (including idempotency, Undo restore, `[Hitsounds]` no-op); existing `bounce.rs` (`cases/bounce.json`) and `smoke_tests/export_osz.rs` stay green; `egui_kittest` tests for `Export…`, Difficulty tab, and `vst3_pack_dialog.rs`; `architecture.rs`.

### Task 5 (Wave 3) — Grouped menus, `Kit ▾` & `Ctrl+K` VST3 modals, `Focus`/`Studio` preset, and interactive Quick Start
- **Files:**
  - New: `apps/native/src/workspace_preset.rs`
  - Updated: `crates/dawsu-application/src/preferences.rs`, `app_editing.rs`, `commands_catalogue.rs`, `apps/native/src/menus_data.rs`, `menus.rs`, `palette.rs`, `drums.rs`, `drum_setup.rs`, `drum_setup_presets.rs`, `prompts.rs`, `ribbon.rs`, `prefs.rs`, `quick_start.rs`, `lib.rs` (minimal hook), `smoke_tests/mod.rs` (+ moved-item smoke tests)
- **Acceptance criteria:**
  1. All 21 `File` items and all `View` items are accounted for (`Export…` stays top-level); `menus.rs` tests and `palette::entries` recurse through `Row::Submenu`; submenus stay openable when children are disabled; all smoke tests pass unfolded (`1920×1080`) and folded (`1280×720`, `1024×720`).
  2. Hoisted `PackDialog` and `Rebuild` stay open across frames from both `Kit ▾` (visible whenever `live.is_some()`) and `Ctrl+K` from Hitsounds mode (never-opened Drums view), block timeline shortcuts (`DrumUi::modal() == true`), and refuse cleanly with toast when no VST3 is loaded.
  3. Existing `preferences.json` deserializes to `Studio`; combined first-launch modal in `prompts.rs` captures both Keyboard Preset and Workspace Mode atomically before clearing `first_launch`; `Focus` <-> `Studio` persists across restart, works cleanly at `1024×720` with `compact_toolbar` on/off, and leaves `View > Edit layout…` untouched.
  4. All 5 Quick Start cards keep `steps_for` parity (`cases/quick-start.json`) and offer non-focus-stealing `"Show me"` actions that exit Overview/Keysounds, pan playhead into view, and fall back gracefully on practice `[Hard].osu`.
- **Verification:** Unit + `egui_kittest` tests for every criterion above; full `node tools/verify-handoff.mjs --auto` + manual native desktop walkthrough on a copied mapset.

---

## 5. Risks and mitigations

| Risk | Likelihood | Impact | Mitigation |
| --- | --- | --- | --- |
| **LOC cap or legacy ratchet failure (`commands.rs` 805/820, `inspector_selection.rs` 720/800, legacy `>800` files)** | High if unplanned | Fails `architecture.rs` gate | Pre-split `commands_catalogue.rs`, `slider_end_mute.rs`, `osz_budget.rs`, `ux_hints.rs`, `start_drop.rs`, `inspector_playback_summary.rs`, `budget_bar.rs`, `workspace_preset.rs`; run `architecture.rs` after every task. |
| **60 Hz UI-thread stall from stem status or `.osz` folder scan** | High if naive | Frame drops / NTFS test failure | Add zero-I/O `stem_separation_job_progress(&self)`; run folder byte scan off UI thread cached per mapset/preview revision using `entry.file_type()` + `fs::metadata(&path)` (never `DirEntry::metadata()`). |
| **Top-bar crowding or menu-fold flicker on `1024–1680 px` windows** | Medium | Shifts centered transport or breaks `top_bar` tests | Budget `search_pill_width`, `chip_max >= 120 px`, and `fold_menus` via one geometry helper in `top_bar.rs`; smoke-test at `1024×720`, `1280×720`, `1440×900`, `1920×1080`. |
| **Submenu reorganization breaking `palette.rs`, Overview rules, or smoke tests** | Medium | Lost palette groups or 14+ red smoke tests | Keep `Export…` top-level, recurse via `iter_items()` in `menus.rs` + `palette.rs`, add `click_submenu_item`, test both folded (`≡`) and unfolded menus. |
| **First-launch modal change blocking existing `smoke_tests` or surprising existing users** | Medium | Red smoke suite or missing tools after upgrade | Default deserialized `WorkspacePreset` to `Studio` for existing `preferences.json`; combine both choices in `prompts.rs:533-550` and verify `smoke_tests::build_harness` `first_launch` handling. |

---

## 6. Remaining runtime checks & unverified assumptions

- **OS `Ctrl+Shift+C` event dispatch:** Confirm on real Windows (and macOS `Cmd+Shift+C`) desktop builds that `winit` forwards `Ctrl+Shift+C` as `Event::Key` without swallowing it as `Event::Copy`.
- **Bancho length approximation vs. compressed `.osz`:** `longest_diff_ms` (first-to-last hit object span, falling back to song duration) slightly differs from break-adjusted drain time, and raw folder bytes overestimate deflate-compressed WAV `.osz` archives — label preview as `"est. uncompressed"` and report exact compressed bytes after `Export .osz…` writes the ZIP.
- **3-level submenu popup positioning when folded (`≡`):** Verify `egui::Popup` edge clamping for `≡ -> File -> Import ▸` at `1024×720` (`CRAMPED_SIZE`).
- **`smoke_tests::build_harness` first-launch flag:** Check whether existing smoke tests suppress `first_launch` or click through `"Choose your keyboard preset"` before editing `prompts.rs:533-550`.

---

## 7. Settled grilling decisions (preserved verbatim + verified adjustments)

### Round 1 (Wave 1 — Quick Wins)
- **Waveform `Song | Drums` pill:** Upgrades the existing stem control onto the Song title row; when no stem exists, clicking opens a 2-option popup (*"Separate drums with AI…"* / *"Attach stem file…"*), and shows zero-I/O live progress (`Drums 42%`) while separating.
- **Top-bar `Ctrl+K` Search pill:** Sits next to the map name, shrinks to a magnifying-glass icon on tighter widths, and yields cleanly before folding the 6 menus (`Ctrl+K` always works).
- **Drag-and-drop scope:** Visual Start-screen drop overlay for `.osu`/`.osz`/folders; dropping `.wav`/`.ogg` onto mapped or unmapped Drum view lane headers binds/replaces the lane sample in 1 Undo step and shows a toast if a Drum VST3 overrides live playback; slider-body drops skipped for now.
- **Tooltips & Tap-Record hint:** Plain consequence tooltips on Save/Export/Copy/Revert, prerequisite *"how to unlock"* hints on disabled controls, and a clickable non-clipped status-bar pill (*"Press A–; while playing · Esc or Click to stop"*, or MIDI port variant) whenever Tap Record is armed.

### Round 2 (Wave 2 — osu! Mapper QoL)
- **osu! Modding v2 timestamps (`Ctrl+Shift+C` / `Ctrl+G`):** Reuses `presentation::selection_timestamp` / `modding_timestamp` (`01:23:456 (1,2) -` or `01:23:456 -`); `Ctrl+G` focuses and selects all text in the clock box so pasting jumps immediately on Enter.
- **"What plays here?" Inspector summary:** Shows resolved sample files (`(skin)` vs custom `.wav`/`.ogg`), effective `%` volume, live Drum VST3 override truth when active, and a `needs mix on Save` note if sets clash; multi-selection shows the first moment plus `(+N more)` using the consolidated audition button.
- **`.osz` upload-size budget gauge:** Uses osu!'s exact length-scaled Bancho limit (`5 MB + 10 MB/min`, up to `100 MB`) in `Export…`, `Export .osz…` (bar when dirty; compressed size vs limit in status on clean 1-click export), and `Bounce` (`KitBounce` + `KeyBounce`, keeping Drum Bounce's conservative 10 MB drum-only ceiling alongside the Bancho total), plus corrected upper-bound WAV estimate in `Make hitsound pack from kit`.
- **1-click "Mute empty slider ends":** Keeps top-level `"Mute unaccented slider ends (5%)"` checkbox in `Export…` with affected-tail count and expandable `"Divisors & min length…"` disclosure, AND adds an idempotent 1-click `"Mute empty slider ends (N)"` action inside the Difficulty inspector tab for the open difficulty (1 Undo step).

### Round 3 (Wave 3 — Cockpit Simplification)
- **`Focus` vs. `Studio` workspace preset:** Existing users stay on `Studio`; every new install is asked explicitly (`Focus` vs. `Studio`) alongside shortcut preset in `prompts.rs`, independent of shortcut choice. `Focus` keeps `Select / Draw / Erase`, `Vol`, `Audition`, `Snap + Grid`, and the `Hitsounds | Drums | Keysounds` tabs visible, plus a 1-click `Studio ▸` switch and `View > Workspace ▸` / `Preferences…` return path.
- **Grouped `File` & `View` menus:** Secondary `File` items grouped into `Import ▸`, `Export more ▸`, and `Backups & Revert ▸` (keeping `Open…`, `Save`, `Export…`, `Reload in osu!`, `Start screen`, `Folders…`, `Preferences…` top-level and accounting for all 21 items); `View` lane-filter/height items grouped under `Lanes ▸` plus `Workspace ▸`.
- **`Kit ▾` ribbon shortcut:** Compact `Kit ▾` dropdown next to the Drum VST3 slot (`Rebuild from instrument…`, `Make hitsound pack from kit…`, `Drum Map Setup…`, `Open plugin editor`), plus Pack & Rebuild searchable in `Ctrl+K` even when Drums view is off (with hoisted `PackDialog`).
- **Interactive Quick Start tour:** `"Show me"` button on all 5 cards opens its real panel/tool without stealing focus, exits Overview/Keysounds, and pans/seeks to a real hit object / problem (with safe fallback on bundled practice `[Hard].osu`).
