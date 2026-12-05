# Plan: drum map samples and drum kit sample presets (issue #129)

Status: **built.** S1 (#246), S2-S5 (#249) and FU1/FU2 (R-S1) are merged. FU1/FU2 were lost in the a1a8bc7 snapshot and restored by R-FIX-DRUMROWS (#254). The FU1 Setup-Save hunk was not re-applied: Save with samples lives in `drum_setup_presets.rs`. Issue #129 is still open. Revised after `/plan-review` (1 Critical, 7 Major folded in).
Issue: https://github.com/YogeGod/dawsu-rs/issues/129 (opened 2026-11-27, no body).

## 1. Goal and non-goals

Owner decisions from 2026-12-04:

| Part | Request | Decision |
|------|---------|----------|
| A | "create new drum maps" | **Already shipped** in `b2ef627` (2026-12-02): Drum Map Setup has New, Copy, Load and Export ([apps/native/src/drum_setup.rs:271](../../apps/native/src/drum_setup.rs)), covered by `smoke_tests/drum_map_setup.rs:84`. No work. Comment on the issue after the merge. |
| B | "import custom samples with a drum map" | Keep an imported map's embedded samples in the app-data library as a sample preset. Copy them into a mapset only when the user applies them, and write them only on Save. |
| C | "sample presets + create presets" | **Drum kit sample presets.** A named set of samples, one per drum slot. The user can apply a preset from Drum Map Setup, or save the current kit's samples as a new preset. |

Goals:
- G1. Both import buttons keep a `.dawsudrum` file's samples as a sample preset: Drums panel "Import…" and Drum Map Setup "Load". Today both drop them.
- G2. Drum Map Setup lists the presets that fit the active map. **Apply** stages their samples into the open mapset in one undo step.
- G3. **Save samples as preset** stores the current rows' custom samples as a new preset.
- G4. **Export** can include a preset's samples, so a map and its samples round-trip.

Non-goals:
- No hit placement and no generation (osu! RC). A preset only swaps sample files on lanes the user already has.
- No new file format. A preset **is** a `.dawsudrum` file (existing codec, [drums_io.rs](../../crates/dawsu-hitsounding/src/drums_io.rs)).
- No hitsound Sound sets work (F056–F058).
- No per-sample editor (trim, gain), and no cap on total disk use (the list shows sizes instead). Skipped; add them when users ask.

## 2. Current state

- **The codec carries samples.** `DrumMap.audio: Vec<DrumAudio { lane, slot, bytes }>` ([drums.rs:30, :62](../../crates/dawsu-hitsounding/src/drums.rs)). `validate` limits a map to 512 audio entries, 32 MiB per entry and 64 MiB in total, **one entry per lane key** ("has audio twice"), and names of at most 128 UTF-16 units (drums.rs:104-106, :145-191). The file cap is `MAX_DAWSUDRUM_BYTES = 96 MiB` (drums_io.rs:111).
- **Every app path strips the samples.** See [drum_library.rs:91, :185, :294, :597, :607](../../crates/dawsu-application/src/drum_library.rs) and [drum_view.rs:341, :361](../../crates/dawsu-application/src/drum_view.rs), all from `b2ef627`, with no recorded decision. **The strip in `parse_drum_file` must stay.** `DrumView::load` (drum_view.rs:384) puts the parsed map into `mapsets`. `persist_per_diff` (drum_view.rs:194-232) then writes `write_dawsudrum(&kit.preset)` into the session file synchronously through `set_saved_drum_map` (app_drum_vst.rs:89). Audio there would be up to about 96 MB, rewritten on every edit.
- **Import entry points:** `DrumView::load` (Drums panel, apps/native/src/drums.rs:527) and `load_into_library_and_sync` (Drum Map Setup, drum_setup.rs:287). Both are synchronous today.
- **Export:** `export_map_to_path` (drum_library.rs:510-536).
- **Lane sample swap:** `replace_lane_sample` ([app_editing.rs:859-988](../../crates/dawsu-application/src/app_editing.rs)) has the busy/stroke guard and the active-lane guard. It finds alias members via `members_for_row(self.active_lane)` (:873-883), stages via `lane_edit::stage_sample_source(&Path)` ([lane_edit.rs:640](../../crates/dawsu-application/src/lane_edit.rs)), `layers::create_backing` and `pending.add`. At the end it sets `active_lane`, `status` and `sync_audio()` (:982-986). `dawsu_audio::decode_bytes(bytes, ext)` exists (dawsu-audio/src/decode.rs:30).
- **Slots:** `create_new` writes `slot: None` on every row (drum_library.rs:230), and `assign_row` never sets a slot. Built-in maps use `BeatmapFile|…` keys, and starter rows use `Skin|…`. The slot-aware row→lane resolver is at drum_view.rs:800-810.
- **Default samples:** `layers::create` copies bundled osu! defaults (`default_sounds::path`) into **File**-backed lanes (layers.rs:27-35). Skipping only `LaneSource::Skin` is not enough to keep CC BY-NC audio out.
- **History:** `begin` nests and keeps the outer label (history.rs:93-105). `cancel` restores only the composer, not `pending` claims (history.rs:180).
- **Size caps:** `drum_view.rs` is 1252 non-test LOC (ratchet 1260), `app_editing.rs` 1010 (1051), `async_jobs.rs` 868 (887) ([tests/architecture.rs](../../crates/dawsu-application/tests/architecture.rs)). AGENTS.md forbids growing a file over 800 LOC for new features, so new code goes into new modules. drum_view.rs gains only one delegating variant.

## 3. Design

A **sample preset** is a `.dawsudrum` file stored at `<data_root>/drum-maps/sample-presets/<guid>.dawsudrum`. Its `name` is the preset name. Its `rows` hold one row per sample (name and effective slot; `lane = None`), and its `audio` holds the bytes, one entry per lane key.

**Effective slot of a row:** `row.slot`, or else the logical slot of the lane the row resolves to (`lane_slot(lane)`, or else the lane itself). Keys are compared as `SampleIdentity` (via `read_sample_file_name` on the part after `|`, with `File` names case-insensitive), so `Skin|drum-hitnormal` matches `BeatmapFile|drum-hitnormal.wav`. Rows resolve to lanes through the slot-aware resolver at drum_view.rs:800, so a second Apply still finds the numbered lane. A preset is listed when it shares at least one effective slot with the active map.

```mermaid
flowchart LR
  F[".dawsudrum with audio"] -->|"Import / Load (worker)"| I["import_drum_file"]
  I -->|"rows, audio stripped"| L["drum-maps/&lt;id&gt;.dawsudrum"]
  I -->|"audio, dedup by hash"| P["drum-maps/sample-presets/&lt;guid&gt;.dawsudrum"]
  P -->|"light index: name, slots, size; no base64 decode"| UI["Drum Map Setup: Sample presets"]
  UI -->|"Apply + token"| W["worker: read, sniff, decode_bytes, transcode"]
  W -->|"Vec&lt;(row, StagedSample)&gt;"| R["UI: token check, replace_lane_with_staged per row, one undo step"]
  R --> PD["document.pending (written on Save)"]
  UI -->|"Save samples as preset (worker)"| S["skip Skin + default-hash lanes, one entry per lane"] --> P
  UI -->|"Export with samples (worker)"| E["audio lanes rewritten to exported rows"]
```

Key choices:
1. **`kit.preset.audio` is always empty.** `parse_drum_file` keeps stripping. A new `parse_drum_file_with_audio(path) -> (DrumMap, Vec<DrumAudio>)` splits the audio off. Both import entry points go through one `import_drum_file(path)` on a worker. It saves the template (no audio) and the preset (name built via `truncate_utf16` then `unique_name`; deduplicated by sha256 over the sorted `(slot, bytes)` list). `persist_per_diff` gets `debug_assert!(kit.preset.audio.is_empty())`.
2. **No base64 on the UI thread.** The preset index uses a light serde struct that reads only `Name`, `Rows[].SlotKey` and file size. It never decodes audio. It is rebuilt on a worker after every preset write, import or delete. Import, Apply, Save-as and Export run on one worker channel in a new `drum_preset_jobs.rs` (not async_jobs.rs, which is near its cap). Each job is registered in `AsyncJobsState::is_active` and in the close guard. `pending.add` and `create_backing` disk I/O stay on the UI thread, as single replace does today (about 12 slots; not measured beyond that).
3. **The Apply core.** `stage_sample_bytes(ext, bytes) -> StagedSample { ext, bytes, clip, display_name }` is shared with `stage_sample_source`, using `decode_bytes` and `encode_clip_wav16` (flac/mp3 → WAV, as today). Extract `pub(crate) fn replace_lane_with_staged(&mut self, lane_row: usize, staged: StagedSample) -> Result<SampleIdentity, String>`. It takes members from `members_for_row(lane_row)` and never touches `active_lane`, `status` or `sync_audio`. Public `replace_lane_sample` keeps both guards, stages from its path, calls the core, and then sets `active_lane`/`status`/`sync_audio` as it does today. **No temp files.**
4. **Apply semantics: partial apply, like `drop_samples`.**
   1. The UI captures `(expected_map, document generation, history.version())`.
   2. The worker decodes every slot. A slot that fails to decode is refused before any change.
   3. On receipt, the UI refuses with "The map changed while the preset loaded. Apply again." if the token differs, or if `busy || is_stroke_open()`.
   4. Inside `history.begin("Apply sample preset")`, the UI calls `replace_lane_with_staged` for each matched row. A row that fails (for example a slider lane) is named and skipped. Then the UI always commits, restores the active lane, and calls `sync_audio` once.
   5. The status reads "Applied N of M samples. Skipped: …".
   6. One Undo reverts everything. Stale pending claims are harmless, because Save writes only played files (pending.rs:1-5; S2 verifies this with a test).
   7. Re-applying allocates new numbered files, which is acceptable for the same reason.
5. **Save as preset** reads each assigned row lane's bytes (pending first, else the mapset file via `safe_child`) on a worker. It skips `Skin` lanes **and** any lane whose bytes match the sha256 of a bundled `default_sounds` entry (bundle feature) or a file in the configured default-samples folder, and names them. It keeps one entry per resolved lane (alias rows). It refuses with "No custom samples to save." when nothing is left.
6. **Export with samples** rewrites each audio entry's `lane` to the exported map's matching row lane, keeps one entry per lane, and maps `validate`/`TooLarge` errors to plain messages (for example "A sample is over 32 MB."). A UI note says shared samples must be the user's to share.
7. **IDs from the UI** go through `is_valid_guid` before any path join, as `library_file` does (drum_library.rs:391). Slot keys are never used as paths. Presets are capped at 256.

drum_view.rs gains one variant, `DrumMapAction::Preset(PresetAction)`, plus one delegating arm (about +3 LOC). The logic lives in `drum_sample_presets.rs` (store and index), `drum_preset_jobs.rs` (worker and tokens) and `drum_view_presets.rs` (actions), plus `apps/native/src/drum_setup_presets.rs` (UI).

## 4. Tasks (each is one queue slice, in order)

**S1. Preset store and import split (application, no UI).**
- Add `drum_sample_presets.rs` with `save_preset`, `read_preset`, `delete_preset` (GUID-checked), a light `list`, the cap of 256 and hash deduplication.
- Add `parse_drum_file_with_audio`, and `import_drum_file` used by both `DrumView::load` and `load_into_library_and_sync`. It runs synchronously in S1; S2 moves it onto the worker.
- Accept and test:
  - (a) import via `load` with a 2-audio fixture → `saved_drum_map().0` has no audio and 1 preset exists
  - (b) the same via `load_into_library_and_sync`
  - (c) `read_preset` returns both `DrumAudio` byte-for-byte
  - (d) no audio means no preset
  - (e) a corrupt preset file is skipped by `list`
  - (f) a 128-character map name imports
  - (g) re-importing the same file creates no second preset
  - (h) `list` over 20 seeded 5 MB presets does no base64 decode (decode counter or under 200 ms)
- Verify: `cargo nextest run -p dawsu-application drum_sample_presets` (temp data root under `%TEMP%/dawsu-headless/<pid>`, as in `3e87598`).

**S2. Worker jobs and Apply.**
- Add `stage_sample_bytes`, `sniff_audio_ext` (`RIFF`→wav, `OggS`→ogg, `fLaC`→flac, `ID3`/MPEG sync→mp3, anything else refused), `replace_lane_with_staged`, `drum_preset_jobs.rs`, `PresetAction::{Refresh, Apply{id}}`, the effective-slot matcher, and move import onto the worker.
- Accept and test:
  - two slots replaced, then one Undo
  - the active lane is unchanged when it is a third lane
  - a New Map kit (no slots) matches a preset saved from it
  - `Skin|drum-hitnormal` matches `BeatmapFile|drum-hitnormal.wav`
  - a second Apply works
  - an alias row
  - a slider row is skipped and named
  - a corrupt WAV with a valid `RIFF` header in slot 2 of 3 is refused before any change
  - a stale token (difficulty switched) is refused, with nothing pending and the history unchanged
  - the mapset dir is unchanged before Save
  - Undo then Save leaves the mapset dir unchanged
  - the existing `replace_lane_sample` tests are untouched and green (tests/project_workflow_a.rs:1546, :1862; tests/lane_selection.rs:154; sound_sets.rs:1933)
- Verify: `cargo nextest run -p dawsu-application`.

**S3. Save samples as preset.**
- Add `PresetAction::SaveAs{name}` on the worker.
- Accept and test:
  - a skin-only kit, and a kit with a numbered default layer (`add_numbered_layer`), both give "No custom samples to save."
  - an alias kit saves one entry per lane
  - the name is made unique
  - a wav/ogg round-trip (Save, then Apply on a second copied map, then Save) is byte-identical (mp3 becomes WAV by design)
- Verify: `cargo nextest run -p dawsu-application drum_view_presets`.

**S4. Drum Map Setup UI.**
- Add `drum_setup_presets.rs` with a "Sample presets" section:
  - a list filtered by shared slots, with the size of each preset
  - **Apply**
  - **Save samples as preset…** (name field)
  - **Delete** (confirm)
  - a spinner while a job runs
- Labels follow DECISIONS.md P2-02 plain-label style.
- Accept: a headless smoke test seeds a preset, opens Drum Map Setup, clicks Apply, polls until the job finishes, and asserts the status line. No file read happens in `update`.
- Verify: `cargo nextest run -p dawsu-native drum_map_setup`, then a manual GUI check on a copied map (owner).

**S5. Export with samples.**
- Add an "Include samples from preset: [picker]" option to Export, on the worker, with audio lanes rewritten to the exported rows.
- Accept and test: an application-level export → import round-trip (rows and audio byte-for-byte), and a plain message for a map over the limits.
- Verify: `cargo nextest run -p dawsu-application drum_sample_presets`, then the full gate `node tools/verify-handoff.mjs --auto` and `/ready-review` on the PR.

Each slice ends green on `cargo clippy -p dawsu-application -p dawsu-native --all-targets -- -D warnings` and `cargo nextest run -p dawsu-application --test architecture`.

## 5. Risks and mitigations

| Risk | Mitigation |
|------|-----------|
| Audio leaks into the session file or into templates | `parse_drum_file` keeps stripping, there is a `debug_assert!` in `persist_per_diff`, and S1 tests (a) and (b) cover it. |
| Large presets block the UI or fill RAM | The light index never decodes. Bytes move only on the worker. Only `pending.add` I/O stays on the UI thread. |
| CC BY-NC default samples leak into presets or exports | Save-as skips `Skin` lanes and lanes whose hash matches a default sample (S3 test with a numbered default layer). Export uses preset audio only. |
| Apply lands on the wrong map | Token check (map, generation, history version) plus a busy/stroke check on receipt (S2 test). |
| Partial apply | This is the intended behaviour, as in `drop_samples`. Failures are named, and one Undo reverts everything. Pending claims left by Undo are never written (S2 test). |
| Codec limits (one entry per lane, 32/64 MiB, 128-unit names) | Deduplicate by lane, `truncate_utf16`, and plain error messages (S1, S3, S5 tests). |
| Path injection from UI ids or slot keys | `is_valid_guid` before every join. Slot keys are never used as paths. |
| LOC ratchets | New modules only. drum_view.rs grows about 3 LOC. The architecture test runs every slice. |
| Duplicate presets from repeated imports | sha256 deduplication (S1 test g). |

## 6. Open assumptions

1. No new file format. A preset row with `lane = None` passes `write_dawsudrum` (the first S1 test checks this).
2. `decode_bytes(bytes, Some(ext))` handles the old app's real `.dawsudrum` audio (assumed wav/ogg/mp3; not run against a real file).
3. Save writes only played pending files (pending.rs:1-5 module doc; S2 adds the Undo-then-Save test to prove it).
4. The old app restores audio by lane key (inferred from the codec). S5's lane rewrite follows that.
5. Line counts come from awk up to the first `#[cfg(test)]`; the architecture test is the authority.
6. Part A needs no work. Close it in an issue comment after the merge.
