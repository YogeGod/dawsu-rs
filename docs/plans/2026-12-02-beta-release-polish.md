# Plan: Beta Release Polish (dawsu-native)

Status: revised after independent `/plan-review` (4 Critical, 5 Major, 7 Minor findings verified and incorporated); awaiting final approval before implementation.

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

## 2. Current state

### Architecture & LOC guardrails
- Workspace guardrails in [crates/dawsu-application/tests/architecture.rs](../../crates/dawsu-application/tests/architecture.rs) enforce a **800 non-test LOC cap** with a **+25 LOC legacy hotfix margin** (`LEGACY_MAX_NON_TEST_LOC`, lines 21–66), an external dependency freeze on `dawsu-application` (lines 195–214), a `pub` field ratchet on `Application` (lines 246–305), and `OnceLock<Result<...>>` bans (lines 217–243).
- [apps/native/tests/architecture.rs](../../apps/native/tests/architecture.rs) bans `thread::sleep`, raw `fs::write(`, and direct imports of low-level crates in `apps/native`.
- Legacy files touched by these six features are already at their ratchet ceilings (`apps/native/src/start.rs`: 1447, `export.rs`: 1927, `prefs.rs`: 1013, `main.rs`: 1548, `timeline.rs`: 1980, `updater.rs`: 1305, `inspector.rs`: 1461; `crates/dawsu-application/src/app_playback.rs`: 883, `base_layer.rs`: 1488, `export.rs`: 1089, `mixes.rs`: 1809, `output.rs`: 2378, `lib.rs`: 1362).
- **LOC-budget plan (relocate before adding):** To avoid cumulative ratchet breaches across Tasks 1–8:
  - Move `sample_path` + `safe_child` out of `lib.rs` into `skin_sounds.rs` (net `-40` LOC), and group new runtime caches under a single `pub(crate)` struct field on `Application`.
  - Move `listen_export_target` out of `crates/dawsu-application/src/export.rs` into `in_game_preview.rs` (net `-65` LOC).
  - Move `apply_base_rules` and `shared_base_diff_projections` out of `base_layer.rs` into `base_projection.rs` (net `-155` LOC).
  - Move `start_update_check`, `poll_updates`, and the Updates tab UI out of `apps/native/src/prefs.rs` into `update_ui.rs` (net `-80` LOC).
  - Keep cumulative edits to `apps/native/src/main.rs`, `timeline.rs`, and `crates/dawsu-application/src/app_playback.rs` `<= +15` LOC by delegating through single-call submodule entry points.
  - Register `crates/dawsu-updater` in all three architecture tables: `workspace_source_roots()`, `new_modules_keep_the_vaults_reference_boundaries()`, and `apps/native/tests/architecture.rs`.

### Item 1 — Preview playback resolution
- **Current playback (`raw timeline`):** [crates/dawsu-hitsounding/src/cues.rs:10-48](../../crates/dawsu-hitsounding/src/cues.rs#L10-L48) (`cue_list_filtered`) walks raw `Hitsounds::moments()` and `bodies()`, applying `played_volume(m.hit_volume(lane))` independently per hit. [crates/dawsu-application/src/app_playback.rs:821-905](../../crates/dawsu-application/src/app_playback.rs#L821-L905) multiplies by `lane_gain`, routes through `mixer_fx`, and mixes unbounced Drum VST3 cues.
- **Hidden export artifacts:** Raw preview hides per-timestamp single greenline volume, single `(normal_set, addition_set, custom_index)` limits, addition sample-set inheritance (`0` inherits normal/timing bank), forced `hitnormal` on every hit object ([crates/dawsu-hitsounding/src/lazer/samples.rs:208-221](../../crates/dawsu-hitsounding/src/lazer/samples.rs#L208-L221)), slider body `+6 ms` / node `+5 ms` lookup conflicts (`LookupWindowTaken`, `BodyVolumeNeedsHead` in [compile.rs:373-395](../../crates/dawsu-hitsounding/src/compile.rs#L373-L395)), dropped `Place::NoObject` hits outside HS mode ([compile.rs:86](../../crates/dawsu-hitsounding/src/compile.rs#L86)), 5% role-merge gain quantization ([index_packing.rs:139-154](../../crates/dawsu-hitsounding/src/index_packing.rs#L139-L154)), and `VolumeEnvelope` scaling ([volume_envelope.rs:148-226](../../crates/dawsu-hitsounding/src/volume_envelope.rs#L148-L226)).
- **Existing oracle & partial modal preview:** [crates/dawsu-hitsounding/src/rules.rs:138-205](../../crates/dawsu-hitsounding/src/rules.rs#L138-L205) (`rules::answer`) implements the pinned osu!lazer (`131fe72`) resolution rules for `[HitObjects]`. [crates/dawsu-application/src/export.rs:363-432](../../crates/dawsu-application/src/export.rs#L363-L432) (`listen_export_target`) only works inside the Export modal for sibling targets and has two bugs: (1) lines 380–385 pass `d.files` (omitting staged `plan.mixes`/`plan.pending` filenames) into `decompile`, so newly mixed samples resolve as `LaneSource::Skin`; (2) lines 401–406 only look up `staged_clips` for `SampleIdentity::File(name)`, missing standard-named staged mixes like `soft-hitclap2.wav`. Furthermore, `self.samples` ([app_save_io.rs:3005-3013](../../crates/dawsu-application/src/app_save_io.rs#L3005-L3013)) only decodes active lanes, so unloaded skin or bare-name fallbacks resolve to silence.
- **UI:** [apps/native/src/transport.rs:90-190](../../apps/native/src/transport.rs#L90-L190) and [apps/native/src/menus_data.rs:58-82](../../apps/native/src/menus_data.rs#L58-L82) have no toggle between DAW timeline preview and In-Game Preview. [apps/native/src/menus.rs:385-400](../../apps/native/src/menus.rs#L385-L400) asserts exactly 10 `command: None` toggle rows.

### Item 2 — Skin folder picker on the Start screen
- **Disconnected preferences:** `Preferences::default_samples: PathBuf` ([crates/dawsu-application/src/lib.rs:191](../../crates/dawsu-application/src/lib.rs#L191)) is already read by `sample_path()` ([lib.rs:1371-1396](../../crates/dawsu-application/src/lib.rs#L1371-L1396)) before falling back to the 21 bundled WAVs in [default_sounds.rs:32-54](../../crates/dawsu-application/src/default_sounds.rs#L32-L54). However:
  1. **No UI exposes `default_samples` anywhere** ([apps/native/src/start.rs](../../apps/native/src/start.rs), [apps/native/src/prefs.rs:545-616](../../apps/native/src/prefs.rs#L545-L616)); `prefs.rs:546` (in `general()`, not `folders()`) misleadingly claims `osu! Songs folder` resolves default hitsounds.
  2. `apps/native/src/main.rs:80` constructs `Application::new()`, leaving `default_samples` empty.
  3. Changing `default_samples` has no live reload path for `LaneSource::Skin` clips in `self.samples` while a document is open.
  4. `sample_path()` ([lib.rs:1385](../../crates/dawsu-application/src/lib.rs#L1385)) checks `["wav", "ogg", "mp3"]`, mismatching osu!lazer/stable R12 order `["", ".wav", ".mp3", ".ogg"]` ([rules.rs:194](../../crates/dawsu-hitsounding/src/rules.rs#L194)).
  5. Saving `preferences.json` on first launch (e.g. after picking a skin on the Start screen) makes [preferences.rs:8-10](../../crates/dawsu-application/src/preferences.rs#L8-L10) return `first_launch = false` on next restart, silently skipping the shortcut-preset step ([start.rs:75](../../apps/native/src/start.rs#L75)).
- **Existing skin discovery & preview cache:** [crates/dawsu-application/src/skin_textures.rs:79-146](../../crates/dawsu-application/src/skin_textures.rs#L79-L146) (`list_available_skin_entries`) already locates osu! `Skins/` folders, but [apps/native/src/skin.rs:69-138](../../apps/native/src/skin.rs#L69-L138) caches `self.id` from `preview-skin.txt` once and takes `&Application` in `Skin::picker`.
- **Start screen:** [apps/native/src/start.rs:60-85, 629-725](../../apps/native/src/start.rs#L60-L85) renders 6 action cards and a 4-step `Ready` checklist locked to `cases/start.json` ([start.rs:1454-1479](../../apps/native/src/start.rs#L1454-L1479)).
- **Blocking pickers:** Existing `rfd::FileDialog::new().pick_folder()` calls in `start.rs`, `prefs.rs`, and `skin.rs` run synchronously on the UI thread.

### Item 3 — Per-difficulty tabs with a fallback sound
- **Shared Base Layer:** [crates/dawsu-application/src/base_layer.rs:106-122](../../crates/dawsu-application/src/base_layer.rs#L106-L122) stores `SharedBaseLayer` (`moments`, `overrides_by_diff`, `rules_by_diff`, `volume_envelope`, `volume_envelopes_by_diff`) in `<data_root>/projects/base-<hash>.json`. It has **no fallback sound field**, and `shared_base_apply_to_all_diffs` ([base_layer.rs:881-884](../../crates/dawsu-application/src/base_layer.rs#L881-L884)) skips any diff with `best_by_moment.is_empty()` and runs plain `compile()` without `MixFiles` ([base_layer.rs:902-921](../../crates/dawsu-application/src/base_layer.rs#L902-L921)).
- **Diff strip & tabs:** [apps/native/src/strip.rs:46-97](../../apps/native/src/strip.rs#L46-L97) renders `Base | Diff tabs… | Capture | Apply | Apply all | Base Studio…`.
- **Existing `FallbackSound`:** [crates/dawsu-hitsounding/src/copy.rs:78-99, 768-797](../../crates/dawsu-hitsounding/src/copy.rs#L78-L99) applies index-0 skin `FallbackSound { set, sound, volume }` during Export (`ExportChoices.fallback_sound` in [export.rs:100](../../crates/dawsu-application/src/export.rs#L100)). Note that osu!'s `.osu` format forbids `Slot::File(_)` on slider nodes ([compile.rs:548-552](../../crates/dawsu-hitsounding/src/compile.rs#L548-L552)).
- **Known bugs to fix:**
  1. **UI-thread disk blocking:** `shared_base_diff_projections` ([base_layer.rs:1202-1299](../../crates/dawsu-application/src/base_layer.rs#L1202-L1299)) synchronously reads and decompiles every sibling `.osu` on the egui thread from [main.rs:655-659](../../apps/native/src/main.rs#L655-L659) and [shared_base.rs:147](../../apps/native/src/shared_base.rs#L147).
  2. **`BaseRule` lane-key mismatch:** `capture_moments` writes `lane_key` (`"Skin|normal-hitclap"`), whereas [shared_base.rs:256-277](../../apps/native/src/shared_base.rs#L256-L277) populates rule dropdowns with `SceneLane.name` (`"normal-hitclap"`), so `apply_base_rules` ([base_layer.rs:155-187](../../crates/dawsu-application/src/base_layer.rs#L155-L187)) fails to match rules against captured hits.

### Item 4 — Channel order as priority
- **Fragmented priority logic:**
  - [crates/dawsu-application/src/export_settings.rs:36-45, 131-158](../../crates/dawsu-application/src/export_settings.rs#L36-L45) defines a 12-slot `ExportSettings.priorities` list edited via [apps/native/src/inspector.rs:471-571](../../apps/native/src/inspector.rs#L471-L571) (`Merge settings…`), **only** consumed in `MixFiles::prepare_export` ([mixes.rs:322, 427](../../crates/dawsu-application/src/mixes.rs#L322)).
  - Save (`MixFiles::prepare_by_role` at [mixes.rs:584-620](../../crates/dawsu-application/src/mixes.rs#L584-L620)) and Copy use hardcoded `Soft (2) > Drum (1) > Normal (0)` in `compile::pick_set` ([crates/dawsu-hitsounding/src/compile.rs:264-277](../../crates/dawsu-hitsounding/src/compile.rs#L264-L277)).
  - `AdditionOnlyNormal::AdditionsSet` ([crates/dawsu-hitsounding/src/copy.rs:524-531](../../crates/dawsu-hitsounding/src/copy.rs#L524-L531)) picks the first addition by `BTreeSet<SampleIdentity>` `Ord` (`Normal < Soft < Drum`).
  - `ExportPreview::staleness()` ([export.rs:496-512](../../crates/dawsu-application/src/export.rs#L496-L512)) does not check channel/layout order.
- **Presentation-only `LaneLayout`:** [crates/dawsu-application/src/project.rs:225-239](../../crates/dawsu-application/src/project.rs#L225-L239) defaults `folder_order` to `["normal", "soft", "drum"]` and stores layout per-difficulty.
- **Limited reordering UX:** Only right-click `Move up` / `Move down` exist ([apps/native/src/lane_menu.rs:9-100](../../apps/native/src/lane_menu.rs#L9-L100)); there is no drag-and-drop for lanes or sample-set folders ([timeline.rs:1504-1533](../../apps/native/src/timeline.rs#L1504-L1533)), and `lane_menu.rs:85` + tests at lines `353-360, 400-408` forbid cross-group moves even in `plain_list` mode and numbered-layer moves.

### Item 5 — Hitsound-only export mode
- **Partial implementation exists:** `ExportWriteMode::{Direct, HitsoundOnly}` ([crates/dawsu-application/src/export_manifest.rs:20-29](../../crates/dawsu-application/src/export_manifest.rs#L20-L29)), `write_hitsound_only_directory` ([export_manifest.rs:239-306](../../crates/dawsu-application/src/export_manifest.rs#L239-L306)), `Folder::LastExport` ([folders.rs:13](../../crates/dawsu-application/src/folders.rs#L13)), and a ComboBox in [apps/native/src/export.rs:1223-1241](../../apps/native/src/export.rs#L1223-L1241).
- **Critical gaps & bugs:**
  1. **Missing existing custom samples:** [export.rs:632-637](../../crates/dawsu-application/src/export.rs#L632-L637) only writes newly staged `plan.mixes` and `plan.pending`; pre-existing mapset custom samples referenced by the exported `.osu` files are omitted.
  2. **Broken containment guard on non-existent target dir:** `export_manifest.rs:246-250` calls `.canonicalize().ok()`, which returns `None` when `output_dir` does not exist yet — silently bypassing the guard for paths like `<mapset_root>/hs-export`! Also `export_manifest.rs:278-284` does not create parent dirs for valid nested relative samples (e.g. `sb/clap.wav`).
  3. **Direct-only `JobResult::Output` completion arm:** [app_save_io.rs:1770-1805](../../crates/dawsu-application/src/app_save_io.rs#L1770-L1805) unconditionally runs `start_sweep(false)`, `pending_published`, and schema mutations; async `HitsoundOnly` MUST use its own `JobResult::HitsoundOnlyOutput` variant so it never mutates or sweeps `mapset_root`.
  4. **Synchronous UI-thread I/O & raw `fs::write`/`fs::copy`:** `run_export_in` ([export.rs:638-643](../../crates/dawsu-application/src/export.rs#L638-L643)) runs synchronously on the UI thread, and [export_manifest.rs:272, 281, 294](../../crates/dawsu-application/src/export_manifest.rs#L272) use raw `fs::write`/`fs::copy` instead of `dawsu_foundation::safe_write` (plus case-sensitive `src_song.is_file()` at line 289).
  5. **UI/UX bugs:** Post-write footer claims `"Backups in ..."` ([apps/native/src/export.rs:871-877](../../apps/native/src/export.rs#L871-L877)) because `ExportStatus` does not expose `last_write_mode`; tooltip claims `"a folder beside the mapset"` ([apps/native/src/export.rs:1234](../../apps/native/src/export.rs#L1234)); Direct-only stale-archive toggles stay visible; `hitsound_only_dir` is not persisted; no `"Open export folder"` button invokes `Folder::LastExport`; zero target diffs is rejected unless `base` is toggled manually ([export.rs:476](../../crates/dawsu-application/src/export.rs#L476)).

### Item 6 — Background update + install on close
- **Existing manual updater:** [apps/native/src/updater.rs](../../apps/native/src/updater.rs) (1305 non-test LOC, legacy debt slated for `dawsu-updater`) checks GitHub Releases via HTTPS-only `curl`, matches `windows-x64` setup `.exe` / portable `.zip` + `SHA256SUMS.txt`, verifies SHA-256 + flat ZIP safety, stages to `<data_root>/updates/<semver>/`, and launches via `on_exit` ([main.rs:619-621](../../apps/native/src/main.rs#L619-L621)) with `strip_unc_prefix` before `ShellExecuteW` and PowerShell env vars. Workspace [Cargo.toml:37](../../Cargo.toml#L37) already pins `sha2 = "0.10"`.
- **Startup check only toasts:** [main.rs:250-253](../../apps/native/src/main.rs#L250-L253) checks on startup when `auto_check_updates` (`true`) is set; `poll_updates` ([prefs.rs:182-212](../../apps/native/src/prefs.rs#L182-L212)) only shows a toast and ignores `TryRecvError::Disconnected`.
- **Exit, safety, & resource gaps:**
  1. [apps/native/src/closing.rs:52, 59, 109](../../apps/native/src/closing.rs#L52) calls `update_state.clear()` whenever close is deferred or cancelled, permanently disarming background updates.
  2. `installer_launch_args` ([updater.rs:1194](../../apps/native/src/updater.rs#L1194)) always passes `/relaunch=1` (even though [installer/dawsu.iss:104-108](../../installer/dawsu.iss#L104-L108) already supports silent install *without* relaunch), and `PORTABLE_RELAUNCH_PS` always calls `Start-Process`.
  3. **Blocking `cmd.output()` & 256 MiB RAM reads:** `curl_https_to_file` ([updater.rs:958](../../apps/native/src/updater.rs#L958)) blocks in `cmd.output()` so exit cannot cancel an in-flight download; `sha256_file_hex` ([updater.rs:971-991](../../apps/native/src/updater.rs#L971-L991)) and `download_and_verify_release` ([updater.rs:1141](../../apps/native/src/updater.rs#L1141)) both read the entire package (up to 256 MiB) into RAM.
  4. **Multi-instance & dev-build hazards:** `CloseApplications=force` ([installer/dawsu.iss:56](../../installer/dawsu.iss#L56)) will force-kill a second open dawsu! window if the first window exits with `OnExitSilent` armed; `is_portable_install` ([updater.rs:50-62](../../apps/native/src/updater.rs#L50-L62)) matches `target/debug/dawsu-native.exe`.
  5. No cache reuse for already-verified packages, no pruning of old `<data_root>/updates/<old-ver>/` directories or `.part` files, no opt-out toggle for background download + install-on-close, and no status-bar badge.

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

## 4. Tasks, in order

### Task 1: Non-blocking picker helper & Skin folder service (Workstream A — Backend + Helper)
- **Create:**
  - `crates/dawsu-application/src/skin_sounds.rs` (<=280 LOC): relocate `sample_path` & `safe_child` from `lib.rs` (fixing extension order from `["wav", "ogg", "mp3"]` to `["wav", "mp3", "ogg"]` matching `rules.rs:194`); add `SkinCoverage`, `scan_skin_coverage` (`entry.file_type()`), `list_skin_choices`, `Application::set_default_samples`, and async `LaneSource::Skin` clip re-decoder wired through `async_jobs.rs`.
  - `apps/native/src/picker.rs` (<=120 LOC): channel-backed `FolderPicker` with in-flight guard (`#[cfg(not(target_os = "macos"))]` background spawn, macOS main-thread fallback, `#[cfg(test)]` hook).
- **Modify:**
  - `crates/dawsu-application/src/lib.rs` (net negative LOC): export `skin_sounds`, add `#[serde(default = "default_true")] pub key_preset_chosen: bool` to `Preferences` (`false` in `Default`, `true` in `choose_key_preset`; derive `first_launch` from `!key_preset_chosen`).
  - `crates/dawsu-application/src/folders.rs` & callers (`apps/native/src/prefs.rs:227`): add `Folder::Skin` and extend `Folder::resolve`.
- **Acceptance criteria:**
  - `sample_path()` resolves `.wav > .mp3 > .ogg` in `default_samples`, falling back per missing stem to bundled `default_sounds`.
  - `set_default_samples` persists atomically (`safe_write`), leaves `first_launch == true` until `choose_key_preset` is called, and asynchronously reloads `LaneSource::Skin` clips + refreshes `AudioEngine` when a document is open.
- **Verification:**
  - Unit tests in `crates/dawsu-application/src/skin_sounds.rs` + `cargo test -p dawsu-application skin_sounds --locked` + `cargo test -p dawsu-application --test architecture --locked`.

### Task 2: Skin folder picker UI on Start screen & Preferences (Workstream A — UI)
- **Create:**
  - `apps/native/src/start_skin.rs` (<=220 LOC): background skin-list discovery on Start enter, dropdown (`Bundled osu! default` + discovered `Skins/*` + `Browse folder…` via `FolderPicker`), `X/21 skin sounds` pill, `Reset`, and optional sync with `Preferences::preview_skin`.
- **Modify:**
  - `apps/native/src/start.rs` (<=15 LOC): render `start_skin::show(...)` without changing `setup_checklist` (`cases/start.json` stays green).
  - `apps/native/src/prefs.rs` (<=15 LOC): fix misleading `"resolve default hitsounds"` caption in `general()` (`prefs.rs:546`), and add `start_skin::prefs_row(...)` + Open Skin Folder button in `folders()` (`prefs.rs:588-616`).
  - `apps/native/src/skin.rs` (<=25 LOC): read `app.preferences().preview_skin` in `Skin::ready` (one-time fallback to `preview-skin.txt`), and update `Skin::picker` to `&mut Application` writing via `app.set_preview_skin`.
- **Acceptance criteria:**
  - Picking an osu! skin on the Start screen updates hitsound defaults live, shows `X/21 skin sounds`, refreshes Map Preview textures when visual sprites exist, and never opens duplicate OS dialogs.
- **Verification:**
  - `egui_kittest` smoke test in `apps/native/src/smoke_tests.rs`; manual Windows check on a real osu! skin folder + copied practice mapset.

### Task 3: Channel order as priority — Domain & Application (Workstream C — Backend)
- **Create:**
  - `crates/dawsu-hitsounding/src/priority.rs` (<=150 LOC): `PriorityOrder` (`Default` preserves legacy `Soft > Drum > Normal`).
  - `crates/dawsu-application/src/channel_priority.rs` (<=220 LOC): builds `PriorityOrder` + 12-slot order from `LaneLayout` (`folder_order`, `lane_order`, `plain_list`, intra-family layer order); mapset-level default layout sync helper.
- **Modify:**
  - `crates/dawsu-hitsounding/src/compile.rs` (<=20 LOC): `compile_with_priority`, `merge_roles_with_priority`, `pick_set_with_priority`.
  - `crates/dawsu-hitsounding/src/copy.rs` (<=15 LOC): `CopyOptions.priority: PriorityOrder`; `AdditionOnlyNormal::AdditionsSet` uses `PriorityOrder`.
  - `crates/dawsu-application/src/mixes.rs` (<=20 LOC): thread `&PriorityOrder` into **both** `prepare_by_role` (Save) and `prepare_export` (Generate).
  - `crates/dawsu-application/src/export.rs` (<=15 LOC), `document.rs` / `output.rs` (<=15 LOC each): thread `ChannelPriority` into Save/Copy/Generate/Export; check `priority` in `ExportPreview::staleness()`.
  - `crates/dawsu-application/src/base_layer.rs` (<=10 LOC): tie-break equal-distance base moments by `ChannelPriority`.
- **Acceptance criteria:**
  - Reordering channels changes conflict winners consistently across Save (`prepare_by_role`), Copy (`AdditionsSet`), Generate (`prepare_export`), Export, and Base tie-breaks, and marks open `ExportPreview` stale.
  - Existing `dawsu-application` tests affected by default `Normal > Soft > Drum` folder order are explicitly audited and updated; `tools/lazer-oracle` stays 100% green.
- **Verification:**
  - Unit tests in `priority.rs` and `channel_priority.rs`; `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases`; `cargo test -p dawsu-hitsounding -p dawsu-application --locked`.

### Task 4: Direct drag-and-drop lane/folder reordering & priority UI cleanup (Workstream C — UI)
- **Create:**
  - `apps/native/src/lane_drag.rs` (<=260 LOC): pointer drag-and-drop (>6 px threshold outside Mute/Solo/volume controls) for lane headers and sample-set folder headers, insertion-line painting, `LaneLayout` update, and priority rank tooltip.
- **Modify:**
  - `apps/native/src/timeline.rs` (<=15 LOC): hook `lane_drag` into lane & folder header rendering; make `lanes_with` respect `lane_layout.lane_order` for intra-family numbered layers and cross-group `plain_list` order.
  - `apps/native/src/lane_menu.rs` (<=20 LOC): enable cross-group `Move up` / `Move down` in `plain_list` mode and intra-family numbered-layer moves; update unit tests (`lane_menu.rs:353-360, 400-408`).
  - `apps/native/src/inspector.rs` (net negative LOC): remove the 12-slot `priorities` Move Up/Down controls (`inspector.rs:471-571`), replacing them with a concise note pointing to timeline channel order while preserving `pair_samples` / `rules` / legacy JSON preset load.
- **Acceptance criteria:**
  - Dragging a lane or folder header reorders live, persists across diff switch/restart, does not snap back in `lanes_with`, and immediately updates conflict priority.
  - No redundant priority-list editor remains in Inspector.
- **Verification:**
  - Unit tests for `lane_drag`, `lanes_with`, and `lane_menu`; `egui_kittest` smoke test.

### Task 5: In-game-accurate preview resolution (Workstream B — Domain + App + UI)
- **Create:**
  - `crates/dawsu-hitsounding/src/stable_preview.rs` (<=350 LOC): resolves via `rules::answer(&osu, &virtual_folder_files)` into `StablePreview { cues: Vec<ResolvedCue>, artifacts: Vec<PreviewArtifact> }` with `ResolvedClipKey::{BeatmapFile(String), Skin(SampleIdentity)}` and timestamped artifact diffs vs raw timeline.
  - `crates/dawsu-application/src/in_game_preview.rs` (<=420 LOC): relocate `listen_export_target` from `export.rs` (fixing both missing staged filenames and standard-named staged clip lookup); pure in-memory debounced (~120 ms) background compiler handling normal + HS mode + `ChannelPriority` + `BaseFallback` + `VolumeEnvelope`, reusing cached `Arc<AudioClip>`s + on-demand fallback decode, holding last-ready cues during debounce, bypassing `lane_gains`, `mixer_fx`, and unbounced Drum VST3.
  - `apps/native/src/preview_mode.rs` (<=180 LOC): Transport `DAW | osu!` toggle pill + clickable artifact popover (seeks playhead on click).
- **Modify:**
  - `crates/dawsu-application/src/commands.rs` (<=12 LOC): add `toggleInGamePreview` (`Ctrl+Shift+P`).
  - `crates/dawsu-application/src/app_playback.rs` (<=12 LOC): route `scheduled_audio_and_midi` to `in_game_preview` when active.
  - `crates/dawsu-application/src/export.rs` (net `-65` LOC): delegate `listen_export_target` to `in_game_preview.rs`.
  - `apps/native/src/transport.rs`, `menus_data.rs`, `menus.rs`, `main.rs` (<=10 LOC each): mount `preview_mode` and `Playback › In-Game Preview (osu!stable)` backed by `command: Some("toggleInGamePreview")`.
- **Acceptance criteria:**
  - `osu!` preview accurately plays forced `hitnormal`, index-0 skin-only, index `>=2` lookup + bare-name/skin fallbacks, staged `soft-hitclap2.wav` mixes, greenline/compiled volumes, `VolumeEnvelope`, and silences/flags dropped `Place::NoObject` loose hits.
  - 10 rapid edits coalesce cleanly without flickering back to DAW cues or writing to disk; `menus.rs` 10-toggle test passes.
- **Verification:**
  - Automated PCM & cue tests in `stable_preview.rs` and `in_game_preview.rs`; `cargo test -p dawsu-native menus --locked`; manual listening comparison against osu!stable on a copied mapset.

### Task 6: Per-difficulty tabs with async projections, overrides, and fallback sound (Workstream D)
- **Create:**
  - `crates/dawsu-application/src/base_projection.rs` (<=450 LOC): relocate `apply_base_rules` and `shared_base_diff_projections` from `base_layer.rs` (net `-155` LOC); define osu!-native `BaseFallback { set, sound, index, volume }`; fix `BaseRule` canonical/bare lane matching (including both `from` and `to` in `ReplaceLane`); async sibling projection worker (`mpsc` + drop guard + NTFS-safe `entry.file_type()` / live `fs::metadata(&path)` fingerprint); `ActiveDiffProjection` + unmatched-object fallback cue injection.
  - `apps/native/src/diff_bar.rs` (<=300 LOC): compact 28 px per-diff bar under `strip.rs` showing `Matched · Fallback · Overrides · Orphaned`, inline fallback picker (`Inherit Base` / `Off` / standard skin or numbered mapset standard sounds + `%` volume), and one-click override actions (`Lock override`, `Reset to Base`, `Mute/Replace lane`).
- **Modify:**
  - `crates/dawsu-hitsounding/src/copy.rs` (<=15 LOC): add backward-compatible `#[serde(default)] pub index: u32` to `FallbackSound` and apply it in `copy.rs:774-784`.
  - `crates/dawsu-application/src/base_layer.rs` (net negative LOC): add `#[serde(default)] default_fallback` & `fallback_by_diff` to `SharedBaseLayer`; delegate to `base_projection.rs`; fix `base_layer.rs:881` so diffs with `fallback_applied > 0` compile and write even when `best_by_moment.is_empty()`.
  - `crates/dawsu-application/src/document.rs` & `app_playback.rs` (<=10 LOC each): wire effective `BaseFallback` into `coverage_summary()` and playback cues.
  - `apps/native/src/strip.rs` (<=25 LOC), `main.rs` (<=10 LOC), `shared_base.rs` (<=20 LOC), `timeline.rs` (<=15 LOC): replace synchronous `shared_base_diff_projections` calls with non-blocking cache poll, store canonical `lane_key` in `BaseRule` dropdowns, show tab badges, mount `diff_bar`, paint subtle object landing ticks.
- **Acceptance criteria:**
  - Switching difficulty tabs never blocks the 60 Hz UI thread on sibling disk reads.
  - `BaseRule` rules match `"Skin|..."`, `"Standard|..."`, `"File|..."`, and legacy bare names accurately.
  - Index-0 skin and numbered standard `BaseFallback` values work identically across circles, sliders, spinners, 0-base-match diffs, Preview, `Apply`, `Apply all`, and `Export` with 0 compile problems while preserving per-diff overrides.
- **Verification:**
  - Unit tests in `base_projection.rs` and `copy.rs` (circles + sliders + 0-base-match diff + override preservation + Export parity); `egui_kittest` smoke test.

### Task 7: Hitsound-only export mode completion & hardening (Workstream E)
- **Create:**
  - `crates/dawsu-application/src/export_hitsound_only.rs` (<=320 LOC): `HitsoundOnlyScope { BaseDiffAndSamples, TargetDiffsAndSamples }`, `canonicalize_target_dir` guard (rejects `..`, resolves nearest existing ancestor canonically, blocks `== mapset_root` and any subfolder inside `mapset_root` BEFORE `create_dir_all`), referenced pre-existing mapset + storyboard sample collector (case-insensitive, `check_map_path`, validated relative parent dirs, containment inside `output_dir`), and async worker returning **`JobResult::HitsoundOnlyOutput`**.
  - `apps/native/src/export_hitsound_only.rs` (<=220 LOC): Hitsound-only options section (non-blocking `FolderPicker`, actual default path hint, scope toggle, `Copy song audio`), mode-aware completion footer (`"Exported {n} files to {dir} (original mapset untouched)"`), and **"Open export folder"** button invoking `Folder::LastExport`.
- **Modify:**
  - `crates/dawsu-application/src/export_manifest.rs` (<=25 LOC): replace raw `fs::write` / `fs::copy` (`lines 272, 281, 294`) with `dawsu_foundation::safe_write::write_new`, case-insensitive song lookup, and validated subpath parent creation.
  - `crates/dawsu-application/src/export.rs` (<=25 LOC, remains net negative after Task 5) & `app_save_io.rs` (<=15 LOC): persist `hitsound_only_dir` + `hitsound_only_scope` in `ExportChoices`; normalize `BaseDiffAndSamples` (`base = true`, empty `targets`); verify against exact output-folder sample listing; expose `last_write_mode` & `last_hitsound_only_dir` on `ExportStatus`; handle `JobResult::HitsoundOnlyOutput` without calling `start_sweep` or touching mapset state.
  - `apps/native/src/export.rs` (<=25 LOC): delegate `HitsoundOnly` UI & footer to `apps/native/src/export_hitsound_only.rs`; hide Direct-only cleanup toggles.
- **Acceptance criteria:**
  - Every file in `mapset_root` remains **byte-identical** (SHA-256 verified) even when stale and pending samples exist in the mapset; zero files created/removed in `mapset_root`.
  - Non-existent `<mapset_root>/nested/hs`, `..` escapes, and Windows case-variants are rejected before `create_dir_all`.
  - Standalone export folder contains `[Hitsounds].osu` (plus optional target copies), staged mixes, all referenced pre-existing + nested (`sb/clap.wav`) + storyboard samples, and optional song audio, passing `verify_compiled_osu` / `rules::answer` standalone.
- **Verification:**
  - Integration tests in `export_hitsound_only.rs` (SHA-256 invariant, stale-sample non-sweep invariant, path-escape matrix, nested samples, 0-target `BaseDiffAndSamples`, standalone verify); `egui_kittest` modal test.

### Task 8: Extract `crates/dawsu-updater` + Background update & install on close (Workstream F)
- **Create:**
  - `crates/dawsu-updater/Cargo.toml` (`dawsu-foundation`, `serde`, `serde_json`, workspace `sha2`), `crates/dawsu-updater/AGENTS.md`, `src/lib.rs`, `src/download.rs` (`cmd.spawn()` + stderr drain + 50 ms `try_wait()` polling `cancel: &AtomicBool` with `kill()` + `wait()` + `.part` removal, streaming 64 KiB `sha2::Sha256`, seek-based `File` flat-ZIP EOCD/CD validator, cache hit reuse, old-version & `.part` pruning), `src/install.rs` (`InstallMode::{OnExitSilent, InstallAndRelaunch}`, `eligible_for_auto_install()`, Windows multi-instance guard deferring `OnExitSilent`, `StagedUpdate::cancel_relaunch()`, `strip_unc_prefix` + `ShellExecuteW` / PowerShell swap retaining exe-rename cleanup without `Start-Process` in `OnExitSilent`). Pass `current_version: &str` from `dawsu-native`.
  - `apps/native/src/update_ui.rs` (<=240 LOC): startup check -> quiet download -> auto-arm state machine (handling `TryRecvError::Disconnected`), status-bar badge (`"Update vX.Y.Z ready · installs on close"`), and `Preferences › Updates` UI relocated from `prefs.rs` (net `-80` LOC on `prefs.rs`) with opt-out toggle and `"Skip install on close"`.
- **Modify:**
  - `Cargo.toml` & `Cargo.lock` (committed together before `--locked` checks): add `"crates/dawsu-updater"`.
  - `crates/dawsu-application/tests/architecture.rs` (`workspace_source_roots`, `new_modules_keep_the_vaults_reference_boundaries`, remove `apps/native/src/updater.rs` from `LEGACY_MAX_NON_TEST_LOC`) & `apps/native/tests/architecture.rs` (add `"dawsu-updater"`).
  - `apps/native/Cargo.toml`: add `dawsu-updater`. Delete `apps/native/src/updater.rs`.
  - `crates/dawsu-application/src/lib.rs` & `app_save_io.rs` (<=10 LOC each): add `Preferences::auto_install_updates: bool` (default `true`) + `set_auto_install_updates(bool)`.
  - `apps/native/src/closing.rs` (<=20 LOC): call `update_state.cancel_relaunch()` on deferred/cancelled quit; signal download cancel flag on exit.
  - `apps/native/src/main.rs` (<=15 LOC), `prefs.rs` (net negative LOC), `status.rs` (<=15 LOC): wire `update_ui`, status badge, and `on_exit` cancel-download + `launch_if_staged`.
- **Acceptance criteria:**
  - Startup check -> quiet download -> streaming SHA-256 -> `OnExitSilent` auto-arm works when enabled and `eligible_for_auto_install()` holds; toggling off `auto_install_updates` disables downloads and disarms `OnExitSilent`.
  - Cancelling `"Quit with unsaved changes?"` or hitting `is_busy()` does not wipe `OnExitSilent`; exiting cleanly installs silently without relaunching (no `/relaunch=1`); `"Install & quit now"` still relaunches.
  - Closing mid-download kills `curl`, removes `.part`, and does not block exit; closing one of two open dawsu! windows defers `OnExitSilent` instead of force-killing the second window; dev builds never auto-overwrite themselves.
- **Verification:**
  - Unit tests in `dawsu-updater` (streaming `sha2`, seek-based ZIP check, cancel kills child + deletes `.part`, cache reuse, pruning, `OnExitSilent` vs `InstallAndRelaunch` args/scripts, `eligible_for_auto_install()` matrix, multi-instance deferral, `strip_unc_prefix`, path containment).
  - `closing::guard` unit tests; full verification gate `node tools/verify-handoff.mjs --auto`; manual Windows Inno Setup upgrade check.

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
