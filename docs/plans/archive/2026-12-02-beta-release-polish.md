# Plan: Beta Release Polish (dawsu-native)

Status: **archived, only partly built.** The `dawsu-updater` crate and the hitsound-only export (`crates/dawsu-export/src/hitsound_only.rs`) exist. On 25 December 2026 the code had none of these names from the design: `in_game_preview`, `channel_priority`, `BaseFallback`, `set_default_samples`, `auto_install_updates`. File names and line numbers are from 2 December 2026. Older text with the task list: this file at commit edda3c21.

---

## 1. Goal and non-goals

### Goal
Deliver six beta-release polish capabilities across `dawsu-hitsounding`, `dawsu-application`, `dawsu-updater` (pre-approved extraction), and `apps/native` so mappers can trust preview audio, edit multi-difficulty mapsets cleanly, export non-destructively, and stay updated without friction:

1. **In-game-accurate preview resolution:** Preview playback resolves hitsounds the way osu!stable does (sample sets, additions inheritance, custom indices, greenline volume and leniency, slider head/body/tick lookups, forced `hitnormal`, and export compilation limits) so mappers hear export artifacts before opening osu!.
2. **Skin folder picker on the Start screen:** Mappers can point setup at their actual osu! skin folder so default hitsounds match what they hear in-game rather than only the 21 bundled fallback WAVs.
3. **Per-difficulty tabs with a fallback sound:** Each difficulty tab directly shows how base-layer hits land on its objects, supports per-difficulty overrides, and lets mappers assign a fallback sound for objects with no base-layer hit.
4. **Channel order as priority:** Simple lane and folder ordering decides conflict priority across Save, Copy, Export, Generate, and In-Game Preview instead of maintaining a separate priority list UI.
5. **Hitsound-only export mode:** Complete and harden the non-destructive export option so it writes standalone hitsound output to a separate folder without modifying any `.osu` file or sweeping any sample in the mapset.
6. **Background update + install on close:** Check GitHub Releases on startup, download and verify quietly in the background, and install silently on exit with an opt-out toggle in Preferences.

### Non-goals
- Changing osu! `.osu`/`.osb` binary or text format rules beyond pinned osu!lazer (`131fe72`) / osu!stable behavior verified by `tools/lazer-oracle`.
- Redesigning `View > Layout...` (frozen per current sprint constraints).
- Implementing `.osz` archive packing/export (separate backlog item).
- Adding macOS/Linux release pipelines or signing/notarization (Windows x64 remains the primary beta target; cross-platform code paths stay compiling and safe).
- Live VST3 FX mixer routing or simulating BASS voice-stealing inside osu!stable's audio driver (documented fidelity boundary in §5–§6).
- Multi-document simultaneous editing in `Application` (single active `Document` remains; sibling difficulties stay projected asynchronously from disk + Shared Base).

---

## 3. Design

### Cross-module data flow

```mermaid
flowchart TD
    subgraph UI["apps/native (Layer 7 · non-blocking 60 Hz UI)"]
        Start["start_skin.rs + picker.rs\n(Start screen skin picker\n+ non-blocking folder dialog)"]
        Strip["strip.rs + diff_bar.rs\n(Per-diff tabs, badges,\ninline fallback & overrides)"]
        Lanes["lane_drag.rs + lane_menu.rs\n(Drag/drop + cross-group\nchannel ordering)"]
        Transport["preview_mode.rs + transport.rs\n(DAW | osu! toggle\n+ artifact popover)"]
        ExportUI["export_hitsound_only.rs\n(Non-destructive export UI\n+ Open export folder)"]
        Closing["closing.rs + update_ui.rs + status.rs\n(Update badge, opt-out pref,\nsilent exit handoff)"]
    end

    subgraph App["crates/dawsu-application (Layer 6 · orchestrator)"]
        SkinSvc["skin_sounds.rs\n(default_samples, R12 order,\nlive Skin clip reload)"]
        Prio["channel_priority.rs\n(LaneLayout -> PriorityOrder)"]
        Proj["base_projection.rs\n(Async sibling projection\n+ BaseFallback + overrides)"]
        IGP["in_game_preview.rs\n(Debounced snapshot compile\n+ resolved clip cache)"]
        ExpMan["export_hitsound_only.rs\n(Async safe_write HS-only\n-> JobResult::HitsoundOnlyOutput)"]
    end

    subgraph Domain["crates/dawsu-hitsounding (Layer 3 · pure domain)"]
        Compile["compile.rs / copy.rs / priority.rs\n(PriorityOrder pick_set,\nAdditionsSet, indexed FallbackSound)"]
        Oracle["rules.rs + stable_preview.rs\n(osu!stable ResolvedCue\n+ artifact diagnostics)"]
    end

    subgraph Updater["crates/dawsu-updater (pre-approved crate)"]
        UpdSvc["spawned curl + cancel\n-> streaming sha2 + seek ZIP\n-> StagedUpdate(OnExitSilent)"]
    end

    Start --> SkinSvc
    SkinSvc --> IGP
    Lanes --> Prio
    Prio --> Compile
    Prio --> IGP
    Strip --> Proj
    Proj --> Compile
    Proj --> IGP
    Transport --> IGP
    IGP --> Compile
    Compile --> Oracle
    Oracle --> IGP
    ExportUI --> ExpMan
    ExpMan --> Compile
    Closing --> UpdSvc
```

### Design decisions by workstream

#### Workstream A — Skin folder picker on the Start screen
- **Single source of truth for default hitsounds (`crates/dawsu-application/src/skin_sounds.rs`):**
  - Relocate `sample_path` and `safe_child` out of `lib.rs` (net `-40` LOC), fixing extension precedence from `["wav", "ogg", "mp3"]` to `["wav", "mp3", "ogg"]` matching `rules.rs:194` (R12).
  - Add `Application::set_default_samples(&mut self, path: PathBuf)` and `scan_skin_coverage(dir: &Path) -> SkinCoverage` (filtering directory entries with `entry.file_type()` per NTFS guardrail) reporting `found / 21` standard osu! hitsound stems, falling back per missing stem to bundled `default_sounds.rs`.
  - When a document is open, `set_default_samples` runs an async background re-decode of `LaneSource::Skin` entries in `self.samples` (at most 21 small files), bumps `skin_revision` + `listen_version` + `view_revision`, and refreshes `AudioEngine` without blocking the UI thread.
  - **First-launch persistence fix:** Add `#[serde(default = "default_true")] pub key_preset_chosen: bool` to `Preferences` (`false` in `Preferences::default()`, set `true` in `choose_key_preset`; derive `first_launch` from `!key_preset_chosen`) so saving `default_samples` on the Start screen during first launch never causes the next restart to skip shortcut-preset onboarding.
  - **Live Map Preview skin sync:** Update `Skin::ready` (`apps/native/src/skin.rs`) to read `app.preferences().preview_skin` (migrating from `preview-skin.txt` once if unset) and `Skin::picker` to take `&mut Application` writing via `app.set_preview_skin`, so picking a skin folder with `skin.ini` / `hitcircle*.png` refreshes Map Preview textures immediately when the user hasn't set a separate visual skin.
- **Start screen & Preferences UI (`apps/native/src/start_skin.rs`, `apps/native/src/picker.rs`):**
  - Keep `setup_checklist` (`start.rs:71-85`) intact (`cases/start.json` stays green) and render a dedicated compact **"osu! Skin (default hitsounds)"** row on Start + `Preferences › Folders` (plus `Folder::Skin` in `folders.rs` with updated `Folder::resolve` signature). Fix the misleading `"resolve default hitsounds"` caption in `Preferences › General` (`prefs.rs:546`).
  - Discover osu! `Skins/*` once on a background thread on Start screen enter via `skin_textures::list_available_skin_entries`, paired with a channel-backed `FolderPicker` (`picker.rs`: background thread on Windows/Linux, main-thread on macOS for AppKit `NSOpenPanel`, in-flight guard against double-open, `#[cfg(test)]` hook).

#### Workstream B — In-game-accurate preview resolution (osu!stable)
- **Domain resolver (`crates/dawsu-hitsounding/src/stable_preview.rs`):**
  - Runs `rules::answer(&osu, &virtual_folder_files)` (where `virtual_folder_files` merges on-disk mapset files + staged in-memory mix filenames) and emits `StablePreview { cues: Vec<ResolvedCue>, artifacts: Vec<PreviewArtifact> }`.
  - Each `ResolvedCue` preserves `ResolvedClipKey::{BeatmapFile(String), Skin(SampleIdentity)}` directly from `rules::Plays` so standard-named staged mixes (`soft-hitclap2.wav`) never lose filename identity.
  - Compares against raw timeline `Hitsounds` to report timestamped `PreviewArtifact`s: dropped `Place::NoObject` hits outside HS mode, forced `hitnormal`, greenline volume clamps/overrides, missing custom sample -> skin fallbacks, compile problems (`LookupWindowTaken`, `BodyVolumeNeedsHead`, `NeedsSampleMix`), and `sample_checks` WAV warnings. Explicitly documents (or includes) `[Events]` storyboarded `Sample` lines.
- **Debounced pure-memory snapshot builder (`crates/dawsu-application/src/in_game_preview.rs`):**
  - Relocates `listen_export_target` out of `export.rs` (net `-65` LOC on `export.rs`) and fixes both the omitted staged filenames in `virtual_folder_files` and the `SampleIdentity::File`-only clip lookup.
  - Pure in-memory background compiler handling both normal mode (`compile` + `Placement::GreenLines` + `MixFiles::prepare_by_role`) and HS mode (`compile_hs` + `d.owned_hs_circles` + `MixFiles`), applying `ChannelPriority`, active `BaseFallback`, and `VolumeEnvelope` — with zero `.osu` disk reads or writes.
  - Reuses pre-decoded `Arc<AudioClip>`s from `self.samples` and resolves clips in order: (1) `staged_clips` by lowercased filename, (2) `self.samples` by `SampleIdentity`, (3) background on-demand decode from `mapset_root` / `default_samples` / `default_sounds` cached in the preview state (so bare-name `hitclap.wav` and unused `drum-sliderslide` fallbacks never play silence).
  - Keyed by `(document_generation, history_version, layout_version, base_revision, skin_revision)`. Debounces interactive edits by ~120 ms, holds last-ready in-game cues during rebuild (never flickering back to DAW cues), drops stale generations, and only calls `AudioEngine::load_at_speed` when resolved cues actually change — bypassing DAW-only `lane_gains`, `mixer_fx`, and unbounced Drum VST3 cues.
- **UI (`apps/native/src/preview_mode.rs`, `commands.rs`, `menus_data.rs`):**
  - Compact Transport toggle pill **`DAW` | `osu!`** + clickable amber artifact popover (click seeks playhead to timestamp).
  - Register `toggleInGamePreview` (`Ctrl+Shift+P`, verified unbound in `commands.rs`) and wire `Playback › In-Game Preview (osu!stable)` with `command: Some("toggleInGamePreview")` so `menus.rs` 10-toggle test stays green.

#### Workstream C — Channel order as priority
- **Unified priority model (`crates/dawsu-hitsounding/src/priority.rs` + `crates/dawsu-application/src/channel_priority.rs`):**
  - `PriorityOrder { lane_rank, set_rank: [SampleSet; 3] }` (`Default` preserves legacy `Soft > Drum > Normal` for pure domain callers; `dawsu-application` derives real order from `LaneLayout`: `folder_order`, `lane_order`, `plain_list`, and intra-family layer order).
  - Threaded into **all** conflict points:
    1. `compile::pick_set_with_priority` / `merge_roles_with_priority`,
    2. `MixFiles::prepare_by_role` (Save) AND `MixFiles::prepare_export` (Generate, unless explicit legacy `ExportMergeSettings v1` override rule applies),
    3. `copy.rs` `AdditionOnlyNormal::AdditionsSet` (`copy.rs:524-531`),
    4. `base_layer.rs` equal-distance base-moment tie-breaking,
    5. `ExportPreview::staleness()` (`export.rs:496-512`) so reordering channels invalidates open Export previews.
  - Because default `LaneLayout` orders folders `Normal, Soft, Drum`, app-level Save/Copy/Generate now consistently follow top-to-bottom channel order (`Normal > Soft > Drum`); audit and update any existing `dawsu-application` test pinned to old `Soft > Drum > Normal`.
- **Direct manipulation UX (`apps/native/src/lane_drag.rs`, `lane_menu.rs`, `timeline.rs`, `inspector.rs`):**
  - Pointer drag-and-drop (>6 px drag threshold outside Mute/Solo/volume controls) for both lane headers and sample-set folder headers (`Normal` / `Soft` / `Drum`) with insertion-line painting and priority rank tooltip (`"Channel #1 (highest conflict priority) — drag to reorder"`).
  - Update `timeline::lanes_with` and `lane_menu.rs` (plus unit tests) so `Move up` / `Move down` cross group boundaries when `plain_list == true` and reorder numbered layers within their family without snapping back on rebuild.
  - Remove the separate 12-slot `priorities` Move Up/Down UI from Inspector `Merge settings…` (`inspector.rs:471-571`, net negative LOC), replacing it with a one-line note pointing to timeline channel order while preserving `pair_samples` / `rules` / legacy JSON load.

#### Workstream D — Per-difficulty tabs with a fallback sound
- **Osu!-native `BaseFallback` & `BaseRule` fix (`crates/dawsu-application/src/base_projection.rs`):**
  - Relocate `apply_base_rules` and `shared_base_diff_projections` out of `base_layer.rs` (net `-155` LOC on `base_layer.rs`).
  - Define `BaseFallback { pub set: SampleSet, pub sound: Hitsound, #[serde(default)] pub index: u32, pub volume: u8 }` on `SharedBaseLayer` (`#[serde(default)] default_fallback: Option<BaseFallback>` and `fallback_by_diff: BTreeMap<String, Option<BaseFallback>>`). Extend `copy::FallbackSound` backward-compatibly with `#[serde(default)] pub index: u32` (default `0`). Because osu! slider nodes reject `Slot::File(_)`, constraining fallback to standard/numbered `(set, sound, index)` guarantees identical, zero-error compilation across circles, sliders, spinners, Preview, `Apply`, `Apply all`, and `Export`.
  - Fix `base_layer.rs:881` so sibling diffs with `fallback_applied > 0` still compile and write during `Apply all` even when `best_by_moment.is_empty()`.
  - Fix `BaseRule` lane matching via `matches_lane(hit_sample, rule_lane)` normalizing both canonical `lane_key` (`"Skin|normal-hitclap"`) and bare names (`"normal-hitclap"`), canonicalizing both `from` and `to` in `BaseRule::ReplaceLane`, and storing canonical `lane_key` from UI dropdowns.
- **Async sibling projection worker + active diff view (`base_projection.rs`, `apps/native/src/diff_bar.rs`, `strip.rs`):**
  - Replace synchronous disk scans in `main.rs:655-659` and `shared_base.rs:147` with a background worker (`mpsc` + drop guard, keyed by `(base_revision, mapset_mtime_fingerprint)` using `entry.file_type()` + live `fs::metadata(&path)` per NTFS guardrail).
  - Compute `ActiveDiffProjection` (`LandingStatus::{MatchedBase, Overridden, Fallback, Empty}` + orphaned base timestamps) for the active diff, feeding:
    1. Per-diff tab badges in `strip.rs` (`matched`, `+fb`, warning dot when `empty > 0`, rich hover tooltip),
    2. Compact 28 px **Per-Diff Bar** (`diff_bar.rs`) under `strip.rs` with `Matched · Fallback · Overrides · Orphaned`, inline fallback picker (`Inherit Base` / `Off` / standard skin or numbered mapset standard sounds + `%` volume), and one-click override controls (`Lock override`, `Reset to Base`, `Mute/Replace lane`),
    3. Subtle per-object landing ticks on the Objects row in `timeline.rs`,
    4. Fallback audio cues in both raw and In-Game Preview playback + `coverage_summary()` + `Apply` / `Apply all` / Export.

#### Workstream E — Hitsound-only export mode
- **Strict non-destructive contract (`crates/dawsu-application/src/export_hitsound_only.rs`, `export_manifest.rs`):**
  - Guarantee: **zero bytes written, created, renamed, or deleted inside `mapset_root`**.
  - `canonicalize_target_dir(path)` guard (runs BEFORE `create_dir_all`): rejects any `Component::ParentDir` (`..`) in the non-existent tail, walks up to the nearest existing ancestor and calls `canonicalize()`, re-joins remaining normal components, and rejects `resolved == canon_mapset || resolved.starts_with(&canon_mapset)` (case-insensitively on Windows with uniform `\\?\` normalization).
  - Dedicated **`JobResult::HitsoundOnlyOutput(Result<HitsoundOnlyExportResult, String>)`** completion arm in `app_save_io.rs`: ONLY updates `export.take_write`, `export.last_hitsound_only_dir`, `status`, and `view_revision` — never calls `start_sweep`, `pending_published`, or mutates `export_index_schema` / `difficulties`.
  - Two explicit scopes persisted in `ExportChoices` (`#[serde(default)] hitsound_only_scope`, `hitsound_only_dir`):
    - `BaseDiffAndSamples` (default): normalizes `options.base = true` and clears `targets` so standalone `[Hitsounds].osu` + staged mixes + referenced pre-existing mapset samples + optional song audio work cleanly with 0 gameplay target diffs selected.
    - `TargetDiffsAndSamples`: writes hitsounded copies of selected target `.osu` diffs + optional `[Hitsounds].osu` + staged & referenced pre-existing samples + optional song audio into the separate output folder.
  - Referenced existing sample collector walks `rules::answer` `Plays::BeatmapFile` + `[Events]` storyboard `Sample` references, resolves case-insensitively with `check_map_path`, verifies exported listing against the exact output-folder file list, creates validated relative parent dirs (e.g. `sb/clap.wav`) while checking containment inside canonical `output_dir`, and writes all `.osu`, sample, and song files atomically via `dawsu_foundation::safe_write::write_new`.
- **UI (`apps/native/src/export_hitsound_only.rs`):**
  - Uses non-blocking `FolderPicker`, shows actual `<data_root>/exports/<mapset>-hitsound-only` default hint, hides Direct-only stale-archive toggles, exposes `last_write_mode` & `last_hitsound_only_dir` on `ExportStatus` so the post-write footer says `"Exported {n} files to {dir} (original mapset untouched)"`, and adds a prominent **"Open export folder"** button calling `Folder::LastExport`.

#### Workstream F — Background update + install on close
- **Pre-approved crate extraction (`crates/dawsu-updater`):**
  - Extract updater logic out of `apps/native/src/updater.rs` (deleting legacy 1305-LOC file) into `crates/dawsu-updater` with deps `dawsu-foundation`, `serde`, `serde_json`, and workspace `sha2 = "0.10"` (zero new third-party dependencies). Pass `current_version: &str` from `dawsu-native` (`env!("CARGO_PKG_VERSION")`). Update `Cargo.toml` + `Cargo.lock` + `crates/dawsu-updater/AGENTS.md` + all architecture tests in the same commit.
- **Low-RAM, cancellable download & verification:**
  - `curl_https_to_file`: use `cmd.spawn()` + stderr reader thread + 50 ms `try_wait()` polling `cancel: &AtomicBool`; on cancel, call `child.kill()`, `child.wait()`, and `fs::remove_file(&tmp)`.
  - Streaming 64 KiB `sha2::Sha256` file verification (`BufReader`).
  - Seek-based `File` flat-ZIP validator (reads only final `<=65,557` bytes for EOCD + central directory capped at 16 MiB, eliminating the 256 MiB `fs::read(&tmp)` spike).
  - Cache reuse (skip download if `<data_root>/updates/<semver>/<filename>` already exists and passes SHA-256) and pruning of older `<data_root>/updates/<old-ver>/` directories + orphaned `*.part` files on startup/staging.
- **Safe auto-install on close & opt-out:**
  - Add `Preferences::auto_install_updates: bool` (default `true`, opt-out toggle in `Preferences › Updates`: *"Download quietly in the background and install when closing"*) + `set_auto_install_updates(bool)`.
  - `InstallMode::{OnExitSilent, InstallAndRelaunch}`:
    - `OnExitSilent` (background auto-armed): omits `/relaunch=1` on Inno Setup (matching `installer/dawsu.iss:104-108`) and omits `Start-Process` in portable swap while **keeping** legacy exe-rename cleanup (`Remove-Item`).
    - `InstallAndRelaunch` (explicit `"Install & quit now"`): keeps `/relaunch=1` / `Start-Process`.
  - **Safety guards:**
    - `eligible_for_auto_install()`: requires `#[cfg(not(debug_assertions))]` AND (`is_installed_copy()` OR explicit `portable.marker` file) so dev builds never auto-overwrite themselves.
    - **Windows multi-instance guard:** Named Win32 mutex / peer-instance check defers `OnExitSilent` when another dawsu! window is still open (preventing `CloseApplications=force` from killing unsaved work; the verified package stays cached for the last window to close).
    - Keep `RELEASE_ASSET_URL_PREFIX`, `strip_unc_prefix` before `ShellExecuteW` and PowerShell env vars, canonical containment under `<data_root>/updates/`, and fresh streaming SHA-256 re-verification in `on_exit`.
- **Closing & UI (`apps/native/src/update_ui.rs`, `closing.rs`, `status.rs`):**
  - Relocate `start_update_check`, `poll_updates` (explicitly handling `TryRecvError::Disconnected`), and `Preferences › Updates` UI out of `prefs.rs` (net `-80` LOC on `prefs.rs`) into `update_ui.rs`.
  - In `closing.rs`, call `update_state.cancel_relaunch()` instead of `clear()` when a quit is cancelled/deferred so `OnExitSilent` stays armed; flip download cancel flag in `on_exit` before `launch_if_staged`.
  - Show a subtle clickable badge in `status.rs` (`"Update vX.Y.Z ready · installs on close"`) when armed; provide `"Skip install on close"` and the opt-out toggle in `Preferences › Updates`.

---

## 5. Risks and mitigations

| Risk | Affected workstream | Mitigation |
| --- | --- | --- |
| **LOC ratchet failures** (`architecture.rs`) across cumulative Tasks 1–8 | All | Relocate existing helpers (`sample_path`, `listen_export_target`, `apply_base_rules`, `shared_base_diff_projections`, `prefs` updater UI) into new submodules so legacy files go net-negative; run `architecture` tests after every task. |
| **Non-destructive `HitsoundOnly` leaking into Direct cleanup or writing inside `mapset_root`** | E | Dedicated `JobResult::HitsoundOnlyOutput` arm (never touches `start_sweep` / `pending_published`) + `canonicalize_target_dir` walking nearest existing ancestor before `create_dir_all`. |
| **In-Game Preview CPU/audio glitching during interactive drag/ramp edits** | B | Pure in-memory snapshot compiler reusing cached `Arc<AudioClip>`s, 120 ms debounce, last-ready cue retention during rebuild, and skip `AudioEngine::load_at_speed` when resolved cues are unchanged. |
| **osu!stable vs osu!lazer edge-case drift** (BASS polyphony, storyboard `[Events]` samples, corrupt WAVs) | B | Ground resolution in pinned `rules::answer()` verified by `tools/lazer-oracle`, surface `sample_checks.rs` WAV warnings in the artifact popover, and check `[Events]` storyboard scope explicitly in Task 5. |
| **macOS `NSOpenPanel` main-thread crash** on background `rfd` | A, E | Guard background `rfd` spawn with `#[cfg(not(target_os = "macos"))]` in `apps/native/src/picker.rs`; in-flight guard on all OSes. |
| **First-launch skin pick skipping shortcut preset onboarding** | A | Track `Preferences::key_preset_chosen: bool` explicitly instead of inferring `first_launch` from `preferences.json` absence. |
| **Priority default shift (`Soft > Drum > Normal` -> `Normal > Soft > Drum`) breaking golden tests** | C | Keep `PriorityOrder::default()` as legacy `Soft > Drum > Normal` for pure domain callers; audit and reconcile affected `dawsu-application` tests during Task 3. |
| **Slider node incompatibility with custom `File\|...` fallback** | D | Constrain `BaseFallback` to osu!-native `{ set, sound, index, volume }` matching extended `copy::FallbackSound` so circles, sliders, spinners, Preview, `Apply`, `Apply all`, and `Export` stay 100% consistent. |
| **Synchronous `shared_base_apply_to_all_diffs` blocking UI on 15+ diff mapsets** | D | Documented follow-up if slow; `shared_base_diff_projections` moves off UI thread in Task 6, and `apply_to_all_diffs` can be moved to `async_jobs` in the same task if desired. |
| **Auto-updater killing a second open window, overwriting dev builds, or leaking `curl.exe` on exit** | F | Windows multi-instance check defers `OnExitSilent`; `eligible_for_auto_install()` gates out debug/untagged builds; `spawn()` + `try_wait()` kills child `curl` and deletes `.part` on exit cancel. |
| **All-Users Windows install (`Program Files`) UAC prompt on silent exit** | F | `installer/dawsu.iss` defaults to per-user (`PrivilegesRequired=lowest`); note in `Preferences › Updates` that system-wide installs may show a Windows UAC prompt on close. |

---

## 6. Open assumptions

1. **In-Game Preview default state:** Assumed **off by default** (`DAW` mode) with a one-click `DAW | osu!` Transport toggle (`Ctrl+Shift+P`) so mappers keep independent lane gains, mixer FX, and unbounced Drum VST3 while composing, and flip to `osu!` to check export fidelity.
2. **In-Game Preview & lane Mute/Solo:** Assumed lane Mute/Solo filters `osu!` preview cues by resolved sample so mappers can isolate artifacts, while `lane_gains` and `mixer_fx` are bypassed for osu!stable fidelity.
3. **In-Game Preview storyboard `[Events]` samples:** `rules::answer()` currently covers `[HitObjects]` only; implementer should confirm during Task 5 whether `[Events]` storyboard `Sample` lines should also play in `osu!` preview.
4. **Skin folder ↔ Playfield visual skin coupling:** Assumed picking an osu! skin folder on the Start screen sets `Preferences::default_samples` (hitsound audio) and also sets `Preferences::preview_skin` (Map Preview visuals) when `skin.ini`/`hitcircle*.png` exist and the user hasn't picked a separate visual skin.
5. **Channel order scope across difficulties:** Assumed channel order is saved per-difficulty as today, and when Shared Base is active, reordering channels also updates the mapset's default channel order for difficulties without custom ordering.
6. **Fallback sound format:** Constrained to osu!-native `{ set, sound, index, volume }` (index `0` skin sounds or index `>=1` numbered standard mapset samples) so fallback works identically on circles, sliders, spinners, Preview, `Apply`, `Apply all`, and `Export` without triggering slider `NeedsSampleMix` failures. Defaults to **Off** until configured on Base or a specific difficulty tab.
7. **Hitsound-only default output scope:** Assumed `HitsoundOnly` defaults to `BaseDiffAndSamples` (standalone `[Hitsounds].osu` + staged & referenced custom samples + optional song copy) with a checkbox for `TargetDiffsAndSamples`, and never modifies any file inside `mapset_root`.
8. **Auto-install on close default & target platform:** Assumed `auto_install_updates` defaults to **on** (opt-out toggle in `Preferences › Updates`), installs **silently without relaunching** on normal close (`OnExitSilent`), and targets Windows x64 (`Inno Setup` + `portable.zip`), matching `release.yml` and `platform_token()`.
