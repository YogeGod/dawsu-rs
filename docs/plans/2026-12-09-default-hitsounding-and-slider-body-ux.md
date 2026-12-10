# Implementation Plan: Default Hitsounding Mode & Direct Slider Body / Whistle / Tick Editing

**Branch:** `feat/default-hitsounding-and-slider-ux` (branched off `release/v2.0.0-beta.1` at `f44cd69`; `release/v2.0.0-beta.1` remains untouched).
**Status:** Approved & revised after `/plan-review` (all 6 findings folded in + sample-set folder coloring & move-past-other-sample-sets added).

---

## 1. Goal and Non-Goals

### Goals
1. **Default Hitsounding Mode (`default_hitsound_mode`)**:
   - Provide an explicit editor toggle (top workspace ribbon + Edit menu + Command Palette) that constrains hitsound editing to **osu!stable-native default skin combinations** (zero custom sample mixes, zero extra `.wav` exports on Save).
   - **Smart swap on conflict (owner decision A1):**
     - At most one `hitnormal` bank (`Normal`, `Soft`, or `Drum`) per moment — placing a different `hitnormal` atomically replaces the existing one in the same undo step.
     - At most one addition bank (`Normal`, `Soft`, or `Drum`) shared across `hitwhistle`, `hitfinish`, and `hitclap` on a moment — placing an addition from bank `S` when the moment already has additions from bank `S' != S` atomically re-banks existing additions on that moment to `S`.
     - If an addition is placed on a moment that has no `hitnormal`, automatically ensure a default `hitnormal` exists (inheriting the moment's timing-point bank or `S`) so `MixReason::NoHitnormal` never occurs.
     - Keep one shared volume per moment (collapse per-hit volume overrides via `collapse_uniform_moment_volume`) so `MixReason::VolumesDiffer` never occurs.
   - **Scope, Drums tab, and Volume Controller (owner decision A2):**
     - In Hitsounds view, hide non-default/custom lanes while Default Hitsounding mode is ON and display the 12 canonical default skin lanes (`Normal`/`Soft`/`Drum` × `hitnormal`/`hitwhistle`/`hitfinish`/`hitclap`) non-destructively (existing custom hits/lanes remain untouched in the document if the user turns Default mode off).
     - In Drums view, automatically bind to `DEFAULT_OSU_KIT_NAME` (`"Default osu! kit (12 skin sounds)"`), remembering and restoring the user's prior drum map ID when toggled off, and route drum insertions/moves through the same smart-swap rules.
     - Auto-switch the bottom volume lane to **Line mode** (`set_volume_lane_line_mode(true)`) when turned ON, remembering and restoring the user's previous volume lane mode when turned OFF.
2. **Direct Slider Body, Whistle & Tick Editing (owner decision A3):**
   - Right-click any slider span on the **Song objects bar** to open an instant, live floating popover showing:
     - Slider timestamp + tick count/sample readout (`N ticks · <set>-slidertick`) + audition preview button.
     - Instant segmented bank pills (`Normal | Soft | Drum`) for Slide & Tick set.
     - Instant **Slide whistle** toggle switch + bank pills (`Auto | Normal | Soft | Drum`).
     - Live **Body volume** slider (`5%..=100%`) committing on drag release / Enter (avoiding 60 Hz undo spam).
     - No manual **Apply body** button required.
   - Render subtle tick markers along zoomed-in slider spans on the Song objects bar so mappers can see where slider ticks land.
   - Mirror the exact same shared instant controls inside **Inspector › Selection › Slider body sounds**, eliminating the old ComboBoxes and manual **Apply body** button.
3. **Sample-Set Folder Coloring & Reordering Past Other Sample Sets (owner addition):**
   - Persist `folder_colours: BTreeMap<String, String>` on `LaneLayout` (`project.rs` / `view.rs`), undoable via `Application::set_folder_color`, tinting sample-set folder headers (`Normal`, `Soft`, `Drum`) via `Alt+click` or right-click **Folder color…** (`ColorPopover`).
   - Upgrade `folder_dnd.rs` so dragging any folder past another folder's header midpoint snaps past tall expanded folders immediately (with accent outline & floating `"Moving <Name> folder"` chip), plus add right-click folder context menu (`Move up`, `Move down`, `Folder color…`, `Color all lanes in folder…`, `Reset folder color`).

### Non-Goals
- Do **not** alter or merge Playback › **Skin sounds only** (`crates/dawsu-application/src/skin_only.rs:83-89`), which remains an independent playback-only listening toggle.
- Do **not** destructively delete existing custom hits or `.wav` files from a mapset when toggling Default Hitsounding mode ON.
- Do **not** add per-tick custom sample index authoring (osu!stable native slider ticks share the slider body's sample set and volume; custom tick rendering remains a separate export/render concern in `crates/dawsu-hitsounding/src/tick_render.rs`).
- Do **not** introduce new third-party dependencies or violate `crates/dawsu-application/tests/architecture.rs` 800-LOC / legacy file-size ratchets.

---

## 2. Current State

- **Native osu!stable mix rules:** `crates/dawsu-hitsounding/src/compile.rs:335-377` defines `MixReason` (`VolumesDiffer`, `AdditionsDiffer`, `NoHitnormal`, `IndexesDiffer`, `OtherSound`) and `mix_reason()`. `crates/dawsu-hitsounding/src/compile_skin.rs:1-80` resolves index `0` and unshadowed index `1` `LaneSource::Skin` hits as one native default skin hit.
- **Unconstrained composer editing:** `crates/dawsu-editor-composer/src/lib.rs:28-102` (`Composer`), `280-328` (`move_by_in_view`), `369` (`volume_for_lanes`), `721` (`paste`), and `1004-1023` (`ToolTarget::insert`) allow stacking arbitrary hitnormals, mixing multiple addition banks, or creating per-hit volume overrides on the same moment. `collapse_uniform_moment_volume` already exists at `crates/dawsu-editor-composer/src/lib.rs:56-71`.
- **Drums editing & built-in default kit:** `crates/dawsu-hitsounding/src/drums.rs:120` defines `DEFAULT_OSU_KIT_NAME = "Default osu! kit (12 skin sounds)"`. `crates/dawsu-application/src/drum_editing.rs:57-120` (`choose_member_lane`) and `318-336` (`DrumRowTarget::insert`) insert hits into `Composer` without default-bank conflict resolution. `crates/dawsu-application/src/drum_view.rs:185-255` manages active drum maps per difficulty/mapset.
- **Volume line mode & preferences:** `crates/dawsu-application/src/preferences.rs:75, 152` persists `protect_hitnormals` and `volume_lane_line_mode`; `crates/dawsu-application/src/volume_line.rs:127-131` exposes `Application::set_volume_lane_line_mode(bool)`; `apps/native/src/timeline/volume_line.rs:38-80` renders the bottom `Per-note | Line` header.
- **Playback-only skin listening toggle:** `crates/dawsu-application/src/skin_only.rs:83-89` (`skin_sounds_only`) is playback-only and must stay separate from editing mode `default_hitsound_mode`.
- **Slider body model & editing:**
  - `crates/dawsu-hitsounding/src/model.rs:217-315` (`SliderBody`, `BodyState`) and `755-824` (`set_body_set`, `set_body_whistle`, `set_body_whistle_set`, `set_body_volume`) already handle slide/tick sets, whistle toggle/bank, and head+body volume synchronization.
  - `crates/dawsu-application/src/slider_body.rs:4-100` (`Application::edit_slider_body`) currently refuses edits unless `doc.selected_slider_body_index() == Some(index)` (line 34).
  - `crates/dawsu-application/src/presentation.rs:9-56` (`GameplayOverlay`) emits `"slider"` spans `(kind, start, end, object_index)` matching `model.bodies()`.
  - `apps/native/src/timeline.rs:1555-1634` renders slider spans and hit circles on `song_row` using `song_cull::span_range`, with no right-click hit-testing or tick markers.
  - `apps/native/src/inspector_selection.rs:536-589` renders `Slider body sounds` only when a slider hit is selected, using ComboBoxes and a manual `"Apply body"` button.

---

## 3. Design

### Architecture & Data Flow

```mermaid
flowchart TD
    Ribbon["Ribbon 'Default' Toggle + Edit Menu"] --> AppState["Application::set_default_hitsound_mode(on)"]
    AppState --> Prefs["Preferences + Session Restore (prev Line mode & prev Drum kit)"]
    AppState --> VolLine["set_volume_lane_line_mode(true)"]
    AppState --> DrumKit["DrumView: bind DEFAULT_OSU_KIT_NAME / restore"]
    AppState --> ComposerFlag["Composer.default_hitsound_mode"]
    ComposerFlag --> DefaultEngine["dawsu-editor-composer::default_mode (smart-swap engine)"]
    DefaultEngine --> HitsoundEdits["Composer::insert / move_by_in_view / paste / volume_for_lanes"]
    DefaultEngine --> DrumEdits["DrumRowTarget::insert / move_by"]
    ComposerFlag --> LaneFilter["timeline::lanes_with (12 default skin lanes only)"]

    SongBar["Song Objects Bar (timeline.rs)"] -->|Right-click slider span| Popover["slider_popover.rs (floating live popover)"]
    Inspector["inspector_selection.rs (Slider body sounds)"] -->|Shared widget| Popover
    Popover -->|Instant edit| SliderAPI["Application::edit_slider_body_at(index, ...)"]
    SliderAPI --> ModelBody["Hitsounds::set_body_set / whistle / volume"]
```

### Key Design Decisions
1. **Dedicated Composer Submodule (`crates/dawsu-editor-composer/src/default_mode.rs`)**:
   - Keeps `crates/dawsu-editor-composer/src/lib.rs` (ratchet `1,075` LOC) clean and isolates all osu!stable default-bank smart-swap logic in one pure, unit-testable module:
     - `is_default_skin_lane(hits: &Hitsounds, lane: &SampleIdentity) -> bool`: true for `SampleIdentity::Standard { sound: Sound::Hit(_), index, .. }` with `index.get() == 0` (or `index.get() <= 1` when `LaneSource::Skin`).
     - `canonical_default_lane(set: SampleSet, sound: Hitsound) -> SampleIdentity`: `Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }`.
     - `apply_default_insert(hits: &mut Hitsounds, id: MomentId, lane: &SampleIdentity, fallback_normal_set: SampleSet) -> Option<SampleIdentity>`:
       - Rejects non-default lanes (`None`).
       - Canonicalizes `index` to `0` (`LaneSource::Skin`).
       - If placing `Hitsound::Normal`: removes any other `Hitsound::Normal` on `id` before adding `lane`.
       - If placing an addition (`Whistle`/`Finish`/`Clap`) in set `S`:
         - Finds all existing additions on `id` in any set `S' != S`, removes them, and re-adds each with set `S` (preserving their `Whistle`/`Finish`/`Clap` roles, single undo transaction).
         - If `id` has no `Hitsound::Normal`, adds `canonical_default_lane(fallback_normal_set, Hitsound::Normal)` so `MixReason::NoHitnormal` cannot happen.
       - Collapses moment volume (`collapse_uniform_moment_volume`) so every hit on `id` shares the moment's single volume.
     - `enforce_default_moment(hits: &mut Hitsounds, id: MomentId, preferred_addition_set: Option<SampleSet>)`: used by `move_by_in_view` and `paste` to normalize any moved/pasted hits landing on a moment.
2. **Non-Destructive Default Mode Toggle & Session Restore (`Application` + `DrumView`)**:
   - Store `default_hitsound_mode: bool` in `Preferences` (default `false`, synced to `Composer::default_hitsound_mode` on open and on toggle, just like `protect_hitnormals`).
   - Track in-session restore state on `Application` / `DrumView`:
     - `prev_volume_line_mode: Option<bool>`: saved when toggling ON, restored when toggling OFF (cleared if user closes/reopens).
     - `prev_drum_map_id: Option<String>`: when toggling ON while in Drums mode (or when switching into Drums mode while Default mode is ON), switch active drum map to `builtin:Default osu! kit (12 skin sounds)` and remember previous map ID; restore it when Default mode is toggled OFF.
   - In `apps/native/src/timeline.rs` (`lanes_with`): when `app.default_hitsound_mode()` is true, filter rows to default skin lanes (`index == Some(0)` and `group.is_some()` and `!layer`), ensuring all 12 standard skin lanes are available (`show_default_skin_lanes` or ensuring they exist in `SceneSnapshot`) while custom lanes stay hidden (never deleted).
   - Ribbon placement (`apps/native/src/ribbon.rs`): add a compact `"Default"` toggle pill in the Hitsounds/Drums center toolbar (hidden in Keysounds mode), keeping total width within the `1024 px` compact ribbon test (`wave2_layout` / `ux_wave3`). Mirror under **Edit** menu (`"Default hitsounding"`) and Command Palette.
3. **Direct Slider Body / Whistle / Tick API (`crates/dawsu-application/src/slider_body.rs`)**:
   - Add `#[derive(Debug, Clone, PartialEq)] pub struct SliderBodyInfo { pub index: usize, pub object_index: usize, pub start_ms: f64, pub end_ms: f64, pub set: Option<SampleSet>, pub whistle: bool, pub whistle_set: Option<SampleSet>, pub volume: i32, pub tick_times_ms: Vec<f64>, pub tick_sample_name: String }`.
   - Add `Application::slider_body_for_object(&self, object_index: usize) -> Option<SliderBodyInfo>` using `document.file.hit_objects().get(object_index)` line lookup against `hits.bodies()`.
   - Add `Application::edit_slider_body_at(&mut self, index: usize, set: Option<SampleSet>, whistle_set: Option<Option<SampleSet>>, whistle: bool, volume: i32) -> Result<(), String>` performing the exact bounds-checked edit, sample decode/cache, and `sync_audio()` without requiring `doc.selected_slider_body_index() == Some(index)`. Have existing `edit_slider_body` check `selected_slider_body_index` and delegate to `edit_slider_body_at`.
   - Add `Application::audition_slider_body(&mut self, index: usize, which: SliderBodyPreview)` (auditioning slide, whistle, or tick sample through existing `Application::audition`).
4. **Shared Instant Slider Controls & Song Bar Popover (`apps/native/src/slider_popover.rs`)**:
   - New focused module (< 350 LOC) owning:
     - `SliderPopoverState { open: Option<(usize, Pos2)>, volume_draft: Option<(usize, i32)> }` (auto-closes on map switch, Escape, or outside click).
     - `show_controls(ui, app, info, volume_draft, compact)`: shared instant UI used by BOTH the floating Song bar popover and `apps/native/src/inspector_selection.rs`:
       - Segmented pills `Normal | Soft | Drum` for Slide & Tick set -> calls `edit_slider_body_at` immediately on click.
       - Instant `Slide whistle` switch + `Auto | Normal | Soft | Drum` pills -> calls `edit_slider_body_at` immediately on click.
       - `Body volume` slider (`5%..=100%`) -> edits local `volume_draft` during drag, commits once on `drag_stopped()` / `lost_focus()` (1 Undo step per drag, never 60 Undo steps!).
       - Ticks readout (`"N ticks · <set>-slidertick"`) + tiny preview buttons (`Slide`, `Tick`, `Whistle`) + subtle note `"Volume applies to slider body, ticks, and head"`.
   - In `apps/native/src/timeline.rs` (`song_row` object painting, lines 1568–1633):
     - Hit-test right-click (`secondary_clicked`) inside `song_row` against visible `"slider"` spans (preferring the topmost/latest span when overlapping), emitting `Action::OpenSliderBodyPopover { object_index, anchor }`.
     - Paint subtle hover outline on hovered slider span + tooltip `"Right-click to edit slider body, whistle & ticks"`.
     - When a slider span is wide enough (`>= 8 px` per tick), paint tiny tick dots along the slider track inside `song_row` using `body.ticks()` (cached/culled with `song_cull`).

---

## 4. Tasks (Ordered — Revised Post `/plan-review`)

- **Review mitigations incorporated:**
  - **C1:** `DrumView::sync_default_hitsound_mode` called from `sync_on_document_open` snapshots and restores full `Kit` state instead of `Application` owning `DrumView`.
  - **C2:** All interactive edit paths (`insert`, `paint_hits_on_lane`, `toggle_step_hit`, `move_by_in_view`, `paste`, `duplicate`, `repeat`, `volume_for_lanes`, `volume_for_selected_hits`, `set_hit_values`, and `drum_editing` equivalents) route through `default_mode`, unifying volume unconditionally via `hits.set_volume(id, target)`.
  - **M1:** Ensure all 12 canonical default skin lanes exist via `history.update_external` + project them in `lane_header_rows` when `default_hitsound_mode` is true.
  - **M2:** Use the placed addition's own `SampleSet` as `fallback_normal_set` (no `dawsu-osu-format` dependency in `dawsu-editor-composer`), and allow smart-swap replacement of `hitnormal` even when `protect_normals == true`.
  - **M3:** Cache `slider_ticks` per `object_index` inside `timeline::song(app)` (zero per-frame `hits.bodies()` scans).
  - **M4:** Bounds-check `edit_slider_body_at`, track `document_generation` in `SliderPopoverState`, disable Set pills when `set == None`, decode uncached slide/tick/whistle clips on demand in `audition_slider_body`, and gate `song_row` right-click hit-testing.
  - **Folder addition:** Persist undoable `LaneLayout::folder_colours`, add `ColorTarget::SampleFolder` + folder context menu, and upgrade `folder_dnd.rs` header-midpoint dragging past tall expanded folders.

### Task 1: Shared Default Hitsounding Constraint Engine (`dawsu-editor-composer`)
- **Files:** Create `crates/dawsu-editor-composer/src/default_mode.rs`; edit `crates/dawsu-editor-composer/src/lib.rs` (add `mod default_mode;`, `pub default_hitsound_mode: bool`, wire `insert`, `move_by_in_view`, `paste`, `volume_for_lanes`).
- **Acceptance criteria:**
  - In `default_hitsound_mode = true`, inserting a second `hitnormal` replaces the first in 1 undo step; inserting a conflicting addition bank re-banks existing additions on that moment and ensures a `hitnormal` exists; volume edits keep one uniform volume per moment; non-default/custom lanes are rejected cleanly.
  - Running `dawsu_hitsounding::compile::mix_reason` on every resulting moment returns `None` (zero sample mixes).
- **Verification:** `cargo nextest run -p dawsu-editor-composer -E 'test(/default_mode/)' --locked`.

### Task 2: Application Toggle, Auto Line Mode, and Drums Tab Integration (`dawsu-application`)
- **Files:** Edit `crates/dawsu-application/src/preferences.rs`, `crates/dawsu-application/src/app_editing.rs`, `crates/dawsu-application/src/app_save_io/poll.rs`, `crates/dawsu-application/src/drum_editing.rs`, `crates/dawsu-application/src/drum_view.rs`, `crates/dawsu-application/src/lib.rs`.
- **Acceptance criteria:**
  - `app.set_default_hitsound_mode(true)` persists the flag, syncs `composer.default_hitsound_mode`, saves prior `volume_lane_line_mode` and switches to `true`, and ensures `DEFAULT_OSU_KIT_NAME` is active in Drums mode (restoring prior line mode and prior drum map ID when toggled `false`).
  - `DrumRowTarget::insert` and `DrumRowTarget::move_by` enforce `default_mode` smart-swap when active, producing zero `MixReason` conflicts even when painting across Kick/Snare/Clap/Hat rows.
  - Turning Default mode ON/OFF does not delete existing custom hits from the document.
  - Playback › `skin_sounds_only` stays independent.
- **Verification:** `cargo nextest run -p dawsu-application -E 'test(/default_hitsound|drum_editing|skin_only|architecture/)' --locked`.

### Task 3: Ribbon Toggle, Edit Menu Entry & Default-Only Lane Filtering (`apps/native`)
- **Files:** Edit `apps/native/src/ribbon.rs`, `apps/native/src/menus_data.rs`, `apps/native/src/menus.rs`, `apps/native/src/timeline.rs` (`lanes_with`), `apps/native/src/lib.rs`.
- **Acceptance criteria:**
  - Compact `"Default"` pill appears in the Hitsounds/Drums ribbon (hidden in Keysounds) and toggles `default_hitsound_mode`, plus mirrors in **Edit** menu and Command Palette (`Ctrl+K`).
  - When ON in Hitsounds mode, timeline shows only the 12 default skin lanes (custom lanes hidden non-destructively); when OFF, previous lane visibility returns.
  - `1024 px` narrow toolbar layout tests (`wave2_layout`, `ux_wave3`) continue to pass with zero overflow.
- **Verification:** `cargo nextest run -p dawsu-native -E 'test(/wave2_layout|ux_wave3|volume_line_toggle/)' --locked`.

### Task 4: Direct Slider Body / Whistle / Tick Backend API (`dawsu-application`)
- **Files:** Edit `crates/dawsu-application/src/slider_body.rs`, `crates/dawsu-application/src/selection.rs` (add `tick_count` + `tick_sample_name` to `SliderBodySelection` if needed for Inspector parity).
- **Acceptance criteria:**
  - `app.slider_body_for_object(object_index)` returns `Some(SliderBodyInfo)` for any slider in `document.file.hit_objects()` and `None` for circles/spinners/out-of-bounds.
  - `app.edit_slider_body_at(index, ...)` edits slide/tick set, whistle toggle, whistle set, and volume (with 5% floor + head volume sync) in 1 undo step without requiring hit selection, and returns an error only if busy/stroke-open/out-of-bounds.
  - Existing `edit_slider_body` tests pass unchanged.
- **Verification:** `cargo nextest run -p dawsu-application -E 'test(/slider_body/)' --locked`.

### Task 5: Song Bar Right-Click Slider Popover, Tick Dots & Instant Inspector Mirror (`apps/native`)
- **Files:** Create `apps/native/src/slider_popover.rs`; edit `apps/native/src/lib.rs`, `apps/native/src/editor_screen.rs`, `apps/native/src/timeline.rs`, `apps/native/src/inspector_selection.rs`.
- **Acceptance criteria:**
  - Right-clicking any slider span on `song_row` opens the anchored popover clamped to viewport; Escape or outside click closes it; map switch closes it.
  - Clicking `Normal | Soft | Drum`, toggling `Slide whistle`, choosing `Auto | Normal | Soft | Drum`, or releasing the `Body volume` slider commits immediately (1 undo step per change, zero manual **Apply body** button).
  - Inspector › Selection › Slider body sounds uses the same shared instant controls (removing `"Apply body"`).
  - Zoomed-in slider spans on `song_row` display subtle tick dots matching `SliderBody::ticks()`.
- **Verification:** `cargo nextest run -p dawsu-native -E 'test(/inspector|slider_popover/)' --locked`.

### Task 6: Headless `egui_kittest` Smoke Tests & Full Verification Gate
- **Files:** Create `apps/native/src/smoke_tests/default_mode_and_sliders.rs`; edit `apps/native/src/smoke_tests/mod.rs`.
- **Acceptance criteria:**
  - End-to-end headless journeys verify:
    1. Toggling `"Default"` in ribbon auto-switches to Line volume mode, hides custom lanes, smart-swaps conflicting `hitnormal` and addition banks in Hitsounds & Drums views, restores previous kit & Per-note mode on toggle OFF, and compiles with zero `NeedsSampleMix` save problems.
    2. Right-clicking a slider on `song_row` opens the popover, instantly changes slide/tick set + whistle + volume, mirrors live in Inspector, and undoes cleanly with `Ctrl+Z`.
  - Full `node tools/verify-handoff.mjs --auto --nextest` passes with 0 Clippy warnings and green `architecture` LOC checks.
- **Verification:** `$env:TEMP = "E:\dev-caches\tmp"; $env:TMP = "E:\dev-caches\tmp"; $env:CARGO_TARGET_DIR = "E:\dev-caches\cargo-target-track1"; $env:NEXTEST_TEST_THREADS = "4"; node tools/verify-handoff.mjs --auto --nextest`.

---

## 5. Risks and Mitigations

1. **Existing custom hits on a moment when Default mode is toggled ON:**
   - *Risk:* If a moment already has custom-index or mixed hits before the user turns Default mode ON, editing that moment could leave stale custom hits mixed with new default hits.
   - *Mitigation:* On any Default-mode edit to a moment, strip/normalize conflicting non-default hits on *that edited moment only* inside the same undo step (leaving untouched moments intact so toggling Default mode ON/OFF is non-destructive).
2. **`BodyVolumeNeedsHead` on Save when slider body volume differs from head (`compile.rs:55-57`):**
   - *Risk:* Changing body volume moves the slider head's volume too (`model.rs:814-823`), which could surprise mappers if undocumented.
   - *Mitigation:* Display a compact 1-line note inside the popover (`"Volume applies to body, ticks, and head"`) and reuse existing `set_body_volume` so head+body stay in sync automatically.
3. **1024 px Compact Ribbon Overflow:**
   - *Risk:* Adding a `"Default"` toggle pill to `ribbon.rs` could push the ribbon past 1024 px on cramped viewports.
   - *Mitigation:* Use a compact icon/short label in compact mode (`compact_toolbar`) and verify `wave2_layout` + `ux_wave3` narrow-viewport tests.
4. **Live Drum VST3 vs Default Hitsounding Mode:**
   - *Risk:* If a Drum VST3 plugin is loaded in Drums view while the user toggles Default mode ON, VST3 audio overrides default skin playback.
   - *Mitigation:* Keep Drum VST3 independent (do not unload the user's VST3), and show a non-blocking status/tooltip hint if a Drum VST3 is active while Default mode is ON.
5. **File-Size Ratchets (`architecture.rs`):**
   - *Risk:* `crates/dawsu-editor-composer/src/lib.rs`, `apps/native/src/timeline.rs`, and `apps/native/src/inspector_selection.rs` are large files near ratchets.
   - *Mitigation:* Place all new logic in focused submodules (`crates/dawsu-editor-composer/src/default_mode.rs` and `apps/native/src/slider_popover.rs`) and keep call-site edits minimal.

---

## 6. Open Assumptions

- **Existing Inspector tests:** Any existing `inspector` test that clicks `"Apply body"` will be updated in Task 5 to assert instant live apply on pill/switch click and slider release.
- **Persistence of `default_hitsound_mode`:** Persisted in `Preferences` (like `protect_hitnormals` and `volume_lane_line_mode`), while session restore of prior drum kit and prior Per-note/Line mode is in-memory for the active session.
- **No-object moments in Default mode:** In normal (non-HS) difficulties, osu!stable only plays hitsounds on real hit objects (`Circle`, `SliderNode`, `SpinnerEnd`). Default mode continues to follow existing snap/object-placement rules (`NoObject` moments are still flagged by `compile.rs:87` as before).
