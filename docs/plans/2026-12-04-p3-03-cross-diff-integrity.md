# P3-03: Cross-difficulty integrity diagnostics and Import Master HS (plan)

Status: **draft, awaiting owner decisions (section 6) and approval, then `/plan-review`.** No code changes yet. Not yet registered in the Ravenseat plan register (the drafting agent was limited to this one file).
Date: 2026-12-04. Baseline: `main` @ `a695531`. Ledger: `roadmap-tasks.json` P3-03 (`passes: false`, no acceptance criteria yet; this plan supplies them).
Spec source: vault `research/dawsu-rs Polish Manifesto & Master Engineering Roadmap (Claude Code Edition).md` §8 FEAT-04, "Cross-Difficulty Integrity Diagnostics & Reconciliation" (L405-407), plus the header badge (L396) and the Master-row arrows (L394).
Depends on: **P3-02 S1-S3 merged** (plan `docs/plans/2026-12-04-p3-02-mapset-overview.md`, section 8 wins). Slice S1 below does not depend on P3-02 and can start now.

## 1. Goal and non-goals

**Goal.** In the Mapset overview, each difficulty shows how its hitsounds compare with a **master** difficulty, and the mapper can pull the master's hitsounds into it through a reviewed, backed-up write:
- **Missing** (manifesto: faint red line on the child row, `▼` on the master row): a child object that does not play a sound the master plays at that time.
- **Extra** (manifesto "Orphaned", yellow hollow `◇`; naming is OD2): a child object that plays a sound the master does not play there.
- **Clean** (`✓`): nothing would change if the master's hitsounds were imported.
- **Import master hitsounds…** on a child row: opens the existing Copy review, master as source, that child pre-ticked. Nothing is written until the mapper applies the review. A backup is made first.

**Product guardrail (osu! RC, AGENTS.md guardrail 2).** Diagnostics only *report*. Import only *copies the mapper's own master hitsounds* onto objects the child already has, as an explicit, reviewed user action. It never creates, moves or deletes a hit object and never invents a sound (section 3.5).

**Non-goals.**
- Generating, placing or "fixing" hits automatically. There is no auto-fix button.
- Slider body sounds (slide, whistle loop, ticks) and storyboard samples in the diagnostics. Import may still copy body sounds (Copy default `copy_body_hitsounds: true`, `copy.rs:231`); the Copy review shows those writes.
- *Apply Global Blend*, timing/kiai/bookmark consistency across difficulties, BPM/meter labels on the Song row, a menu entry for Import (all proposed for deferral in OD6).
- Persisting the chosen master (OD1).
- A new Copy engine mode (OD4 option C).
- Markers in the editor timeline (`apps/native/src/timeline.rs` is at its 1950 cap).
- Taiko, catch and mania difficulties: decompile refuses them (`crates/dawsu-hitsounding/src/rules.rs:139-141`), so their rows show "not checked".

## 2. Current state (verified 2026-12-04 on `a695531`)

### 2.1 "Orphaned" already means three different things
| Where | Meaning |
|---|---|
| `crates/dawsu-application/src/problems.rs:28-40` (`orphaned_hit_times`), shown by `apps/native/src/diagnostics.rs:76-77` | a hit with **no object** in this difficulty |
| `crates/dawsu-application/src/document.rs:188-220` (`coverage_summary`), `apps/native/src/coverage.rs:19,37,161` | same: hits on no object, vs "empty" objects with no hit |
| `crates/dawsu-application/src/base_layer.rs:438-460` (`project_counts_for_hitsounds`), shown at `apps/native/src/shared_base.rs:155,183` | a **Shared Base** moment that lands on no object of this difficulty |

The manifesto's cross-difficulty "Orphaned" would be a fourth meaning. See OD2.

### 2.2 Copy engine (the reconciliation engine)
- Public entry: `copy_hitsounds(source, source_file, targets, folder_files, options, cancel, progress) -> CopyOutcome` (`crates/dawsu-hitsounding/src/copy.rs:326-338`). `TargetPlan` carries `expected_hitsounds` (the target's planned hitsounds), `problems`, `moments` (P3-01 per-source-moment outcomes) and counts (`copy.rs:275-301`).
- `plan_target` decompiles the target itself and only rewrites **existing** target moments: `before = to.moments()` (`copy.rs:529`), each matched moment is set with `set_moment` (`copy.rs:768-783`). Unmatched target moments are cleared to a hitnormal under `OverwriteEverything` and left alone under `OverwriteOnlyDefined` (`copy.rs:659-671`).
- Pile-ups: several source moments with repeated lanes or different gains on one target moment are **skipped** and reported as a `SaveProblem` "needs a sample mix" (`copy.rs:611-616`). The application then stages a rendered mix file for them (`crates/dawsu-application/src/output.rs:2141-2165`). Compile can add its own `NeedsSampleMix` problems (`crates/dawsu-hitsounding/src/compile.rs:42-60`). **Consequence:** after Import, such a moment plays one mix file in the child, not the master's separate lanes. A plain lane-by-lane comparison would report it as different forever. Section 3.1 handles this.
- Matching: `match_moments` in `crates/dawsu-hitsounding/src/copy/matching.rs:97-131` (nearest time, half-to-even rounding, default 5 ms; `CopyOptions::default()` at `copy.rs:222-248`).
- `CopyOptions` derives `PartialEq` (`copy.rs:169`), so two option sets can be compared in a test.
- What a lane really plays: `Lane::plays_as` (`crates/dawsu-hitsounding/src/model.rs:39-50`), and `rules::resolve_one(&model::legacy_sample(id), folder_files)` (`rules.rs:172`, `model.rs:855`; both `pub(crate)`, used by Copy's silent check at `copy.rs:558`). Two custom indexes that fall back to the same skin sound play the same sound.
- Characterisation: `crates/dawsu-hitsounding/tests/copy_snapshot.rs` pins Copy output on save-pack pairs, including the real pair `owner/catalyst-hitsound-diff.osu` -> `owner/catalyst-impetus-std.osu` (`:67`, `:71-74`).

### 2.3 Application Copy flow and write safety
- `Application::copy_hitsounds(targets, options)` (`crates/dawsu-application/src/app_save_io.rs:2599-2612`) always uses the **open document as the source** (`review_job`), edits included.
- `output::copy_after` refuses a source that is also a target and targets outside the mapset folder (`output.rs:2066-2073`). The plan is labelled "Copy hitsounds" and never marks a target for HS mode (`hs_mode_targets: Vec::new()`, `output.rs:2123`).
- `apply_output` writes only if the source document and its history version are unchanged since the review (`app_save_io.rs:2627-2643`). It writes through `WritePlan::apply`, which keeps backups (`BackupPolicy::new(backups, 20)`, `output.rs:1646-1650`) and restores already-written targets when a later one fails (`output.rs:1675-1700`). Backups go to `<data_root>/backups` (`app_save_io.rs:2623-2625`).
- Compile reports hits with no object as `ProblemKind::NoObject` instead of creating an object (`compile.rs:46-47`, `:86`).
- The review modal is `draw_output_review` in `apps/native/src/prompts.rs:157`, shown while `app.output_review()` is set (`prompts.rs:321-336`).

### 2.4 Native Copy dialog
- `CopyDialog::start(scene)` lists the other difficulties, none ticked (`apps/native/src/copy_dialog.rs:103-107`). `keep_unmatched` selects `OverwriteOnlyDefined` (`:139`, labels `:217-220`). The dialog closes itself when the open document is no longer its source (`:169-172`).
- Opened from `apps/native/src/lib.rs:865` and `:1036`.

### 2.5 Master detection
- `is_hs_version_name(version, has_objects)` and `is_osu_hs_diff(path)` (`crates/dawsu-application/src/desktop_services.rs:17-25`, `:27`). An empty difficulty with a name counts as a hitsound difficulty. No "master" flag exists anywhere.
- P3-02 pins the `[Hitsounds]` row first with a gold border and leaves "is it the master?" to P3-03/P3-04 (P3-02 §3.1 order, §7.3).

### 2.6 What P3-02 provides (from its plan, not yet in code)
These are design facts from `docs/plans/2026-12-04-p3-02-mapset-overview.md` §8, not verified code. S2 re-verifies them against the merged code.
- `crates/dawsu-application/src/mapset_overview.rs`: `DiffSummary { path, version, …, status, is_hs, hits: Vec<(f64, u8)>, stamp, revision, source: Disk | Memory, stale }` and `MapsetOverview { folder, overview_generation, revision, rows, song }`, stored in `AsyncJobsState` (§8.3 S1, M1). `DiffSummary` keeps only `(time, volume)`, so **P3-03 must extend the row with what it needs**.
- A worker job with triggers on open, sibling change, Save and Output completion, a `rerun_requested` bit, and a 300 ms debounced in-memory row for the open difficulty (§3.1, M3-M5).
- No jobs run while the panel is hidden (§8.2 item 6).
- Native `apps/native/src/mapset_overview.rs`: one texture per row keyed `(path, revision, duration bits, TEX_W)` (M2). This key does **not** change when only the master changes, so P3-03 adds to it. Click semantics: single click highlights, double-click opens (OD4 of P3-02); `Ask::Seek` / `Ask::Open(path, ms)` with `pending_centre` (M8).
- Items P3-02 handed to P3-03: BPM/meter labels (§8.2 item 7); per-difficulty timing/bookmark/kiai differences (§7.4); whether `[Hitsounds]` is the master (§7.3). See OD1 and OD6.

### 2.7 Size limits (`crates/dawsu-application/tests/architecture.rs:16-60`)
- New files: 800 non-test LOC. Legacy ceilings are the listed value + 25.
- Approximate headroom (line counts up to the first `#[cfg(test)]`, not the real `non_test_loc`; S2 measures it with the test):
  - `crates/dawsu-application/src/lib.rs`: ceiling 1224. P3-02 M1 says about 1 line is left, and P3-02 spends it. **P3-03 adds no line here.**
  - `crates/dawsu-application/src/async_jobs.rs`: ceiling 887, about 871 lines before tests. Not touched.
  - `crates/dawsu-hitsounding/src/copy.rs`: ceiling 1048, about 1030 lines before tests. **Not touched** (S1 uses only its public API).
  - `apps/native/src/lib.rs`: ceiling 1460, 1446 lines total today, and P3-02 adds about 10. **P3-03 adds at most 2 lines.**
  - `apps/native/src/copy_dialog.rs`: about 304 lines before tests. Room for about 25.
  - `crates/dawsu-hitsounding/src/lib.rs`: 32 lines. One `pub mod` line.
- There is no `crates/dawsu-hitsounding/AGENTS.md`; the crate's rules come from the root `AGENTS.md` and the workspace architecture test.

### 2.8 Tests and fixtures
- `egui_kittest` harness: `apps/native/src/smoke_tests/mod.rs` (`build_harness` :158, `copy_fixture_map` :163, `copy_synthetic_multi_diff` :173). P3-02 S2 adds a synthetic 4-difficulty mapset writer.
- `apps/native/src/smoke_tests/export_copy.rs` already drives Copy and its review.

## 3. Design

```mermaid
flowchart TD
  T["P3-02 overview job: rows read / open row rebuilt from memory"] --> K{"master chosen? (OD1)"}
  K -->|no| N["rows: integrity = NoMaster"]
  K -->|yes| D["worker: integrity::check(master, child) per changed pair"]
  D -->|"copy_hitsounds dry run with import_options()"| P["TargetPlan.expected_hitsounds + problems"]
  P -->|"compare with child's own decompile, by what each lane plays"| R["IntegrityReport: Missing / Extra / VolumeOnly / not checked"]
  R --> S["poll: store on rows, bump integrity_revision + view_revision"]
  S --> UI["native: badge per row, markers baked into row textures, master picker, findings list"]
  UI -->|"Import master hitsounds…"| I{"master open?"}
  I -->|no| O["request_open(master) (save prompt if dirty), keep PendingImport"]
  O --> C
  I -->|yes| C["CopyDialog::start_import(targets ticked, import_options())"]
  C --> V["existing Copy review (prompts.rs) -> Apply -> WritePlan::apply (backups, rollback)"]
  V -->|"Output completion triggers overview refresh (P3-02 M5)"| T
```

### 3.1 Definition: a finding is what Import would change
A plain lane comparison cannot work because Copy turns pile-ups into one rendered mix file (section 2.2). So the diagnostics **are a dry run of the Import itself**:

1. Run `copy::copy_hitsounds(master, master_file, &[child_file], folder_files, &import_options(), cancel, …)`. This is pure: no I/O, no mix rendering.
2. Decompile the child file the same way (`decompile(child_file, folder_files, …)`). Copy decompiles the target the same way internally (`copy.rs:517-521`), so moment *i* of the child and moment *i* of `expected_hitsounds` are the same object edge. If the moment counts differ, the row is "not checked" (never a wrong finding).
3. For every child moment on an object (`place != NoObject`):
   - Skip it, counting it as **not checked**, when the plan has a `SaveProblem` at that time and place (pile-up needing a mix, or a compile problem). After a real Import those moments play a mix file, which the next dry run skips again, so they never show as findings forever.
   - Otherwise compare **what each lane plays** (via `rules::resolve_one`, file names compared case-insensitively with `/` separators):
     - `add` = played by expected, not by current -> **Missing**;
     - `remove` = played by current, not by expected -> **Extra**;
     - both empty but the volume differs -> **VolumeOnly** (OD3).
4. Master moments that land on no child object produce nothing. An easier difficulty has fewer objects, and that is not a discrepancy.
5. **Coverage, so a ✓ is never empty.** Count the child's object moments (`child_objects`) and those that received at least one master moment (`covered`: distinct target times among `Matched` / `DisplacedByLaterMoment` outcomes in `TargetPlan.moments`, P3-01's `MomentReport`).
   - `covered == 0` means **nothing to compare**, never clean. This covers an object-less master and every master moment lying outside 5 ms. It follows the P3-01 owner ruling: no green when nothing matched.
   - `uncovered = child_objects - covered` is reported as "N objects the master has no sound for" (OD3 decides whether it counts against ✓; the recommendation is yes).
   - Import cannot fix uncovered objects under "Keep unmatched hits", so they stay flagged until the master gets those sounds. That is honest: the master is incomplete.

Because the definition is the Import's own plan, "Import, then check" is clean by construction for every moment it can write (test `import_then_check_is_clean`). The badge counts what Import would change with the import options (OD4), and nothing else.

`import_options()` = `CopyOptions { mode: OverwriteOnlyDefined, ..CopyOptions::default() }` (OD4 option A). With it, ticks, slides and storyboard samples stay off (`copy.rs:232-237`), so Import adds no `[Events]` lines.

### 3.2 Domain, pure: `crates/dawsu-hitsounding/src/integrity.rs` (new, about 250 LOC)
```rust
pub fn import_options() -> CopyOptions;
pub enum FindingKind { Missing, Extra, MissingAndExtra, VolumeOnly }
pub struct Finding { pub time: SongTime, pub place: Place, pub kind: FindingKind,
                     pub add: Vec<SampleIdentity>, pub remove: Vec<SampleIdentity>,
                     pub volume: Option<(i32, i32)> } // (current, expected)
pub struct IntegrityReport { pub findings: Vec<Finding>, pub missing: usize, pub extra: usize,
                             pub volume_only: usize, pub not_checked: usize, pub compared: usize,
                             pub child_objects: usize, pub covered: usize }
impl IntegrityReport { pub fn is_clean(&self) -> bool; pub fn nothing_to_compare(&self) -> bool;
                       pub fn uncovered(&self) -> usize; pub fn discrepancies(&self) -> usize }
pub enum IntegrityOutcome { Report(IntegrityReport), UnsupportedMode { mode: i32 }, Refused(String), Cancelled }
pub fn check(master: &Hitsounds, master_file: &OsuFile, child_file: &OsuFile,
             folder_files: &[String], options: &CopyOptions, cancel: &dyn Fn() -> bool) -> IntegrityOutcome;
```
- `is_clean()` is true only when `covered > 0`, `missing + extra` is 0, and `uncovered()` is 0. Under OD3 B, `volume_only` must also be 0. Under OD3 C (uncovered not counted), the `uncovered()` condition is dropped.
- `nothing_to_compare()` is `covered == 0`.
- `discrepancies()` counts **moments** with Missing or Extra, each moment once. The amber badge shows this number.
- `lib.rs` gets `pub mod integrity;`. `copy.rs` and `copy/matching.rs` are unchanged.

### 3.3 Application: `crates/dawsu-application/src/mapset_overview/integrity.rs` (new submodule, about 300 LOC)
- It is declared as `mod integrity;` inside P3-02's `mapset_overview.rs`, so `lib.rs` gains no line. Native gets types through the existing `pub use mapset_overview::{…}` list. If that list cannot take more names without a new line, S2 moves one existing re-export first (section 4, S2 step 0).
- **Master pick** (`pick_master(rows, user_pick) -> MasterPick`, pure):
  - the user's pick, while its path is still a row;
  - else exactly one row with `is_hs` **and at least one sounding moment** -> `Auto(path)`. `is_hs_version_name` also accepts any named difficulty with no objects (`desktop_services.rs:17-24`), and such a difficulty cannot be a master;
  - two or more -> `Ambiguous(paths)`;
  - none -> `None`.
  - Ambiguous and None show no findings until the user picks (OD1).
  - The pick is session-only state in `MapsetOverview`, cleared when the folder changes.
- **Row state:** each `DiffSummary` gains `integrity: RowIntegrity`, one of:
  - `Master`;
  - `Pending`;
  - `NoMaster`;
  - `NotChecked(reason)`: unsupported mode, unreadable file, refused plan, open difficulty unsaved;
  - `Report(Arc<IntegrityReport>)`.

  Each row also keeps `Arc<OsuFile>` from its disk read, so a master change does not re-read children.
- **When it runs:** as the last step of the P3-02 overview worker job, never in `update`.
  - Per child, the result is cached under `(master_key, child stamp)`. `master_key` is the master's path plus its disk stamp, or its `history_version` when it is the open document.
  - Only pairs whose key changed are re-checked. A master edit re-checks every child after P3-02's 300 ms debounce. A child edit re-checks that child only.
- **Open master with unsaved edits:** the check uses the in-memory `Hitsounds` (a cheap clone, since moments are `Arc`-backed, `model.rs:64-67`) and `document.file`. This is the same source the real Copy uses (`app_save_io.rs:2606`).
- **Open child with unsaved edits:** `NotChecked("Save to compare with the master")`. Import copies onto the saved file (Copy reads targets from disk, `output.rs:2077`), so comparing memory would disagree with Import.
- **Publishing:** results go into the same store as the rows when they come from the same job (no extra bump). A master-only re-check publishes **one** `view_revision` bump and raises `integrity_revision`.
- **Accessors**, in an `impl Application` block in the submodule:
  - `mapset_master() -> &MasterPick`;
  - `set_mapset_master(path)`: bumps `view_revision` and requests a re-check;
  - `mapset_integrity_revision()`.
- While the panel is hidden, nothing runs (P3-02 §8.2 item 6). Rows show `Pending` when it is shown again.

### 3.4 Native: `apps/native/src/mapset_integrity.rs` (new, about 400 LOC)
- **Badge**, in each row header after the version label:
  - `✓` in the success color for clean;
  - an amber count for `discrepancies() + uncovered()`;
  - `♛` for the master row;
  - an amber `?` for nothing to compare ("The master has no sounds within 5 ms of this difficulty's objects");
  - `–` for `NoMaster` / `NotChecked`;
  - `…` for `Pending`.

  The tooltip says, for example: "Master covers 118 of 120 objects · 12 missing · 3 extra · 4 volume only · 2 not checked (need a sample mix) — compared with [Hitsounds]". Every state has text, never color alone. Each badge sets `widget_info` with that text for the smoke tests.
- **Master picker:** a small combo in the master row's header ("Master: [Hitsounds] ▾"), listing every standard-mode row. It is shown with an amber "Pick a master" when `Ambiguous` or `None`. Choosing calls `set_mapset_master`. This changes no file.
- **Markers, baked into the existing row textures** (P3-02 keeps one quad per row):
  - `paint_child_markers(&mut ColorImage, &IntegrityReport, duration_ms)`, pure: a 1 px faint red full-height column per Missing time, and a yellow hollow diamond outline per Extra time (drawn over the hit diamond);
  - `paint_master_arrows(&mut ColorImage, missing_times_union, duration_ms)`, pure: a small red `▼` in the top 6 px of the **master's own row** at every time any child misses. The Song row (waveform) is not touched.
  - The P3-02 texture key gains `integrity_revision`, so only rows whose report or master changed re-upload.
- **Findings list:** clicking the amber badge opens a popup listing findings in time order: time, kind, and the sounds added or removed in plain names. It uses `ScrollArea::show_rows`, capped at 2,000 rows.
  - On the open difficulty, a click on a finding -> `Ask::Seek(ms)`.
  - On another difficulty, clicks follow P3-02's OD4:
    - a single click selects the finding and highlights that row;
    - a double-click -> `Ask::Open(path, ms)`, reusing P3-02's open-and-centre path with its save prompt and `pending_centre`.
- **Import button:** `Import master hitsounds…` in each child row header with `discrepancies() > 0`. The master row header gets `Import into all flagged (N)…`, ticking only children whose report has discrepancies. Both emit `ImportAsk { master, targets }`.
- **`drive_import(app, copy: &mut CopyDialog, pending: &mut Option<PendingImport>, scene)`**, called once per frame from P3-02's overview call. The aim is **0 new lines** in `lib.rs`: `&mut self.copy` is passed into the existing call. At most 2 lines if the call cannot take it.
  - master is the open document -> `*copy = CopyDialog::start_import(scene, &targets)`;
  - otherwise `app.request_open(master)` and keep `PendingImport { master, targets }`. A dirty map gets the existing save prompt (`app_save_io.rs:998-1003`). When the busy check makes `request_open` return silently (`:999-1000`), show the P3-02 "Busy — try again in a moment" toast and drop the pending import;
  - each frame: when the open document path equals `pending.master`, open the dialog and clear it. Clear it on save-prompt cancel, open failure, or another path opening (same rules as P3-02 `pending_centre`, M8).
  - Targets are **paths**, never row indices, so a re-sort cannot change them.
- **`CopyDialog::start_import(scene, targets)`** in `copy_dialog.rs` (about +20 lines):
  - the listed targets pre-ticked;
  - `keep_unmatched = true`. Every other field stays at `CopyDialog::default()` (`copy_dialog.rs:48-78`): `ticks`, `slides`, `storyboard` and `mute` are false.
    - So although `slider_audio()` turns true once `keep_unmatched` is set (`copy_dialog.rs:110-112`), `copy_to_slider_ticks` and `copy_to_slider_slides` stay false (`:147-148`). No `[Events]` lines are added unless the mapper ticks them;
  - a title "Import master hitsounds" and one line of help: "Copies the master's sounds onto matching objects. Nothing is written until you review and apply; a backup is kept."
  - A unit test asserts that the options it submits equal `integrity::import_options()`, so the dialog and the diagnostics cannot drift apart.
- Keysounds mode: the overview is hidden there already (P3-02 §8.2 item 1), so nothing to do.

### 3.5 RC guard, by construction
- Import is the existing Copy:
  - it changes only hitsound fields of existing target objects (`copy.rs:529`, `:768-783`);
  - compile reports hits with no object instead of creating one (`compile.rs:86`);
  - the Copy plan never turns HS mode on for a target (`output.rs:2123`);
  - `import_options()` keeps ticks, slides and storyboard samples off.
- Diagnostics write nothing: `integrity::check` is pure, and the badge, picker and list never build an `Action::Pointer` (P3-02 R8 guard).
- Test `import_never_adds_moves_or_removes_objects` pins this (S4).

### 3.6 Why this shape
- A dry run of the real engine is the only definition that cannot disagree with Import: pile-ups, sample-set retargeting, the 5 % rule and addition-only normals are all the engine's own logic.
- All new logic sits in three new files. `copy.rs`, `async_jobs.rs`, application `lib.rs` and `timeline.rs` do not grow.
- Reusing Copy reuses its review modal (`prompts.rs:157-219`): files to write, objects changed/added/removed, mixes with audition, and warnings. It does **not** show P3-01's per-moment list or verdicts; those are Export-only (P3-01 A2). Backups, rollback and the read-back check are shared through `WritePlan::apply` (`output.rs:1646-1700`). There is no second write path. OD5 B' lists routing Import through the Export review instead.

## 4. Tasks

Each slice is one branch, one PR, TDD (test red first). Each runs targeted tests during work and `node tools/verify-handoff.mjs --auto` once before handoff. Then `/ready-review` with a READY comment on the PR.

**S1: dry-run analyzer (`dawsu-hitsounding`)**, about 90 min, effort medium. Independent of P3-02; can start now.
- Add `integrity.rs` (section 3.2) and `pub mod integrity;`.
- Unit tests in `integrity.rs`, with inline `.osu` text as in `tests/copy_snapshot.rs`:
  - `identical_diffs_are_clean`;
  - `child_missing_a_master_clap_is_missing` (add = [soft-hitclap], kind Missing);
  - `child_extra_whistle_is_extra`;
  - `different_sample_set_is_one_missing_and_extra_moment` (`discrepancies() == 1`);
  - `master_moment_without_child_object_is_ignored`;
  - `uncovered_child_addition_is_not_flagged_under_keep_unmatched` (documents OD4 A);
  - `custom_index_falling_back_to_skin_is_clean` (index 3 with no file vs index 0: both play the skin sound);
  - `volume_only_difference_is_volume_only`;
  - `pile_up_needing_a_mix_is_not_checked` (two stacked master circles with hitnormals on one child circle: `not_checked == 1`, no finding);
  - `moment_count_mismatch_gives_not_checked_never_findings` (forced via a helper);
  - `taiko_child_is_unsupported_mode`;
  - `empty_master_is_not_clean` (`covered == 0` gives `nothing_to_compare()`, never `is_clean()`);
  - `all_outside_tolerance_is_not_clean` (every master moment misses every child object: `covered == 0`);
  - `coverage_counts_child_objects_with_a_master_moment` (`covered`, `child_objects` and `uncovered()` on a partial master).
- Integration test `crates/dawsu-hitsounding/tests/integrity.rs`:
  - `import_then_check_is_clean`: catalyst pair (`copy_snapshot.rs:67`). Check -> plan -> `TargetPlan.file.to_bytes()` -> re-read and decompile -> check again: 0 discrepancies, and `not_checked` unchanged.
  - `import_then_check_is_clean_with_stacked_master_circles` (synthetic).
- Accept: the tests pass; `copy_snapshot` tests unchanged; the architecture test is green.
- Verify: `cargo nextest run -p dawsu-hitsounding`; `cargo clippy -p dawsu-hitsounding --all-targets -- -D warnings`.

**S2: master pick and background checks (`dawsu-application`)**, about 120 min, effort medium. Needs P3-02 S1-S3 merged.
- Step 0 (about 15 min): run `cargo test -p dawsu-application --test architecture`. Record the headroom of `lib.rs`, `async_jobs.rs`, `app_save_io.rs` and P3-02's `mapset_overview.rs`. Re-verify every P3-02 fact in section 2.6 against the merged code and note any drift in the PR.
- Add the `mapset_overview/integrity.rs` submodule, the `RowIntegrity` field, the `Arc<OsuFile>` on Disk rows, the cache, the worker step and the accessors (section 3.3).
- Tests, on P3-02's synthetic 4-difficulty mapset with a child missing one clap and another with one extra whistle:
  - `hitsounds_diff_is_auto_master`;
  - `two_hs_diffs_make_master_ambiguous_and_show_no_findings`;
  - `no_hs_diff_means_no_master_until_picked`;
  - `object_less_hs_diff_is_not_auto_master` (an empty `[Hitsounds]` difficulty with no sounding moments is skipped);
  - `user_master_pick_survives_refresh_and_clears_on_folder_change`;
  - `every_child_gets_a_report_after_poll` (counts 1 missing / 1 extra / clean);
  - `editing_open_master_rechecks_children_after_debounce` (add the clap to the master in memory; the "missing" child becomes clean, and the other child is re-checked too);
  - `child_rewritten_on_disk_rechecks_only_that_child` (check counter);
  - `dirty_open_child_is_not_checked`;
  - `unsupported_and_unreadable_rows_are_not_checked`;
  - `master_only_recheck_publishes_one_view_revision_bump`;
  - `no_check_runs_while_overview_hidden`.
- Accept: the tests pass; `lib.rs` and `async_jobs.rs` have no new lines (architecture test); the checks run only inside the worker closure.
- Verify: `cargo nextest run -p dawsu-application mapset_overview`; `cargo test -p dawsu-application --test architecture`.

**S3: badges, markers, master picker, findings list (`dawsu-native`)**, about 120 min, effort medium.
- Step 0 (about 10 min): measure the non-test LOC of P3-02's native `mapset_overview.rs` (and its rasterizer file) as merged. If adding the hook calls would take either file past 600 LOC, first split the row-header or rasterizer code into its own submodule in a separate commit with no behaviour change, and ratchet `tests/architecture.rs`.
- Add `apps/native/src/mapset_integrity.rs` (section 3.4, without Import). Hook the badge and picker into P3-02's row header drawing and the marker painting into its rasterizer; add `integrity_revision` to the texture key.
- Tests:
  - unit `child_markers_put_a_red_line_per_missing_and_a_hollow_diamond_per_extra` (centre columns with ±2 extent, as in P3-02 M9);
  - unit `master_arrows_mark_the_union_of_children_missing_times`;
  - smoke `row_badges_show_check_count_and_master` (reads the `widget_info` labels);
  - smoke `master_picker_appears_when_ambiguous_and_picking_rechecks`;
  - smoke `integrity_change_reuploads_only_the_changed_rows`;
  - smoke `finding_click_on_other_diff_opens_and_centres` (reuses the P3-02 `Ask::Open` path);
  - the P3-02 smoke tests `mapset_overview_draw_is_one_quad_per_row` and `overview_never_edits` stay green **unchanged**. `overview_never_edits` additionally sweeps the badge, picker and list. Extending it is allowed; weakening it is not.
- Accept: the tests pass, and the full `cargo nextest run -p dawsu-native` passes (P3-02 R14).
- Verify: `cargo nextest run -p dawsu-native`; `cargo clippy -p dawsu-native --all-targets -- -D warnings`.

**S4: Import master hitsounds (`dawsu-native` + `dawsu-application` tests)**, about 110 min, effort medium.
- Add `CopyDialog::start_import`, `ImportAsk`, `PendingImport`, `drive_import`, the row buttons, and the `lib.rs` call (at most 2 lines).
- Tests:
  - unit `start_import_ticks_targets_and_submits_integrity_import_options`;
  - smoke `import_on_child_with_master_open_opens_copy_review_for_that_child`;
  - smoke `import_from_child_while_child_open_opens_master_first_then_dialog`;
  - smoke `import_on_dirty_child_shows_save_prompt_and_cancel_drops_pending_import`;
  - smoke `import_all_flagged_ticks_only_flagged_children`;
  - smoke `busy_import_shows_toast_and_keeps_nothing_pending`;
  - application `import_master_then_refresh_reports_clean`: `copy_hitsounds(targets, import_options())`, then `apply_output_in(scratch backups)`, then poll the overview. The child is clean, a backup file exists under the scratch backups folder, and the master file is byte-identical;
  - application `import_master_with_stacked_circles_renders_a_mix_and_stays_clean` (`not_checked` counts the mix moment);
  - application `import_never_adds_moves_or_removes_objects`: hit-object count, times, types and x/y equal before and after, and `[Events]` sample lines are unchanged.
- Manual GUI check in the built `dawsu-native`, on a **copied** mapset with a `[Hitsounds]` difficulty and 3 children:
  1. badges and markers match a known difference;
  2. Import on one child shows the Copy review, Apply writes it, and the badge turns `✓` without moving the mouse;
  3. the backup appears in `%LOCALAPPDATA%\dawsu-rs\backups`;
  4. from a dirty child, the save prompt appears first;
  5. record F12 frame time during a master edit with 6+ difficulties.
- Verify: `node tools/verify-handoff.mjs --auto` (runs `cargo nextest run -p dawsu-hitsounding -p dawsu-application -p dawsu-native` scope and more).

After S4 merges and the owner's GUI check passes, the orchestrator sets P3-03 `passes: true` in `roadmap-tasks.json` and fills `acceptance` and `tests` from this plan.

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R1 | Findings disagree with Import (a child still flagged after Import) | Findings **are** the Import dry run; problem moments are "not checked"; a moment-count mismatch gives "not checked", never findings | `import_then_check_is_clean*`, `import_master_then_refresh_reports_clean` |
| R2 | Cost: each check runs Copy plus compile per child; a master edit re-checks all children | Worker only; P3-02 debounce; per-pair cache; cancel flag; no checks while hidden | `editing_open_master_rechecks…`; manual F12 note. If one check exceeds about 50 ms on a 3000-object diff, split Copy's planning from compile later (skipped now; `copy.rs` is at its cap) |
| R3 | The dialog's options drift from `import_options()` | One unit test compares them | `start_import_ticks_targets_and_submits…` |
| R4 | Import writes the wrong difficulty (re-sort, stale pending import) | Targets are paths; pending import applies only when the open path equals the master; cleared on cancel/failure/other open | S4 smoke tests |
| R5 | Sibling writes have no Undo | Backups (20 kept) and rollback in `WritePlan::apply` (`output.rs:1646-1700`); the dialog says a backup is kept | `import_master_then_refresh…` checks the backup |
| R6 | Import creates or moves objects (RC) | Engine only rewrites existing moments; no HS mode; ticks/storyboard off | `import_never_adds_moves_or_removes_objects` |
| R7 | Body sounds and volumes change on Import without a finding | The Copy review lists every change; VolumeOnly shows in the tooltip | manual check 2 |
| R8 | P3-02 merges with a different shape than its plan | S2 step 0 re-verifies section 2.6 and records drift in the PR | S2 PR note |
| R9 | File caps (`lib.rs` files) | All logic in three new files; at most 2 native `lib.rs` lines | architecture test every slice |
| R10 | Known smoke flakes (PL-FINDING-12, -13) fail a gate at random | Run new tests by name during TDD; re-run a known flake once and note it | gate log |
| R11 | Markers clutter dense rows | Missing is a faint 1 px line, Extra a hollow outline; exact numbers in the tooltip and list | manual check 1 |

## 6. Owner decisions needed

The owner is away; these are listed, not asked. The plan is written for the recommended option (first in each list).

- **OD1. Which difficulty is the master?**
  - **A (recommended):** the `[Hitsounds]` difficulty automatically. When there are none or several, the mapper picks one from a "Master" menu on the overview. The pick lasts for the session.
  - B: as A, but the pick is saved per mapset. This changes a saved file format: a new field in the project or Shared Base JSON, plus about 1 slice.
  - C: the Shared Base is the master (the WF-01 "one master source" model). It already has its own matched/empty/orphaned counts (`base_layer.rs:1202`) and apply path, but it has no `[Hitsounds]` row to put `▼` on.
- **OD2. What do we call the two kinds?** "Orphaned" already means "hit with no object" in three places (section 2.1).
  - **A (recommended):** "Missing" and "Extra".
  - B: "Missing" and "Orphaned", as in the manifesto, with a tooltip explaining the second meaning.
  - C: "Missing" and "Not in master".
- **OD3. Do volume differences count?**
  - **A (recommended):** no. The badge counts only Missing and Extra; volume-only differences appear in the tooltip and list.
  - B: yes, they count in the badge too.
  - C: volumes are never shown.
  - Also: do child objects the master has no sound for (`uncovered()`) block `✓`?
    - **A (recommended):** yes. The badge stays amber with "N objects the master has no sound for" in the tooltip; no marker is drawn.
    - B: no. `✓` means "no Missing or Extra"; uncovered objects show only in the tooltip.
- **OD4. What should Import change by default?**
  - **A (recommended):** Copy's defaults with "Keep unmatched hits": the master's sounds replace the child's on every matched object, and child objects the master does not cover keep their own sound.
  - B: "Overwrite everything" (Copy's default today): uncovered child objects are reset to a plain hitnormal.
  - C: a new "copy missing sounds only, keep extras" mode. That is a Copy engine change in a file at its size cap, plus about 1 slice.
  - The diagnostics follow the choice, because they are the Import's dry run.
- **OD5. How does Import run when the master is not the open difficulty?**
  - **A (recommended):** dawsu! opens the master first (with the save prompt if needed), then shows the Copy review with the child ticked. This is the existing reviewed write with backups.
  - B: use Shared Base apply instead: in memory, one Undo step, respects per-difficulty overrides (`base_layer.rs:590`, `:741`). It needs the master captured to the Base first.
  - B': route Import through the Export review instead (P3-01): per-moment list, honest verdicts, and saved per-difficulty `ExportChoices` (`crates/dawsu-application/src/export.rs:80`, saved at `:461`; preview and run at `:449`, `:567`). This gives a richer review but needs the Export flow to accept a master-to-child pair, about +1 slice. Note: diagnostics always use the fixed `import_options()`, never saved Export choices, so B' must pin those options or findings and Import can disagree.
  - C: a new path that reads the master from disk and writes into the open child in memory as one Undo step, about 1-2 extra slices.
- **OD6. Scope: what is left for later?**
  - **A (recommended):** defer these:
    - *Apply Global Blend* to P3-05 volume automation (the manifesto does not define it);
    - timing, kiai and bookmark consistency across difficulties to RC-01's rule checks;
    - BPM/meter labels to P3-04's section regions;
    - a Difficulty-menu entry for Import (the existing Copy hitsounds… covers the hidden-panel case).
  - B: include red-line (timing) consistency in P3-03 as a separate "Timing differs" note, about +1 h.
  - C: include everything listed in A, about +1 slice.

## 7. Open assumptions

1. Decompile is deterministic, so Copy's internal decompile of the target and ours give the same moment order (section 3.1 step 2). A mismatch is caught and shown as "not checked".
2. `TargetPlan.problems` names every moment Copy or compile cannot write as drawn. If a write path exists that changes a moment without a problem and differs from `expected_hitsounds`, `import_then_check_is_clean` catches it.
3. A dry run with `copy_hitsounds` (no silence check) matches the application's `copy_hitsounds_with_silence` except under `never_silent_hitnormals`, which `import_options()` leaves off (`copy.rs:229`).
4. The open master's in-memory `Hitsounds` plus `document.file` is what Copy uses as its source (`app_save_io.rs:2606`, `review_job`), so diagnostics of an unsaved master match an Import started from it.
5. One check (Copy plan plus compile of one difficulty) costs well under 50 ms for typical maps. This is not measured; S4's manual F12 note records it.
6. A user-picked master that is not the `[Hitsounds]` difficulty keeps its place in P3-02's sort order and gets the `♛` mark and the `▼` arrows.
7. Line numbers in section 2.6 come from the P3-02 plan, not from code; LOC headroom in 2.7 is approximate until S2 step 0.
8. A master read from disk (not open) lacks hits kept only in its project file with no object (`problems.rs:28-31`). An Import runs from the opened master and may include them. Such hits have no child object to land on, so Copy cannot place them; if a test shows otherwise, diagnostics must load the master's project too.

Estimate: S1 about 1.5 h, S2 about 2 h, S3 about 2 h, S4 about 2 h; **about 7.5 h** plus reviews.
