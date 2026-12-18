# Plan: Split `dawsu-application` God Objects & Clear Legacy Ratchets (Rev 2)

**Date:** 2026-12-18
**Baseline:** `main` at `49b3fd61`
**Status:** Revised after independent `/plan-review` on Gemini 4 Neon (`xhigh`) — **all 4 Critical, 5 Major, and 4 Minor findings folded in**. Waiting for final owner approval before implementation begins (**no code edited**).
**Scope size:** Architectural (cross-crate across `crates/dawsu-application`, `crates/dawsu-export`, new Layer 4 crate `crates/dawsu-vst3`, and 8 call sites in `apps/native`).
**Decisions referenced:** [DECISIONS.md](file:///E:/Obsidian/Workspace/dawsu-rewrite/DECISIONS.md#L237-L238) (2026-12-11 "Crate split for build speed"), [2026-12-09-extract-export-and-sound-sets-engines.md](file:///E:/GitHub/dawsu-rs/docs/plans/2026-12-09-extract-export-and-sound-sets-engines.md) (PR #267 blueprint), owner popup decision 2026-12-18 (keep full Wave 1 9-sub-struct field grouping on quiet `main`).

---

## 1. Goal and non-goals

### Goal
Turn `crates/dawsu-application` back into a thin Layer 6 orchestrator, eliminate its raw `pub` fields, God-sized files, and legacy ratchets across **three independently mergeable waves**, and isolate the VST3/Mixer-FX engine in Layer 4 `crates/dawsu-vst3` for standalone VST3 edit/test iteration — while preserving 100% of existing runtime behavior, serialization formats, and byte-level audio/beatmap output:

1. **Encapsulate `Application` and break up its 145-field flat struct (Wave 1):** Retire all 8 remaining legacy raw `pub` fields on `Application` (emptying `legacy_pub_fields` in [architecture.rs:197](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L197)), group all 145 fields (including `#[cfg(test)]` fields) into **9** cohesive owned sub-structs, extract `lib.rs` constructors/accessors so [lib.rs](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/lib.rs) drops to `<= 600` non-test LOC, and graduate `lib.rs` off `LEGACY_MAX_NON_TEST_LOC`.
2. **Extract `crates/dawsu-vst3` and graduate `keysound_session`, `export`, `output`, `mixes` (Wave 2):** Move `Vst3Manager`, `pick`, `warnings` (instance-owned `Arc<PluginWarningQueue>`), `BounceCancelToken`, and `MixerFxManager` + its pure state machine / SHM effect processors into a new Layer 4 crate `crates/dawsu-vst3`; split `keysound_session.rs` cleanly into `<= 550` LOC submodules; move genuinely pure export option/status DTOs into `crates/dawsu-export` and split `export.rs`, `output.rs`, and `mixes.rs` into `<= 600` LOC submodules.
   - **Honest build-speed scope:** Extracting `dawsu-vst3` (~3.5% of `dawsu-application`'s 107.5k lines) isolates `cargo test -p dawsu-vst3` from rebuilding `dawsu-application` and speeds up body-only edits inside `dawsu-vst3` under `cargo check -p dawsu-native`. It does **not** materially speed up edits in the remaining ~96.5% of `dawsu-application`; broader crate splits (`export`/`base_layer`/`mapset_overview`/`apps/native`) remain separate follow-up work.
3. **Drive every `dawsu-application` ratchet to zero (Wave 3):** Tighten `architecture.rs` so stale `<= 800` legacy baselines fail automatically (removing all 9 already-compliant workspace entries), split the remaining 5 >800-LOC `dawsu-application` files into `<= 600` LOC submodules, and split `project_workflow_a.rs` + `project_workflow_b.rs` into `<= 900` LOC test files (emptying `LEGACY_MAX_TEST_FILE_LOC`).

### Non-goals
- **No `apps/native` crate split in this pass:** Splitting `apps/native` (110k lines, 8 legacy files) is deferred to a separate follow-up plan.
- **No behavior, schema, or byte-output changes:** `.osu`, `.osb`, `.osz`, `.wav`, `.ogg`, `.dawsudrum`, `.dawsuset`, `.dawsuks`, `preferences.json`, recovery checkpoints, snapshot records, and golden export hash `c76349d440a3256039efcdc41b84f5a563e75652407a76aa99cd45660a297e99` ([export_settings.rs:290](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/export_settings.rs#L290)) remain unchanged.
- **No `CommandCatalog<Application>` or `ViewStateToken` redesign.**
- **No new third-party dependencies:** Zero new external crates in `Cargo.toml` / `Cargo.lock`; `dawsu-foundation` stays stdlib-only.

---

## 2. Current state (verified on `main` `49b3fd61`)

### Workspace footprint
- `crates/dawsu-application/src/`: **228 `.rs` files**, **107,552 total lines** (including tests); `impl Application` spans **80 files** (~1,108 `pub`/`pub(crate)` methods).
- `apps/native/src/`: **293 `.rs` files**, **110,196 total lines**.
- All `crates/`: **533 `.rs` files**, **203,728 total lines**.

### `Application` struct ([lib.rs:379-550](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/lib.rs#L379-L550))
- **145 total fields** (8 raw `pub`, 41 `pub(crate)`, 96 private), referenced at ~6,415 `self.<field>` / `app.<field>` sites across 146 files in `crates/dawsu-application/src/`, plus one struct-update literal at [vst3/plugin_warnings.rs:226](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/vst3/plugin_warnings.rs#L226).
- The 8 legacy raw `pub` fields in [architecture.rs:197](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L197) (`waveform`, `keymap`, `midi_recorder`, `keysounds`, `keysound_history`, `bounce_cancel`, `vst3`, `mixer_fx`) have exactly **8** external direct-field call sites across `apps/` and integration tests (3 production, 5 test):
  1. [apps/native/src/bounce.rs:144](file:///E:/GitHub/dawsu-rs/apps/native/src/bounce.rs#L144) — `app.bounce_cancel.cancel();`
  2. [apps/native/src/bounce.rs:885](file:///E:/GitHub/dawsu-rs/apps/native/src/bounce.rs#L885) — `harness.state().app.bounce_cancel.is_cancelled()`
  3. [apps/native/src/bounce.rs:903](file:///E:/GitHub/dawsu-rs/apps/native/src/bounce.rs#L903) — `harness.state().app.bounce_cancel.is_cancelled()`
  4. [apps/native/src/debug_drawer.rs:98](file:///E:/GitHub/dawsu-rs/apps/native/src/debug_drawer.rs#L98) — `self.app.midi_recorder.armed`
  5. [apps/native/src/debug_drawer.rs:103](file:///E:/GitHub/dawsu-rs/apps/native/src/debug_drawer.rs#L103) — `self.app.midi_recorder.listener.is_connected()`
  6. [apps/native/src/drum_setup.rs:846](file:///E:/GitHub/dawsu-rs/apps/native/src/drum_setup.rs#L846) — `harness.state_mut().app.vst3 = ...`
  7. [apps/native/src/drum_setup.rs:862](file:///E:/GitHub/dawsu-rs/apps/native/src/drum_setup.rs#L862) — `harness.state().app.vst3.scanned_plugins()...`
  8. [apps/native/src/drum_setup.rs:864](file:///E:/GitHub/dawsu-rs/apps/native/src/drum_setup.rs#L864) — `harness.state().app.vst3.scanned_plugins()[0].path`

### `LEGACY_MAX_NON_TEST_LOC` entries ([architecture.rs:21-54](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L21-L54))
17 `dawsu-application` files are listed (**12** actually over 800 non-test LOC + **5** already `<= 800`), plus **4** already-compliant stale entries outside `dawsu-application`:

| File | Baseline / Actual non-test LOC | Wave |
| --- | ---: | --- |
| `crates/dawsu-application/src/keysound_session.rs` | 1,460 / ~1,197 | Wave 2 (Task 2.2) |
| `crates/dawsu-application/src/mixer_fx.rs` | 1,175 / ~1,175 | Wave 2 (Task 2.1 -> `dawsu-vst3`) |
| `crates/dawsu-application/src/lib.rs` | 1,147 / ~1,139 | Wave 1 (Task 1.2) |
| `crates/dawsu-application/src/vst3.rs` | 1,099 / ~1,099 | Wave 2 (Task 2.1 -> `dawsu-vst3`) |
| `crates/dawsu-application/src/output.rs` | 1,023 / ~1,023 | Wave 2 (Task 2.3) |
| `crates/dawsu-application/src/export.rs` | 1,009 / ~937 (+ 2,354 inline test lines) | Wave 2 (Task 2.3) |
| `crates/dawsu-application/src/mixes.rs` | 949 / ~949 | Wave 2 (Task 2.3) |
| `crates/dawsu-application/src/view.rs` | 933 / 958 | Wave 3 (Task 3.2) |
| `crates/dawsu-application/src/app_drum_vst.rs` | 886 / ~840 | Wave 3 (Task 3.2) |
| `crates/dawsu-application/src/document.rs` | 884 / 816 | Wave 3 (Task 3.2) |
| `crates/dawsu-application/src/app_editing.rs` | 880 / 818 | Wave 3 (Task 3.2) |
| `crates/dawsu-application/src/drum_view.rs` | 878 / 885 | Wave 3 (Task 3.2) |
| 5 stale `dawsu-application` files (`commands.rs` 795, `recovery.rs` 768, `drum_editing.rs` 673, `app_playback.rs` 672, `async_jobs.rs` 660) | all `<= 800` | Wave 3 (Task 3.1 — remove stale baselines) |
| 4 stale non-`dawsu-application` files (`apps/native/src/mixer.rs` ~475, `dawsu-hitsounding/src/model.rs` ~795, `dawsu-audio-instruments/src/sfz.rs` 764, `dawsu-editor/src/tools.rs` 706) | all `<= 800` | Wave 3 (Task 3.1 — remove stale baselines) |

### Oversized standalone test files ([architecture.rs:281-282](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L281-L282))
- `crates/dawsu-application/src/tests/project_workflow_a.rs` (2,480 LOC, 68 tests; includes `#[cfg(feature = "bundle-osu-defaults")]` at line 224)
- `crates/dawsu-application/src/tests/project_workflow_b.rs` (2,398 LOC, 81 tests; owns `mod publish;` in `project_workflow_b/publish.rs` with 1 test = 150 workflow tests total)

---

## 3. Design

### Architecture & dependency flow

```mermaid
flowchart TD
    subgraph L1_L2["Layers 1-2 · Foundation & osu! Format"]
        F["dawsu-foundation\n(stdlib only)"]
        OF["dawsu-osu-format"]
    end

    subgraph L3["Layer 3 · Domain"]
        HS["dawsu-hitsounding"]
        KS["dawsu-keysounding"]
    end

    subgraph L4["Layer 4 · Engines"]
        AUD["dawsu-audio"]
        INST["dawsu-audio-instruments\n(HostSession, ShmChannel, bounce)"]
        VST["dawsu-vst3 (NEW)\n• BounceCancelToken, Vst3Manager, pick\n• Arc&lt;PluginWarningQueue&gt; (no global static)\n• MixerFxManager, ShmEffectProcessor, FxSlotRuntime\n• opt-in feature: mock-host (dev-dep only)"]
        EXP["dawsu-export\n• osu_diff, verify, mixdown, mix_index (existing)\n• options.rs: ExportWriteMode, SingleSampleFormat,\n  ExportOptions, ExportChoices, PreviewOrigin, Stale"]
    end

    subgraph L6["Layer 6 · Thin Coordinator (dawsu-application)"]
        APP["Application (9 top-level sub-structs, 0 raw pub)\n• doc_session · playback · editor_view\n• save_export · recovery · keysound\n• plugins · jobs · shell"]
        GLUE["Focused &lt;= 600 LOC submodules\n• app_state, app_init, app_accessors\n• thin vst3/mixer_fx/export/keysound_session glue\n• ViewStateToken + CommandCatalog"]
    end

    subgraph L7["Layer 7 · UI"]
        UI["apps/native\n(0 direct Application field accesses)"]
    end

    OF --> F
    HS --> F & OF
    KS --> F & OF & HS
    AUD --> F
    INST --> F
    VST --> F & HS & AUD & INST
    EXP --> F & OF & HS & AUD
    APP --> KS & VST & EXP & AUD & HS & OF & F
    GLUE --> APP
    UI --> APP
```

### Key design decisions

1. **Wave 1 — 9 sub-structs on `Application` & `lib.rs <= 600` LOC:**
   - Retire the 8 external accesses in `apps/native` using:
     - `pub fn cancel_bounce(&self)`, `pub fn is_bounce_cancelled(&self) -> bool`
     - `pub fn midi_recorder_armed(&self) -> bool`, `pub fn midi_input_connected(&self) -> bool`
     - `pub fn scanned_vst3_plugins(&self) -> &[vst3::Vst3PluginInfo]`
     - `#[doc(hidden)] pub fn set_vst3_manager_for_test(&mut self, manager: vst3::Vst3Manager)` in [test_hooks.rs](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/test_hooks.rs) (calling `self.bump_view_revision()`, **never** `#[cfg(test)]`).
   - Empty `legacy_pub_fields = []` in `architecture.rs:197`.
   - Group all 145 fields into **9** `pub(crate)` sub-structs in `app_state.rs` (`<= 450` non-test LOC), giving `Application` exactly **9** top-level fields (`<= 15`):
     1. `doc_session` (`document`, `project_root`, `project`, `base_layer`, `document_generation`, `opens`, `created_difficulty`, `has_original_snapshot`, `can_undo_revert`, `restore`, `revert_requested`, `external_osu_changed`, `sample_watch`, `osu_watch`)
     2. `playback` (`audio`, `spectrum_enabled`, `samples`, `song`, `sample_file`, `playback_speed`, `waveform`, `song_wave_levels`, `waveform_revision`, `skin_only`, `preview_skin_audio`, `drum_stem*`, `monitor_stem`, `muted`, `solo`, `lane_gains`, `song_solo`, `hitsounds_solo`, `cached_version`, `cached_listen_version`, `playback_start`, `playhead_seek_revision`, `simulated_playing`, `return_position`, `last_endpoint_jump`, `listen_owner`, `media_preview`, `#[cfg(test)] started_play_count`)
     3. `editor_view` (`view_revision`, `zoom`, `zoom_steps`, `row_height`, `wave_gain`, `locator_left`, `locator_right`, `cycle`, `pending_locators`, `song_offset`, `active_lane`, `lane_selection`, `song_object_selection`, `tick_overrides`, `selection_volume_scope`, `tools`, `controller_stroke`, `key_lane_view`, `edit_dialog`, `quantize_strength`, `bookmark_step`, `editor_volume_line`, `prev_volume_line_mode`, `drum_row_groups`, `drum_move_stroke`, `sample_editor`)
     4. `save_export` (`output_review`, `output_copies`, `export`, `saves`, `pending_save_review`, `output_problems`, `output_problem_revision`, `problem_cursor`, `save_problem_review`, `sound_set_prompts`, `sound_set_check_pending`)
     5. `recovery` (`checkpoint`, `restored_recovery`, `autosave_job`, `autosave_id`, `autosaved_key`, `autosave_last`, `autosave_generation`, `autosave_error_logged`, `#[cfg(test)] autosave_write_hold`)
     6. `keysound` (`keysounds`, `keysound_history`, `keysounds_playback`, `keysound_cue_clips`, `keysound_live`, `keysound_vst`, `midi_recorder`, `tap_recording_armed`, `tap_recorded_hits`, `bounce_cancel`)
     7. `plugins` (`vst3`, `mixer_fx`, `drum_vst`, `drum_vst_loading`, `drum_vst_job`, `drum_vst_cancel`, `drum_vst_generation`, `drum_vst_state_b64`, `drum_vst_saved`, `#[cfg(test)] drum_vst_restore_hold`, `stem_separation`, `live_sync`)
     8. `jobs` (`busy`, `song_loading`, `pending_play_on_song`, `song_job`, `song_cancel`, `song_generation`, `jobs`, `sweep`, `sweep_detached`, `sweep_wait`, `sweep_after_open`, `job_progress`, `cancel`, `async_jobs`, `#[cfg(test)] song_decode_hold`)
     9. `shell` (`preferences`, `status`, `error`, `warnings`, `requests`, `pending_open`, `first_launch`, `catalogue`, `keymap`, `help_requested`, `persist_preferences`, `data_root`)
   - Extract `Application` constructors/`create()` (`lib.rs:551-796`) into `app_init.rs` and simple accessors (`lib.rs:798-1114`) into `app_accessors.rs` so `lib.rs` drops to `~300-450` non-test LOC (`<= 600`).
   - Update [vst3/plugin_warnings.rs:226](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/vst3/plugin_warnings.rs#L226) from a struct-update literal to `let mut app = Application::headless(); app.shell.status = status.into(); app`.

2. **Wave 2 — `crates/dawsu-vst3`, `keysound_session` split, & `dawsu-export` DTOs:**
   - **`crates/dawsu-vst3` (Layer 4):**
     - Production deps: `dawsu-foundation`, `dawsu-hitsounding` (for canonical `project_lane_key` / `lane_identity`), `dawsu-audio`, `dawsu-audio-instruments`, `serde`, `serde_json` — zero cycles, zero new external crates.
     - Owns: `BounceCancelToken` (re-exported by `dawsu-application::bounce_plan`), `Vst3Manager`, `Vst3ScanReport`, `Vst3Error`, drum export planner, `pick` (`ScanCacheStore`, `PickJob`, `Vst3PickFor`, `Vst3PickDone`, `Vst3Manager::{spawn_pick, pick_running, poll_pick}`), `warnings` (**instance-owned `Arc<PluginWarningQueue>`** on `Vst3Manager`, replacing global `static STORE` so parallel cross-crate tests never race), and `MixerFxManager` + `ShmEffectProcessor` + `SharedSlotProcessor` + `FxSlotRuntime` + **all pure `MixerFxManager` state-machine transitions** (add/remove/move/bypass/wet_dry/A-B/pin/editor-swap/undo/redo/restore/build_fx_graph).
     - Opt-in feature `mock-host = []` gates `TestEffectHost`, `LiveBackend::Mock`, `install_test_host`, and the test strip-insert helper for [app_playback/cue_schedule.rs:168](file:///E:/GitHub/dawsu-rs/crates/dawsu-application/src/app_playback/cue_schedule.rs#L168), enabled **only** in `dawsu-application`'s `[dev-dependencies]` (enforced by a new guardrail in `architecture.rs`; `has_test_host(&self) -> bool` always compiles, returning `false` when off).
     - `dawsu-application/src/vst3.rs` (`<= 250` LOC) keeps `assign_free_vst3_filenames` + thin `Application` pick/status forwarders; `dawsu-application/src/mixer_fx.rs` (`<= 250` LOC) keeps `Application` wiring (`ensure_fx_doc_ready`, `push_mixer_fx_graph`, `sync_audio`, `write_session`, `bump_view_revision`) + `pub use dawsu_vst3::*`.
   - **`keysound_session` split (YAGNI, zero Layer 3 violation):** Keep `KeysoundUndoHistory` (which holds `Arc<SampleInstrument>` and `track_instances`) inside `crates/dawsu-application/src/keysound_session/history.rs`; split the rest into `mod.rs`, `persistence.rs`, `dispatch_notes.rs`, `dispatch_tracks.rs`, `dispatch_export.rs` (each `<= 550` non-test LOC), keeping `generation_tests.rs` intact.
   - **`dawsu-export` pure DTOs & `export`/`output`/`mixes` splits:** Move only the genuinely pure DTOs into `crates/dawsu-export/src/options.rs` (`ExportWriteMode`, `SingleSampleFormat`, `ExportOptions`, `ExportChoices`, `PreviewOrigin`, `Stale`), re-exported in `export_manifest.rs` and `export/mod.rs`. Keep `ExportPreview` and `ExportStatus` in `dawsu-application/src/export/`. Promote cross-module `pub(super)` items/fields in `output` and `mixes` to `pub(crate)`. Keep `export.rs`'s 2,354-line `mod tests` inline in `export/mod.rs` (preserving `export/tests/transaction_tests.rs`) OR split into `<= 900` LOC test files under `export/tests/`.

3. **Wave 3 — Tighten `architecture.rs` & clear all remaining ratchets:**
   - Update `production_rs_files_respect_non_test_loc_cap_and_ratchet` to scan `production_files(&src_dir)` and delegate to `ratchet_failures(...)` so any `<= 800` legacy entry fails as stale; remove all 9 currently stale workspace entries.
   - Split the last 5 >800-LOC `dawsu-application` files (`view.rs`, `app_drum_vst.rs`, `document.rs`, `app_editing.rs`, `drum_view.rs` — moving `drum_view_{colors,defaults,rebuild}.rs` into `drum_view/` and dropping the three `#[path = ...]` attributes).
   - Split `project_workflow_a.rs` + `project_workflow_b.rs` into `<= 900` LOC files preserving `publish.rs`, `#[cfg(feature = "bundle-osu-defaults")]`, and all 150 test names verified by `-- --list` diff.

---

## 4. Tasks (in execution order)

Execute each wave in an isolated worktree off `main` (`tools/setup-worktree.ps1` + worktree-local `CARGO_TARGET_DIR`). Each wave lands with `node tools/verify-handoff.mjs --auto` and an independent Gemini 4 Neon `/ready-review`.

### Wave 1 — Encapsulate `Application` & Graduate `lib.rs`

#### Task 1.1 — Record 3-case baseline build timings & retire the 8 legacy raw `pub` fields
- **Files:** `crates/dawsu-application/src/{lib.rs, test_hooks.rs}`, `crates/dawsu-application/tests/architecture.rs`, `apps/native/src/{bounce.rs, debug_drawer.rs, drum_setup.rs}`.
- **Actions:**
  1. Record warm `kache` incremental timings on clean `main` for: (a) 1-line comment in `vst3.rs` (`cargo test -p dawsu-application --lib vst3` + `cargo check -p dawsu-native`), (b) public-API edit in `vst3.rs` (`cargo check -p dawsu-native`), (c) 1-line comment in `document.rs` (`cargo check -p dawsu-native`).
  2. Add `cancel_bounce`, `is_bounce_cancelled`, `midi_recorder_armed`, `midi_input_connected`, `scanned_vst3_plugins`, and `#[doc(hidden)] pub fn set_vst3_manager_for_test` (in `test_hooks.rs`, bumping `view_revision`).
  3. Update all 8 `apps/native` call sites, make all 8 fields `pub(crate)`, and set `legacy_pub_fields = []` in `architecture.rs:197`.
- **Acceptance criteria:** `legacy_pub_fields` is empty (`[]`); zero raw `pub` fields on `Application`; all `apps/native` tests compile and pass.
- **Verification:** `cargo test -p dawsu-application --test architecture --locked` + `cargo test -p dawsu-native -- bounce debug_drawer drum_setup --locked`.

#### Task 1.2 — Group all 145 `Application` fields into 9 sub-structs & graduate `lib.rs` (`<= 600` LOC)
- **Files:** new `crates/dawsu-application/src/{app_state.rs, app_init.rs, app_accessors.rs}`, `crates/dawsu-application/src/lib.rs`, mechanical field-path updates across `crates/dawsu-application/src/**/*.rs`, `crates/dawsu-application/src/vst3/plugin_warnings.rs`, `crates/dawsu-application/tests/architecture.rs`.
- **Actions:**
  1. Define the 9 `pub(crate)` sub-structs (including `shell`, `song_decode_hold`, `started_play_count`) and internal job/open types in `app_state.rs` (`<= 450` non-test LOC).
  2. Move constructors/`create()` to `app_init.rs` and simple accessors to `app_accessors.rs` so `lib.rs` drops to `<= 600` non-test LOC.
  3. Replace the struct literal at `vst3/plugin_warnings.rs:226` with `Application::headless()` + `app.shell.status = status.into()`.
  4. Add an `architecture.rs` guard asserting `Application` has `<= 15` top-level fields and remove `crates/dawsu-application/src/lib.rs` from `LEGACY_MAX_NON_TEST_LOC`.
- **Acceptance criteria:** `Application` has `9 <= 15` top-level fields and `0` raw `pub` fields; `lib.rs <= 600` non-test LOC and off `LEGACY_MAX_NON_TEST_LOC`; zero behavior changes.
- **Verification:** `node tools/verify-handoff.mjs --auto` (Wave 1 gate).

---

### Wave 2 — Extract `crates/dawsu-vst3`, Split `keysound_session`, & Graduate `export`/`output`/`mixes`

#### Task 2.1 — Create Layer 4 `crates/dawsu-vst3` & extract `Vst3Manager`, `pick`, `warnings`, `MixerFxManager`
- **Files:** `Cargo.toml`, `Cargo.lock` (workspace edges only), new `crates/dawsu-vst3/{Cargo.toml, AGENTS.md, tests/architecture.rs, src/{lib.rs, types.rs, manager.rs, pick.rs, warnings.rs, mixer_fx.rs, shm_fx.rs}}`, `crates/dawsu-application/{Cargo.toml, src/{bounce_plan.rs, vst3.rs, mixer_fx.rs, async_jobs.rs, app_playback/cue_schedule.rs, lib.rs}}`, `crates/dawsu-application/tests/architecture.rs`.
- **Actions:**
  1. Create `crates/dawsu-vst3` inheriting workspace package keys (`version`, `edition`, `rust-version`, `license`, `publish`), deps `["dawsu-foundation", "dawsu-hitsounding", "dawsu-audio", "dawsu-audio-instruments", "serde", "serde_json"]`, and opt-in feature `mock-host = []` enabled only in `dawsu-application`'s `[dev-dependencies]`.
  2. Move `BounceCancelToken`, `Vst3Manager`, types, drum-export planner, `pick`, instance-owned `Arc<PluginWarningQueue>` (`warnings.rs`), and `MixerFxManager` + pure state machine + `ShmEffectProcessor`/`SharedSlotProcessor`/`FxSlotRuntime` into `dawsu-vst3` (every file `<= 600` non-test LOC).
  3. Keep `assign_free_vst3_filenames` and thin `<= 250` LOC `Application` wiring + re-exports in `dawsu-application/src/{vst3,mixer_fx}.rs`.
  4. Register `crates/dawsu-vst3` in **all three** places in `architecture.rs` (`workspace_source_roots()`, Layer 4 boundaries, `crates/dawsu-application` deps), add the `dawsu-vst3/mock-host` production-ban guardrail, add `crates/dawsu-vst3/{AGENTS.md, tests/architecture.rs}`, and remove `vst3.rs` + `mixer_fx.rs` from `LEGACY_MAX_NON_TEST_LOC`.
- **Acceptance criteria:** Zero new external crates in `Cargo.lock`; zero `apps/native` edits; `cargo test -p dawsu-vst3 --locked` passes standalone without building `dawsu-application`; parallel tests pass under `--test-threads=8` with zero warning leakage; both files graduated off `LEGACY_MAX_NON_TEST_LOC`.
- **Verification:** `cargo test -p dawsu-vst3 --locked`, `cargo check -p dawsu-vst3 --no-default-features --locked`, `cargo test -p dawsu-application -- vst3 mixer_fx app_drum_vst sample_editor_vst vst3_remember cue_schedule -- --test-threads=8`, `cargo test -p dawsu-application --test architecture --locked`.

#### Task 2.2 — Split `keysound_session.rs` into focused submodules
- **Files:** `crates/dawsu-application/src/keysound_session/{mod.rs, history.rs, persistence.rs, dispatch_notes.rs, dispatch_tracks.rs, dispatch_export.rs}` (alongside existing `render.rs`, `staged.rs`, `generation_tests.rs`), `crates/dawsu-application/tests/architecture.rs`.
- **Actions:** Keep `KeysoundUndoHistory` in `keysound_session/history.rs`; split the rest of `keysound_session.rs` into `<= 550` non-test LOC submodules; remove `keysound_session.rs` from `LEGACY_MAX_NON_TEST_LOC`.
- **Acceptance criteria:** Zero `dawsu-keysounding/Cargo.toml` changes; every `keysound_session/*.rs` file `<= 600` non-test LOC; graduated off `LEGACY_MAX_NON_TEST_LOC`.
- **Verification:** `cargo test -p dawsu-application -- keysound --locked` + `cargo test -p dawsu-application --test architecture --locked`.

#### Task 2.3 — Extract pure export option DTOs to `dawsu-export` & graduate `export.rs`, `output.rs`, `mixes.rs`
- **Files:** `crates/dawsu-export/src/{lib.rs, options.rs}`, `crates/dawsu-application/src/export_manifest.rs`, `crates/dawsu-application/src/export/{mod.rs, slot.rs, actions.rs}`, `crates/dawsu-application/src/output/{mod.rs, plan.rs, execute.rs}`, `crates/dawsu-application/src/mixes/{mod.rs, stage.rs, publish.rs}`, `crates/dawsu-application/tests/architecture.rs`.
- **Actions:**
  1. Move `ExportWriteMode`, `SingleSampleFormat`, `ExportOptions`, `ExportChoices`, `PreviewOrigin`, `Stale` into `crates/dawsu-export/src/options.rs` (zero `dawsu-export/Cargo.toml` changes) and re-export in `export_manifest.rs` + `export/mod.rs`. Keep `ExportPreview` and `ExportStatus` in `dawsu-application/src/export/`.
  2. Split `export.rs`, `output.rs`, and `mixes.rs` into `<= 600` non-test LOC submodules, promoting cross-module `pub(super)` items to `pub(crate)`, keeping `export.rs`'s 2,354-line `mod tests` inline in `export/mod.rs` (or split `<= 900` LOC under `export/tests/`), and preserving golden hash `c76349d440a3256039efcdc41b84f5a563e75652407a76aa99cd45660a297e99`.
  3. Remove `export.rs`, `output.rs`, and `mixes.rs` from `LEGACY_MAX_NON_TEST_LOC`.
  4. Re-measure all 3 warm incremental build scenarios from Task 1.1 and record the deltas in the run log.
- **Acceptance criteria:** All three files graduated off `LEGACY_MAX_NON_TEST_LOC`; every submodule `<= 600` non-test LOC; golden hash and lazer-oracle checks pass verbatim.
- **Verification:** `node tools/verify-handoff.mjs --auto` + `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases` (Wave 2 gate).

---

### Wave 3 — Clear All Remaining `dawsu-application` Ratchets

#### Task 3.1 — Tighten `architecture.rs` stale-baseline check & drop all 9 already-compliant entries
- **Files:** `crates/dawsu-application/tests/architecture.rs`.
- **Actions:**
  1. Update `production_rs_files_respect_non_test_loc_cap_and_ratchet` to scan `production_files(&src_dir)` and delegate to `ratchet_failures(...)`.
  2. Remove all 9 currently stale entries (`app_playback.rs`, `async_jobs.rs`, `commands.rs`, `drum_editing.rs`, `recovery.rs`, `apps/native/src/mixer.rs`, `dawsu-audio-instruments/src/sfz.rs`, `dawsu-editor/src/tools.rs`, `dawsu-hitsounding/src/model.rs`).
- **Acceptance criteria:** Stale `<= 800` legacy baselines fail automatically; `architecture.rs` passes green.
- **Verification:** `cargo test -p dawsu-application --test architecture --locked`.

#### Task 3.2 — Split the final 5 >800-LOC `dawsu-application` files
- **Files:**
  - `view/{mod.rs, scene.rs, snapshots.rs}`
  - `app_drum_vst/{mod.rs, live.rs, bounce.rs}`
  - `document/{mod.rs, prepare.rs, save.rs}` (alongside `coverage.rs`, `save_report.rs`)
  - `app_editing/{mod.rs, target.rs, strokes.rs}` (alongside `pointer.rs`)
  - `drum_view/{mod.rs, kit.rs, mapping.rs, colors.rs, defaults.rs, rebuild.rs}` (moving `drum_view_{colors,defaults,rebuild}.rs` into `drum_view/` and dropping `#[path = ...]`)
  - `crates/dawsu-application/tests/architecture.rs`, `crates/dawsu-application/AGENTS.md`.
- **Acceptance criteria:** **Zero** `crates/dawsu-application/` entries remain in `LEGACY_MAX_NON_TEST_LOC`; `crates/dawsu-application/AGENTS.md` updated to match.
- **Verification:** `cargo test -p dawsu-application -- view app_drum_vst document app_editing drum_view --locked` + `cargo test -p dawsu-application --test architecture --locked`.

#### Task 3.3 — Split `project_workflow_a.rs` & `project_workflow_b.rs` and empty `LEGACY_MAX_TEST_FILE_LOC`
- **Files:** `crates/dawsu-application/src/tests/project_workflow/{mod.rs, ...}` (or `project_workflow_*.rs` + `project_workflow_helpers.rs`), `crates/dawsu-application/src/tests/mod.rs`, `crates/dawsu-application/tests/architecture.rs`.
- **Actions:**
  1. Capture baseline `cargo test -p dawsu-application -- --list` confirming all 150 `project_workflow_*` tests (68 + 81 + 1 in `publish.rs`).
  2. Split by workflow area into `<= 900` LOC files, preserving `publish.rs` and `#[cfg(feature = "bundle-osu-defaults")]`.
  3. Empty `LEGACY_MAX_TEST_FILE_LOC = &[]` in `architecture.rs:281-282`.
  4. Record the superseded 15-crate freeze and new `crates/dawsu-vst3` crate in `E:/Obsidian/Workspace/dawsu-rewrite/DECISIONS.md` (outside git).
- **Acceptance criteria:** `LEGACY_MAX_TEST_FILE_LOC` is empty (`[]`); all 150 workflow tests preserved 1-to-1; `--no-default-features` check passes.
- **Verification:** Diff `cargo test -p dawsu-application -- --list`, `cargo check --workspace --no-default-features --locked`, `node tools/verify-handoff.mjs --auto` (Wave 3 gate), and manual smoke check in built `dawsu-native` on a copied mapset (Hitsounds, Drums, Keysounds, Mixer FX / Sample Editor VST3, Save, Export, Revert).

---

## 5. Risks and mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| **146-file / 6,415-site mechanical churn in Wave 1** | Merge conflicts against any concurrent branches on `dawsu-application`. | Land Wave 1 first on a quiet `main` as one mechanical PR with zero logic changes before starting Wave 2. |
| **Cross-crate `#[cfg(test)]` mocking & parallel-test warning race (C2)** | `dawsu-application` tests fail to compile or flake under parallel threads when `Vst3Manager`/`MixerFxManager` live in `dawsu-vst3`. | Use instance-owned `Arc<PluginWarningQueue>` (no global `static STORE`) and opt-in `dawsu-vst3/mock-host` enabled only in `[dev-dependencies]` (guarded in `architecture.rs`). |
| **Golden WAV16/OGG or `.osu` byte drift in Wave 2** | Breaks mix reuse on disk or fails `lazer-oracle`. | Move only pure DTOs/engines without changing DSP or serialization; verify `c76349d4...` and run `tools/lazer-oracle` at Wave 2 gate. |
| **`--locked` gate failure or missed `architecture.rs` registration (M4)** | `dawsu-vst3` silently exempted from workspace guardrails or `--locked` fails. | Register `crates/dawsu-vst3` in all 3 places in `architecture.rs`, refresh `Cargo.lock` (workspace edges only), and run `architecture.rs` after every task. |
| **Module-split visibility / `#[path]` / inline-test cap traps (M4, M5)** | Narrowed `pub(super)`, broken `#[path]` in `drum_view`, or >1,200-LOC standalone `export/tests.rs`. | Promote cross-module `pub(super)` to `pub(crate)`, move `drum_view_*` into `drum_view/`, keep `export` tests inline or split `<= 900` LOC, and verify `--no-default-features`. |

---

## 6. Open assumptions

1. **Adding `crates/dawsu-vst3` (21st workspace crate) supersedes the Nov 14 15-crate freeze in `DECISIONS.md`:** Recorded in `DECISIONS.md` once the revised plan is approved and Wave 2 lands.
2. **Real incremental compile-time deltas are unmeasured until Task 1.1 / Task 2.3:** Because `dawsu-vst3` is ~3.5% of `dawsu-application`, general `dawsu-application` rebuild times stay roughly unchanged until larger subsystems (`export`/`base_layer`/`mapset_overview`/`apps/native`) are split in follow-up plans.
3. **Cargo feature unification with `dawsu-vst3/mock-host`:** During `cargo test --workspace`, Cargo unifies `[dev-dependencies]` features across workspace members (expected for tests), while `cargo build -p dawsu-native --locked` excludes dev-dependencies; Task 2.1 verifies both.
