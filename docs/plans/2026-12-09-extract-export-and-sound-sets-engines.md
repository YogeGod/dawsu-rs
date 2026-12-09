# Plan: Extract Export Diff/Verification, Offline Mixdown, and Sound-Set Engines

**Date:** 2026-12-09
**Status:** Revised after independent `/plan-review` (0 Critical, 5 Major, 2 Minor findings verified and mitigated) — approved for chained execution.
**Target crates:** `crates/dawsu-hitsounding`, `crates/dawsu-export`, `crates/dawsu-sound-sets`, `crates/dawsu-application` (plus `Cargo.lock` for workspace dependency edges).
**Worktree:** Isolated worktree `E:/dawsu-worktrees/extract-export-sound-sets` on branch `refactor/extract-export-sound-sets` off `main` (`b2cf0bf`), using worktree-local `CARGO_TARGET_DIR`.

---

## 1. Goal and non-goals

### Goal
Move three self-contained domain/engine subsystems out of `dawsu-application` into their owning Layer 4 crates (`dawsu-export` and `dawsu-sound-sets`), preserving 100% existing runtime, serialization, and byte-level audio output while shrinking `LEGACY_MAX_NON_TEST_LOC` in [architecture.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L21-L56):

1. **Shared canonical sample-naming & played-sample helpers** (`lib.rs` / `project.rs` / `export_settings.rs` / `pending.rs` / `editor-composer` -> `dawsu-hitsounding::{rules, sound_sets}`): place one canonical `lane_name`, `project_lane_key`, `lane_identity`, `slot_name`, `object_samples`, `played_beatmap_files`, and `MOMENT_HITNORMAL` in Layer 3 so `dawsu-export`, `dawsu-sound-sets`, `dawsu-editor-composer`, and `dawsu-application` share one implementation with zero drift or duplication.
2. **Remaining sound-set domain engine** (`sound_sets.rs` -> `dawsu-sound-sets::{library, links, placement, save}`): extract library lookup/prompt logic (with lazy `RecordFile` loading to protect the 60 Hz UI thread), `build_links` / `restore_links` / version-acceptance updates, D6b hitnormal collection & snapshot/rerender planning (preserving disk-race safety and skipping unnecessary 64 MB audio hashing), and selection validation/preparation (deleting the 51-line copy-paste duplicate between `save_sound_set_from_selection` and `prepare_save_sound_set_from_selection`).
3. **`.osu` diff & read-back verification engine** (`output.rs` -> `dawsu-export::{osu_diff, verify}`): extract the section-scoped Patience+Myers `.osu` line-diff engine, verification report types, `PlannedFile`, structural baseline checks, and 4-part read-back verifier.
4. **Offline mixdown, WAV/OGG encoding & index allocation engine** (`mixes.rs` -> `dawsu-export::{mixdown, mix_index}`): extract `MixFormat`, offline `Mixer` rendering, 16-bit PCM / 32-bit float WAV and Vorbis dispatch (with hardened public-API guards), clip loading, layer/role/tick offline mixdown, peak-measuring role merge rendering, and schema-stable `IndexedMixes` + name-reservation helpers.
5. **Shrink `LEGACY_MAX_NON_TEST_LOC`**: graduate `sound_sets.rs` completely off the legacy list (`~555` non-test LOC) and lower baselines for `output.rs` (`2076 -> ~1040`) and `mixes.rs` (`1488 -> ~940`), while keeping every new/updated file in `dawsu-export`, `dawsu-sound-sets`, and `dawsu-hitsounding` at `<= 600` non-test LOC (well below the 800-LOC hard cap).

### Non-goals
- Changing any exported `.osu`, `.wav`, `.ogg`, `.dawsuset`, snapshot record, or project-link JSON bytes or schema.
- Changing any public API consumed by `apps/native` (`dawsu_application::output::*`, `dawsu_application::MixFormat`, `dawsu_application::sound_sets::*`, `dawsu_application::lane_name`, `dawsu_application::lane_layout_key` stay re-exported with identical signatures, without widening `dawsu_application::output` with internal verification types).
- Moving `dawsu-application` orchestration glue (`WritePlan`, Generate/Copy/Export orchestration, `StagedMix`, `default_copies`, `Pending`, `Ledger`, transactional `mixes::publish`, `Application` undo/state/view-revision glue) out of `dawsu-application`.
- Refactoring unrelated WAV encoders (`bounce_plan::encode_wav16_stereo` uses `* 32767.0` vs `mixes::encode_wav16`'s `* 32768.0`; `sample_checks::encode_pcm16_wav` lives alongside RC analysis and is not on `LEGACY_MAX_NON_TEST_LOC`).
- Adding any new third-party dependencies or changing `dawsu-foundation` (remains stdlib-only).

---

## 2. Current state & worktree baseline

Inspected directly in `f:/GitHub/dawsu-rs` (all target files identical between `main` `b2cf0bf` and `feat/ux-polish-wave-1`):

- **Dirty main checkout isolation:** `F:/GitHub/dawsu-rs` is currently on `feat/ux-polish-wave-1` with active `dawsu-audio` split edits and a modified `architecture.rs`. All implementation runs in a fresh isolated worktree off `main` (`b2cf0bf`) with worktree-local `CARGO_TARGET_DIR` (preventing cross-worktree stale binaries and sibling collisions).
- **Legacy LOC ratchets ([architecture.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L16-L56)):**
  - Hard cap for non-legacy files: `MAX_NON_TEST_LOC = 800` (+25 hotfix margin for legacy entries).
  - `crates/dawsu-application/src/output.rs`: baseline **2076** (`2084` actual non-test LOC).
  - `crates/dawsu-application/src/mixes.rs`: baseline **1488** (`1495` actual non-test LOC).
  - `crates/dawsu-application/src/sound_sets.rs`: baseline **1089** (`1089` actual non-test LOC).
- **Layer 4 crate boundaries ([architecture.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-application/tests/architecture.rs#L88-L148)):**
  - [dawsu-export/Cargo.toml](file:///f:/GitHub/dawsu-rs/crates/dawsu-export/Cargo.toml#L9-L13) currently depends on `dawsu-foundation`, `dawsu-osu-format`, `serde`, `vorbis_rs` (enforced as a sorted slice in [dawsu-export/tests/architecture.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-export/tests/architecture.rs#L3-L6)). Sibling Layer 4 crates already depend on `dawsu-hitsounding` (`dawsu-sound-sets`) and `dawsu-audio` (`dawsu-media-pool`, `dawsu-sample-analysis`); adding both to `dawsu-export` introduces zero cycles and zero external dependencies.
  - [dawsu-sound-sets/Cargo.toml](file:///f:/GitHub/dawsu-rs/crates/dawsu-sound-sets/Cargo.toml#L7-L12) already depends on `dawsu-foundation`, `dawsu-osu-format`, `dawsu-hitsounding`, `serde`, `serde_json` — **zero manifest changes needed**.
- **Shared Layer 3 naming collision & duplication resolved up front:**
  - [dawsu-hitsounding/src/drums.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-hitsounding/src/drums.rs#L261-L269) already defines `pub fn lane_key(&Lane)` (legacy C# `BeatmapFile|` format), which is distinct from [project.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-application/src/project.rs#L278-L300)'s project/link format (`File|`, `Standard|`, `Skin|`). Naming the Layer 3 helper `dawsu_hitsounding::rules::project_lane_key(&SampleIdentity)` prevents schema confusion.
  - [pending.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-application/src/pending.rs#L240-L270) traverses `rules::answer` to extract all object/slider samples (`samples`, `played_names`). Moving `object_samples` and `played_beatmap_files` into `dawsu-hitsounding::rules` lets both `pending.rs` and `dawsu-export::verify` share one traversal.
  - [dawsu-editor-composer/src/sound_sets.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-editor-composer/src/sound_sets.rs#L8) defines `MOMENT_HITNORMAL = "moment-hitnormal"`, also hardcoded in [sound_sets.rs](file:///f:/GitHub/dawsu-rs/crates/dawsu-application/src/sound_sets.rs#L199); moving it to `dawsu-hitsounding::sound_sets` gives all layers one constant.

---

## 3. Design

### Architecture and dependency flow

```mermaid
flowchart TD
    subgraph L1_L2["Layers 1–2 · Foundation & osu! Format"]
        F["dawsu-foundation\n(stdlib only)"]
        OF["dawsu-osu-format"]
    end

    subgraph L3["Layer 3 · Domain"]
        HS["dawsu-hitsounding\n+ rules::{lane_name, project_lane_key, lane_identity, slot_name, object_samples, played_beatmap_files}\n+ sound_sets::MOMENT_HITNORMAL"]
    end

    subgraph L4["Layer 4 · Engines"]
        AUD["dawsu-audio\n(Mixer, AudioClip, decode)"]
        EXP["dawsu-export\n- vorbis.rs, hitsound_only.rs (existing)\n+ osu_diff.rs (~540 LOC)\n+ verify.rs (~560 LOC)\n+ mixdown.rs (~400 LOC)\n+ mix_index.rs (~280 LOC)"]
        SS["dawsu-sound-sets\n- snapshot.rs (existing)\n+ library.rs (~515 LOC: prompts, lookup, view)\n+ links.rs (~270 LOC: build/restore/accept)\n+ save.rs (~165 LOC: validate/prepare)\n+ placement.rs (~290 LOC: D6b hitnormals, snapshot & rerender)"]
    end

    subgraph L6["Layer 6 · Use Cases (dawsu-application)"]
        OUT["output.rs (~1040 LOC)\nWritePlan, Generate/Copy/Export orchestration\n+ re-exports osu_diff & verify public types"]
        MIX["mixes.rs (~940 LOC)\nStagedMix, MixFiles::prepare_*, publish/rollback\n+ delegates rendering & indexing to dawsu-export"]
        SSAPP["sound_sets.rs (~555 LOC, off legacy list)\nApplication state, undo, pending, audio decode\n+ delegates domain engine to dawsu-sound-sets"]
    end

    OF --> F
    HS --> F & OF
    AUD --> F
    EXP --> F & OF & HS & AUD
    SS --> F & OF & HS
    OUT --> EXP & MIX
    MIX --> EXP
    SSAPP --> SS
```

### Module boundaries, seams, and review mitigations

1. **`dawsu-hitsounding` (Layer 3):**
   - `crates/dawsu-hitsounding/src/rules.rs` (`~535` non-test LOC):
     - Expose `pub fn set_word`, `pub fn sound_word`, `pub fn slot_name(SampleSet, Hitsound) -> &'static str`, `pub fn lane_name(&SampleIdentity) -> String`, `pub fn project_lane_key(&SampleIdentity) -> String` (distinctly named from `drums::lane_key(&Lane)`), `pub fn lane_identity(&str) -> Option<SampleIdentity>` (preserving `Skin|`, `BeatmapFile|`, `File|`, `Standard|` + `check_map_path`), `pub fn object_samples(&OsuFile, &[String]) -> Vec<Sample>`, and `pub fn played_beatmap_files(&OsuFile, &[String]) -> BTreeSet<String>`.
   - `crates/dawsu-hitsounding/src/sound_sets.rs`: define `pub const MOMENT_HITNORMAL: &str = "moment-hitnormal";`, re-exported by `dawsu-editor-composer` and `dawsu-sound-sets`.
   - `dawsu-application`'s `lib::lane_name`, `project::lane_key`, `project::lane_identity`, `export_settings::slot_name`, and `pending::{samples, played_names}` become 1-line delegates.

2. **`dawsu-sound-sets` (Layer 4 — zero `Cargo.toml` changes):**
   - `library.rs` (`~515` non-test LOC): add `resolve_library_set_path`, `read_library_version`, `build_placement_view`, `PromptCheck { StillReading, Ready(Vec<SetUpdatePrompt>) }`, and `compute_update_prompts(library, hits, accepted, load_entries: impl FnOnce() -> Vec<SnapshotEntry>) -> PromptCheck`. `load_entries` is invoked lazily **only** after `StillReading` passes and at least one `InLibrary::Found` set has an unaccepted newer digest — preventing 60 Hz UI-thread disk I/O during `Application::poll()`.
   - `links.rs` (`~270` non-test LOC): add `RestoredLinks { pub placements: Option<Vec<SoundSetPlacement>>, pub kept: Vec<PlacementRecord>, pub warning: Option<String> }` (`placements: None` on digest mismatch so `dawsu-application` skips `update_external`, preserving `sound_sets.rs:1017-1023, 1084`), `build_links` (using `project_lane_key`), `restore_links` (using `lane_identity`), `Links::accept_version`, `accept_placement_records`, `placed_set_ids`, and `validate_placement_gain`.
   - `placement.rs` (new, `~290` non-test LOC): add `HitnormalAsset`, `MovedHitnormal`, `HitnormalRule` (mapped 1-to-1 to `SetHitnormal` in `dawsu-application`), `PlannedPlacementSnapshot`, `PlannedUpdateSnapshot`, `find_unplaced_hitnormal` (taking `resolve_sample: impl Fn(&Lane) -> Result<PathBuf, String>`), `collect_moved_hitnormals` (taking `resolve_file: impl Fn(&str) -> Result<PathBuf, String>`), `member_hits`, `placement_member_hits`, `plan_placement_snapshot`, `plan_update_snapshot`, `plan_rerender_updates`, and `format_kept_hitnormals_note`.
     - **D6b race & hashing safety:** Both snapshot planners take `previous: &mut Option<SoundSet>` and gate the inner `previous = None` retry strictly on `snapshot.files.is_empty() && previous.is_some()`. When `!snapshot.files.is_empty()` and `existing(&name)` sees a concurrent disk file at `at == index`, `plan_update_snapshot` records the write so the outer `root.join(name).exists()` + `attempt == 1` loop re-reads fresh `files`/`used` instead of splitting the set and moved hitnormal across mismatched indices. `entry: Option<SnapshotEntry>` is constructed only when `!writes.is_empty() && build_entry`, avoiding up to 64 MB of SHA-256 hashing on reused snapshots or `reset_sound_set_placement`.
   - `save.rs` (`~165` non-test LOC): add `SelectionValidation`, `validate_save_selection(hits: &Hitsounds, selected: &[(MomentId, SampleIdentity)], name: &str) -> Result<SelectionValidation, SaveSetError>` (zero Layer 5 `HitKey` dependency; preserves `(moment.0, lane)` deterministic sort and bounds-checks `hits.moments().get(id.0)`), and `prepare_save_sound_set_items` (taking `resolve_sample: impl Fn(&Lane) -> Result<PathBuf, String>`). Deduplicate `save_sound_set_from_selection` in `dawsu-application/src/sound_sets.rs` to call `prepare_save_sound_set_from_selection` -> `execute_save_sound_set` -> `apply_save_sound_set_success`.

3. **`dawsu-export` `.osu` diff & verification (Layer 4):**
   - `osu_diff.rs` (`~540` non-test LOC): move `output.rs:15-552` and its 7 unit tests verbatim.
   - `verify.rs` (`~560` non-test LOC): move `VerificationCheckItem`, `FileVerificationReport`, `ExportFileVerificationEntry`, `ExportVerificationSummary`, `VerifyExpectation`, `PlannedFile` (internal fields private; expose `pub fn new`, `pub fn is_generated_base`, `pub fn expected_hitsounds`, `pub fn set_verify_hitsounds`, `pub fn diff_summary`, `pub fn replace_file`, `pub fn verification`), `warning_counts_from_slice`, `validate_staged_samples`, `VerificationInput<'a>`, `verify_single_planned_file`, `verify_planned_files` (pre-warming `diff_summary()` on every file), and `verify_planned_files_pre_write` (preserving exact 3-stage fail-fast order: on-disk `expected` check -> cached failed `verification` check -> lazy `build_input` + fresh `verify_single_planned_file`). Uses `dawsu_hitsounding::rules::played_beatmap_files`.
   - `dawsu-application/src/output.rs`: re-export only existing public symbols (`pub use dawsu_export::osu_diff::*;`, `pub use dawsu_export::verify::{ExportFileVerificationEntry, ExportVerificationSummary, FileVerificationReport, PlannedFile, VerificationCheckItem};`, and `pub(crate) use dawsu_export::verify::VerifyExpectation;`). Build `check_samples` closure preserving `staged_res -> written_res -> index_res` precedence and `include_mix_indexes` (`true` preview / `false` pre-write).

4. **`dawsu-export` offline mixdown & index allocation (Layer 4):**
   - `mixdown.rs` (`~400` non-test LOC): move `MIX_SAMPLE_RATE`, `MIX_CHANNELS`, `MIX_PREFIX`, `MixFormat`, `RenderedMix`, `RoleOutput`, `RenderedRoleWaves`, `mix`, `encode_wav16`, `encode_wav32f`, `encode_format`, `render`, `render_format`, `render_with_auto_fix`, `decode_staged_clip`, `is_synthetic_silent_normal`, `load_clip`, `render_layers`, `render_roles`, `render_role_merge`, `render_tick_sample`, and `role_waves_digest`.
     - **Hardened public-API invariants (byte-identical for all valid finite inputs, preserving golden hash `ae70034a...`):**
       - `mix`: return `Err(...)` if `cue.clip.channels == 0 || cue.clip.sample_rate == 0` (no divide-by-zero panic).
       - `encode_wav16`: check `samples.len().checked_mul(2).and_then(|s| u32::try_from(s).ok()).filter(|&s| s <= u32::MAX - 36)` (no `36 + data_size` overflow panic); sanitize `!v.is_finite()` to `0.0` before `(v * 32768.0).round() as i16`.
       - `encode_wav32f`: sanitize `!v.is_finite()` to `0.0` before `to_le_bytes()`.
       - `render_tick_sample`: ignore `passthrough` whenever `auto_fix.is_some()`.
   - `mix_index.rs` (`~280` non-test LOC): move `IndexedMixes` (clamping `next: start_index.max(2)`, exposing `from_expected_file`, `reserve_index`, `extend_reuse`, `allocate_export`, `allocate`, `allocate_roles`, `reserve_unclaimed`, `reserve`, `into_schema`), `reusable_export_index`, `hitnormal_indexes_in`, `indexed_name`, `has_contents` (`check_map_path` + canonical root containment), `name_is_reserved`, `reserve_name`, `mix_place`, pure infallible `timing_set(file, listing, sections, place) -> SampleSet`, and `replace_moment_with_volume`.
   - `dawsu-application/src/mixes.rs`: preserve `pub use dawsu_export::MixFormat;`, `pub(super) use dawsu_export::mixdown::MIX_PREFIX as PREFIX;`, `pub(crate) use dawsu_export::mix_index::{mix_place, name_is_reserved, replace_moment_with_volume};`, and `pub(super) use dawsu_export::mixdown::render_format;`.

### Expected non-test LOC impact

| File | Current non-test LOC | Current legacy baseline | Target non-test LOC | `LEGACY_MAX_NON_TEST_LOC` change |
| --- | ---: | ---: | ---: | --- |
| `crates/dawsu-application/src/sound_sets.rs` | 1089 | 1089 | ~555 | **Removed** (now `<= 800` cap) |
| `crates/dawsu-application/src/output.rs` | 2084 | 2076 | ~1040 | **Shrunk** (`2076 -> ~1040`, -50%) |
| `crates/dawsu-application/src/mixes.rs` | 1495 | 1488 | ~940 | **Shrunk** (`1488 -> ~940`, -37%) |
| New/updated `dawsu-export` & `dawsu-sound-sets` files | — | — | 165–560 each | All `<= 600` target (hard cap 800) |

---

## 4. Tasks

Execute in order inside the isolated worktree `E:/dawsu-worktrees/extract-export-sound-sets` (with worktree-local `CARGO_TARGET_DIR`). Run `cargo test -p dawsu-application --test architecture` after every task.

### Task 0 — Create clean isolated worktree off `main`
- **Action:** `git worktree add E:/dawsu-worktrees/extract-export-sound-sets -b refactor/extract-export-sound-sets main`, run `tools/setup-worktree.ps1` inside the worktree, and set worktree-local `CARGO_TARGET_DIR` for all Cargo invocations.
- **Verification:** `git status --short` clean on `refactor/extract-export-sound-sets` at `b2cf0bf`.

### Task 1 — Centralize canonical naming & played-sample helpers in `dawsu-hitsounding`
- **Files:** `crates/dawsu-hitsounding/src/{rules.rs, sound_sets.rs}`, `crates/dawsu-editor-composer/src/sound_sets.rs`, `crates/dawsu-application/src/{lib.rs, project.rs, export_settings.rs, pending.rs}`.
- **Acceptance criteria:**
  1. `rules.rs <= 600` non-test LOC; unit tests cover `lane_name`, `project_lane_key`, `lane_identity` (all 4 prefixes + path-traversal rejection), `slot_name`, and `played_beatmap_files`.
  2. `dawsu-hitsounding::drums::lane_key` stays untouched; zero callers in `dawsu-application` or `apps/native` break.
- **Verification:** `cargo test -p dawsu-hitsounding -- rules` + `cargo test -p dawsu-editor-composer` + `cargo test -p dawsu-application -- project export_settings pending` + `cargo test -p dawsu-application --test architecture`.

### Task 2 — Extract remaining sound-set domain engine into `dawsu-sound-sets` & graduate `sound_sets.rs`
- **Files:** `crates/dawsu-sound-sets/src/{library.rs, links.rs, save.rs, lib.rs}`, new `crates/dawsu-sound-sets/src/placement.rs`, `crates/dawsu-application/src/sound_sets.rs`, `crates/dawsu-application/tests/architecture.rs`.
- **Acceptance criteria:**
  1. Zero `dawsu-sound-sets/Cargo.toml` changes; `dawsu-sound-sets/tests/architecture.rs` passes unchanged.
  2. Every file in `crates/dawsu-sound-sets/src/` and `crates/dawsu-application/src/sound_sets.rs` is `<= 600` non-test LOC; `sound_sets.rs` removed from `LEGACY_MAX_NON_TEST_LOC`.
  3. Unit tests cover lazy `load_entries` in `compute_update_prompts` (0 calls while `StillReading`), D6b reuse clash vs non-reused disk race, `entry == None` on reused snapshots, `validate_save_selection` deterministic ordering & out-of-bounds `MomentId` safety, and link build/restore (including `placements: None` on digest mismatch).
- **Verification:** `cargo test -p dawsu-sound-sets` + `cargo test -p dawsu-application -- sound_sets async_jobs` + `cargo test -p dawsu-application --test architecture`.

### Task 3 — Wire `dawsu-export` workspace deps & extract `.osu` diff + verification (`output.rs`)
- **Files:** `crates/dawsu-export/Cargo.toml`, `Cargo.lock` (workspace edges only), `crates/dawsu-export/tests/architecture.rs`, `crates/dawsu-application/tests/architecture.rs`, `crates/dawsu-export/src/lib.rs`, new `crates/dawsu-export/src/{osu_diff.rs, verify.rs}`, `crates/dawsu-application/src/output.rs`.
- **Acceptance criteria:**
  1. `Cargo.lock` adds zero external crates; `cargo check --workspace --locked` succeeds.
  2. `osu_diff.rs` and `verify.rs` are each `<= 600` non-test LOC; `output.rs` drops by `>= 1,000` non-test LOC and its `LEGACY_MAX_NON_TEST_LOC` baseline is lowered to its exact new count.
  3. `dawsu_application::output` public surface is unchanged (no internal verification types leaked); unit tests cover parse/structure/hitsounds/samples pass & failure paths + `verify_planned_files_pre_write` 3-stage fail-fast order; zero `apps/native` edits.
- **Verification:** `cargo test -p dawsu-export` + `cargo test -p dawsu-application -- output export verdict default_copies volume_write` + `cargo test -p dawsu-application --test architecture`.

### Task 4 — Extract offline mixdown/WAV renderer & index allocator (`mixes.rs`) into `dawsu-export`
- **Files:** new `crates/dawsu-export/src/{mixdown.rs, mix_index.rs}`, `crates/dawsu-export/src/lib.rs`, `crates/dawsu-application/src/mixes.rs`, `crates/dawsu-application/tests/architecture.rs`.
- **Acceptance criteria:**
  1. `mixdown.rs` and `mix_index.rs` are each `<= 600` non-test LOC; `mixes.rs` drops by `>= 500` non-test LOC and its `LEGACY_MAX_NON_TEST_LOC` baseline is lowered to its exact new count.
  2. Pinned golden hash `ae70034a7ff92768e11f6d919b3b82b817a5e1c9f80f4344bb2101600d001a37` passes verbatim.
  3. Unit tests cover zero channels/rate, non-finite sanitization, `encode_wav16` size overflow guard, `start_index < 2` clamping, `auto_fix` suppressing `passthrough`, `has_contents` traversal rejection, WAV32f/Ogg determinism, 44.1 kHz mono decode, and `IndexedMixes` schema stability.
- **Verification:** `cargo test -p dawsu-export` + `cargo test -p dawsu-application -- mixes export_settings slider_export sample_checks document` + `cargo test -p dawsu-application --test architecture`.

### Task 5 — Refresh crate `AGENTS.md` docs & run full workspace verification gate
- **Files:** `crates/{dawsu-export, dawsu-sound-sets, dawsu-application}/AGENTS.md`.
- **Acceptance criteria:**
  1. All crate `AGENTS.md` files match actual code boundaries and `tests/architecture.rs` rules.
  2. Full workspace verification gate passes with zero warnings or test failures.
- **Verification:** `node tools/verify-handoff.mjs --auto` (Clippy `-D warnings` + `cargo test --workspace --locked` + `cargo build -p dawsu-native --locked`).

---

## 5. Risks and mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| **Golden WAV16 / OGG byte drift in `mixdown.rs`** | Breaks mix reuse on disk and fails `export_pair_samples_output_is_unchanged` (`ae70034a…`). | Keep exact `mix` + `encode_wav16` (`* 32768.0`) + `encode_wav32f` + `encode_mix_ogg` math (sanitizing only `!is_finite()`); do not touch `bounce_plan::encode_wav16_stereo` (`* 32767.0`). |
| **D6b update snapshot disk race or 64 MB UI-thread hashing** | Concurrent file splits set/hitnormal indices or UI hitches on reuse/reset. | Gate inner `previous = None` retry strictly on `snapshot.files.is_empty() && previous.is_some()`; pass `build_entry` so `SnapshotEntry` hashes audio only when `!writes.is_empty() && write`. |
| **60 Hz UI-thread disk I/O in `compute_update_prompts`** | Reading 16 MB snapshot JSON every frame during library scan blocks `egui`. | Pass lazy `load_entries: impl FnOnce() -> Vec<SnapshotEntry>` invoked only after `StillReading` passes and an unaccepted newer digest is found. |
| **Check 4 (`samples`) preview vs pre-write verification drift** | False write refusal or missed tampered sample. | Preserve 3-stage fail-fast order in `verify_planned_files_pre_write`, `staged_res -> written_res -> index_res` precedence, and `include_mix_indexes` (`true` preview / `false` pre-write). |
| **Dirty main checkout collision (`feat/ux-polish-wave-1`)** | Conflicts with active `dawsu-audio` split and `architecture.rs` edits. | Execute entirely in isolated worktree `E:/dawsu-worktrees/extract-export-sound-sets` off `main` (`b2cf0bf`) with worktree-local `CARGO_TARGET_DIR`. |
| **`--locked` gate failure after editing `dawsu-export/Cargo.toml`** | `verify-handoff.mjs --auto` fails if `Cargo.lock` is stale. | Refresh `Cargo.lock` in Task 3 and confirm `git diff Cargo.lock` contains only `dawsu-export` workspace edges (zero new external crates). |

---

## 6. Open assumptions & remaining risks

1. **Layer 4 `dawsu-export` dependency expansion:** Adding workspace-internal `dawsu-audio` and `dawsu-hitsounding` to `dawsu-export` mirrors sibling Layer 4 crates (`dawsu-media-pool`, `dawsu-sample-analysis`, `dawsu-sound-sets`) with zero cycles or external dependencies, and updates both `dawsu-export/tests/architecture.rs` and `dawsu-application/tests/architecture.rs`.
2. **Standalone `dawsu-export` compile time:** Depending on `dawsu-audio` means `cargo test -p dawsu-export` builds audio dependencies (already built in workspace builds, slightly heavier for isolated crate builds).
3. **Rebase coordination:** When merging `refactor/extract-export-sound-sets` and `feat/ux-polish-wave-1` / `hitsounds-rs` export-port to `main`, `architecture.rs` (`LEGACY_MAX_NON_TEST_LOC`) will have a trivial merge (disjoint lines for `dawsu-audio/src/lib.rs` vs `output.rs`/`mixes.rs`/`sound_sets.rs`), and landing this extraction first gives the `hitsounds-rs` port generous headroom on `output.rs` and `mixes.rs`.
