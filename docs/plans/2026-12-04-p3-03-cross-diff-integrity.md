# P3-03: Cross-difficulty integrity diagnostics and Import Master HS (plan)

Status: **decided 2026-12-04; /plan-review Changes requested, fixes folded in as section 8 (Revision 1); OD1-OD7 taken as recommended (owner delegated decisions while away: "just make the decisions for me whilst im gone").** S1 was merged (a44f3d3). The a1a8bc7 snapshot then dropped `pub mod integrity;` from `crates/dawsu-hitsounding/src/lib.rs`, so the module is not compiled on `main`. S2 is queued; S3-S7 are not queued. Plan entry PL-P3-03.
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

## 6. Owner decisions (taken 2026-12-04: the recommended option of each, OD1-OD7, under owner delegation; the owner may overturn any of them before the slice that uses it starts)

The owner is away; these are listed, not asked. The plan is written for the recommended option (first in each list).

- **OD1. Which difficulty is the master?**
  - **A (recommended):** the `[Hitsounds]` difficulty automatically. When there are none or several, the mapper picks one from a "Master" menu on the overview. The pick lasts for the session.
  - B: as A, but the pick is saved per mapset. This changes a saved file format: a new field in the project or Shared Base JSON, plus about 1 slice.
  - C: the Shared Base is the master (the WF-01 "one master source" model). It already has its own matched/empty/orphaned counts (`base_layer.rs:1202`) and apply path, but it has no `[Hitsounds]` row to put `▼` on.
- **OD2. What do we call the two kinds?** "Orphaned" already means "hit with no object" in three places (section 2.1).
  - **A (recommended):** "Missing" and "Extra".
  - B: "Missing" and "Orphaned", as in the manifesto, with a tooltip explaining the second meaning.
  - C: "Missing" and "Not in master".
- **OD3. Do volume differences count?** (rewritten in Revision 1)
  - **A (recommended):** no. The badge counts only Missing and Extra; volume-only differences appear in the tooltip and list.
  - B: yes, they count in the badge too.
  - C: volumes are never shown.
  - Also: what about child objects the master has no sound for at all? Most hitsound difficulties leave plain slider ends out, so many such objects only play a plain hitnormal.
    - **A (recommended):** split them in two. An object that plays only a plain hitnormal (any sample set) is fine and shows only as a number in the tooltip. An object that plays more, for example a clap the master does not have there, counts as Extra, gets the Extra mark and keeps the badge amber. Its tooltip says "Import keeps these; remove them by hand or Import with Overwrite everything".
    - B: all of them keep the badge amber. On most real mapsets the badge then stays amber for ever, and Import cannot fix it.
    - C: none of them count; they show only in the tooltip. A leftover clap where the master is silent is never flagged.
- **OD4. What should Import change by default?** (rewritten in Revision 1)
  - **A (recommended):** Copy's defaults with "Keep unmatched hits". On every object where the master has a sound, the master's sound replaces the child's. Objects where the master has no sound keep their own sound, so a leftover clap there stays. The check flags it as Extra (OD3 A) and the mapper removes it by hand.
  - B: "Overwrite everything" (Copy's default today). Objects where the master has no sound are reset to a plain hitnormal in the master's sample set and volume at that time. This also removes leftover claps. But a plain slider end in the child's own sample set is rewritten to the master's set too. The check follows this mode, so those slider ends show as differences until Import runs, and Import changes many more objects.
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
- **OD7. What happens when Copy cannot import a difficulty at all?** (new in Revision 1) Some objects need a sample mix that Copy cannot place, for example two slider points that would need different green lines too close together. Today Copy then refuses the whole Import, for every difficulty ticked, with "N hits need a sample mix or green-line fix before Copy". The real test mapset pair had 14 such objects with Copy's default options.
  - **A (recommended):** keep Copy as it is. That difficulty's badge says "N objects need a green-line fix before Import can run", its Import button is disabled with that reason, and "Import into all flagged" leaves it out and says so. The mapper fixes those spots by hand, then imports.
  - B: change Copy so it leaves those objects unchanged, reports them as skipped and imports the rest. This changes Copy's write step in a file that is already at its size limit, so it needs about 1 extra slice and a design note.
  - C: as A, but also list the blocking objects in the findings list so a click jumps to each one. This adds about 30 minutes of work.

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

## 8. Revision 1 after /plan-review (2026-12-04)

The independent review returned **Changes requested**: 1 critical, 5 major and 13 minor findings. The implementer re-checked C1 and M1-M5 against `main` @ `58b3f35`, where P3-02 S1a is merged (`crates/dawsu-application/src/mapset_overview.rs`: types and pure helpers only). C1 and M1-M4 are confirmed in code. M5 is confirmed against the P3-02 plan, because its job code is not merged yet. Three of the review's suggested fixes did not hold up against the code; they are corrected below. Nothing was refuted. **This section supersedes sections 3, 4 and 7 where they differ.** Owner decisions are in section 6 (OD1-OD7, updated).

### 8.1 Critical and major fixes

| # | Problem (checked in code) | Fix | Verified by |
|---|---|---|---|
| C1 | **Confirmed.** In `output::copy_after`, a target is refused when any of its problems fails `mixes::can_render(problem, Placement::GreenLines)` (`output.rs:2143`, error text `:2169`, `:2174`). The first refusal fails the **whole** plan (`output.rs:2241-2243`). `can_render` (`mixes.rs:43-47`) accepts only a non-empty `NeedsSampleMix` on a circle, spinner end or (with green lines) slider node. The catalyst snapshot pins 14 `LookupWindowTaken` problems (`tests/fixtures/copy-snapshots/catalyst-merge.txt`), but that was with `CopyOptions::default()`, so **the count under `import_options()` is not known yet**. | (1) Move the rule into `dawsu-hitsounding` as `pub fn problem_is_mixable(problem: &SaveProblem, placement: Placement) -> bool`, next to `ProblemKind` in `compile.rs` (749 lines, new-file cap 800). It takes the `Placement` because Copy passes `GreenLines` and another caller passes `OnObjects` (`output.rs:1873`). `mixes::can_render` then calls it (no net lines in `mixes.rs`). (2) `integrity::check` calls it with `Placement::GreenLines` and counts the rest as `blocking`. (3) A report with `blocking > 0` shows an amber badge with "N objects need a green-line fix before Import can run". The Import button is disabled with that text. (4) "Import into all flagged" ticks only children with `blocking == 0` and says how many it left out. (5) OD7 asks the owner what Import should do instead. | S1 probe `catalyst_import_options_problem_kinds` (records the real count); S1 `blocking_problem_is_counted_not_compared`; S2 `blocking_problem_blocks_clean`; S4 `import_on_catalyst_pair_reports_blocking_problems` through `output::copy_report` |
| M1 | **Confirmed.** Same-time master layers are de-duplicated only when `!same_time` (`copy.rs:601-607`). Two stacked circles that each carry a hitnormal give `lanes.len() < layers.len()`, so Copy records a `NeedsSampleMix` problem and skips the moment (`copy.rs:609-617`). Section 3.1 turned every problem moment into "not checked", and `is_clean()` ignored that count. So a never-imported child shows `✓` at every layered moment. | **The review's fix does not hold.** It proposed resolving a pile-up through the mapset's index schema. That schema is keyed by a SHA-256 digest of the rendered mix (`output.rs:644`; `mixes.rs` `allocate` and `allocate_export`), not by the set of layers. So a child's file cannot be mapped back to layers without rendering the mix. **Revised fix:** (1) `integrity::check` (pure) reports each mixable pile-up as `PileUp { time, place, layers }`, not as "not checked". An unresolved pile-up blocks `✓` and counts in the amber badge as "N layered moments not mixed". (2) Slice S5 resolves pile-ups in the application worker using Copy's own reuse rule. It renders the layers through the same staging path Copy uses (`mixes::stage_in_file_with_options`, `mixes.rs:223`, which renders with `render_layers` at `:840` or passes a single file through as is, `:780-791`), in the mix format Copy would use. It then checks whether the file or files the child moment already plays have those exact bytes (`has_contents`, `mixes.rs:1276`). That byte check is the one Copy uses to reuse an existing mix file. Equal bytes make the moment **Mixed** (clean). Different bytes make it **Missing ("needs a mix")**. A render error leaves it unresolved. Step 0 of S5 records whether one Copy mix is always one file or can be several role files with a silent-hitnormal index (`render_roles`, `allocate_export` at `:525-531`). (3) Renders are cached per `(layers, format, sample file stamps)` and run only for pile-up moments. After a real Import, layered moments turn clean when the rendered bytes match. If they never match (see 8.5), the row can never show `✓`. | S1 `layered_master_on_unimported_child_is_pile_up`; S2 `unresolved_pile_up_blocks_clean`; S5 `layered_master_after_import_is_mixed_and_clean`, `layered_master_with_foreign_custom_file_is_missing` |
| M2 | **Confirmed.** Under `OverwriteOnlyDefined`, a child moment with no master moment is skipped (`copy.rs:671`). Under `OverwriteEverything`, it is reset to a hitnormal in the **source's** sample set, index and volume (`copy.rs:659-670`). Section 3.1 compared covered moments only, so a leftover child clap at an empty master time was never Extra. Under OD3 "uncovered blocks `✓`", every plain slider tail the master leaves out kept the row amber with no action the user could take. | **The review's fix is changed.** It proposed a second dry run with `OverwriteEverything` and reading only uncovered moments. That dry run writes a hitnormal in the master's set, index and volume, so a plain child tail in a different set would wrongly count as "child-only". **Revised rule, no second plan:** an uncovered child moment (one with no master moment matched to it) is **neutral** when it plays exactly one sound and that sound is a hitnormal (any sample set, index or volume). Anything else is **child-only**: an addition (whistle, finish or clap), a non-hitnormal custom sound, or more than one sound. Under OD3-A, child-only is reported as Extra, gets the Extra marker and blocks `✓`. Its tooltip says "Import keeps these; remove them by hand or Import with Overwrite everything". Neutral moments never block `✓` and show only in the tooltip count. Under OD4-B, uncovered moments are part of what Import writes, so they are compared through the plan like covered ones (see OD4-B). This keeps one Copy plan per pair (m9). | S2 `plain_uncovered_slider_tail_does_not_block_clean`, `plain_uncovered_tail_in_another_sample_set_is_neutral`, `uncovered_child_clap_is_child_only_extra`; catalyst counts (neutral and child-only) logged in the S2 PR |
| M3 | **Confirmed.** Opening a difficulty with `app_save_io::load` (`:2778`) changes the master's hits after the `.osu` read. It restores the pending files the last Save left out (`project.settings.pending_samples`, `:2835-2845`), editable hit gains (`:2846-2850`), loose hits (`unanchored`, `:2857-2863`, `restore_project_hits` at `:3210`), lane slots (`:2864-2874`) and left-out moments (`unwritten::restore`, `:2875-2882`). `Source::from_document` adds the pending files to `folder_files` (`output.rs:647-664`). Copy matches by **time** over all source moments, `NoObject` ones included (`copy.rs:525-536`), so a loose master hit does land on a child object. **Assumption 7.8 is withdrawn.** | `load` cannot be reused as is. It records an editing session (`Presence::enter`), releases stale pending claims and puts back stopped file moves (`sweep::put_back_stopped_moves`, `:2801`), so it is not read-only. **S4 adds a read-only master loader** in `mapset_overview/master_view.rs`. It composes the same crate-internal steps, without touching `load` and without its file-moving or claim steps: `Document::read_matching`, a read-only `Project::load` (`project.rs:412`), then every hit-affecting step in the order `load` uses (pending samples, gains, loose hits, lane slots, left-out moments). S4 step 0 re-reads `load` and lists these steps in the module doc. A closed master's `folder_files` is the disk listing plus the names of its project's pending samples. If any restore step fails, the row is `NotChecked("Open the master to compare: it keeps hits in its project")`. A parity test pins the loader against `load`. | S4 `closed_master_with_loose_hit_matches_open_master_findings`, `read_only_master_loader_matches_open_document_hits`, `import_then_close_master_stays_clean` |
| M4 | **Confirmed.** `rules::resolve_one` resolves custom indexes against `folder_files` (`rules.rs:172-174`), but the cache key in section 3.3 is only `(master_key, child stamp)`. `sample_watch` watches only the open document's folder and reports only **added** files (`sample_watch.rs:49-101`). | Every overview job re-lists the folder (it already does its own `read_dir` per P3-02 M5). The cache key gains a hash of the sorted, lower-cased audio-file listing: `(master_key, child_stamp, listing_hash)`. Any listing change re-checks every child. The `sample_watch` trigger is a bonus that makes added files show sooner. Removed files are caught by the next job. | S3 `adding_custom_sample_file_rechecks_all_children`, `removing_custom_sample_file_rechecks_all_children` |
| M5 | **Confirmed against the P3-02 plan; no job code is merged yet.** P3-02 M3 builds the open row only from memory, and the worker skips the open path (P3-02 §8.1 M3). Nothing starts a worker job when the debounced memory row is rebuilt. | (a) A **clean** open child is read from disk by the worker. The stamp is taken before the read (m13). If the disk stamp differs from the one recorded when the document was loaded, the row is `NotChecked("Changed on disk")`. `document.file` is never used as the child, because Copy reads targets from disk (`output.rs:2066-2079`). A dirty open child stays `NotChecked("Save to compare with the master")`. (b) When the open master's `history_version` changes, the debounce expiry sets P3-02's `rerun_requested` bit, and the job runs the integrity step. S3 step 0 checks that P3-02's merged job has this bit and records the trigger list in the PR. | S3 `clean_open_child_is_checked_from_disk`, `master_memory_edit_triggers_integrity_job_after_debounce` (job counter, no `.osu` write) |

**Drift from the merged P3-02 S1a code** (`crates/dawsu-application/src/mapset_overview.rs`):
- `crates/dawsu-application/src/lib.rs:61` already has `pub mod mapset_overview;`. Native reaches the types by path, so the "move one re-export" step in section 4 S2 step 0 is dropped. `lib.rs` is at exactly 1224/1224 non-test lines and gets **no** line.
- `DiffSummary` and `MapsetOverview` derive `PartialEq` (`mapset_overview.rs:30`, `:57`). `OsuFile` is only `Debug, Clone` (`crates/dawsu-osu-format/src/file.rs:192`). So the `Arc<OsuFile>` planned on each row (section 3.3) would not compile. **Revised:** the row carries only `integrity: RowIntegrity`; `IntegrityReport` derives `PartialEq`, and `Arc<T>` is `PartialEq` when `T` is. Parsed files, cache keys and the render cache live in a private `IntegrityCache` owned by the overview job, never on the public row.
- `DiffSummary` also has `creator`, `mode`, `status: RowStatus { Ready, UnsupportedMode, Unreadable }`, `stamp: Option<(u64, SystemTime)>`, and `MapsetOverview.stars`. `is_hs` comes from `is_hs_row(version, hit_count)` (`mapset_overview.rs:107`). A master is picked automatically only when `is_hs` is set **and** `hits` is not empty.
- There is no `rerun_requested`, debounce, worker or `AsyncJobsState` field yet. The application slices below depend on P3-02's job slice, not only on S1a.

### 8.2 Minor fixes
1. (m1) `covered` counts child moments whose time is in the set of matched target times (`MomentReport.target_time`, `matching.rs:46-63`), so stacked child objects at one time are all covered.
2. (m2) Each row has its own `integrity_rev`, raised only when its `RowIntegrity` changes. The P3-02 texture key gains that per-row value, not a global one. The master row's key also takes a hash of the union of the children's missing times, so its `▼` arrows re-upload when that union changes.
3. (m3) Native `mapset_integrity` is a submodule of P3-02's native `mapset_overview.rs`. `PendingImport` is stored in P3-02's panel state struct. Native `apps/native/src/lib.rs` (1446 lines today, ceiling 1435 + 25 at `architecture.rs:24`) gets at most the 2 lines of section 3.4; S6 step 0 measures the real non-test LOC first.
4. (m4) The meaning of `✓` changes to: "every object plays the master's sounds; volumes and slider bodies may still differ". The Copy dialog shows one line, "The overview check uses the Import defaults", whenever its options differ from `import_options()`.
5. (m5) "Master is open" and `pending.master` compare paths through one normaliser: `\\?\` stripped (`strip_unc_prefix`), and case-insensitive on Windows. It is the same one P3-02's `pending_centre` uses. The pending import waits until `scene.path` equals the master (the scene must be rebuilt) and is gated on `!app.is_busy()`, as at `apps/native/src/lib.rs:862`.
6. (m6) `PendingImport` is cleared when the panel is hidden, when keysounds mode starts, or when a frame passes without `drive_import` being called.
7. (m7) S1 below holds only rules that do not depend on OD3, OD4 or OD7 (blocking count, pile-ups, covered comparison, coverage). It takes `&CopyOptions` as a parameter, and `import_options()` is the one place OD4 changes. S1 can start now. S2 encodes OD3, OD4 and OD7 and waits for the owner's answers.
8. (m8) `VolumeOnly` compares `hit_volume` per lane. The list shows "mixed gains" when the lanes differ.
9. (m9) S1 adds an `#[ignore]` timing test on the catalyst pair that prints milliseconds, and S3 logs the time of each job. If a pair takes more than 50 ms, each child's decompiled `Hitsounds` is cached with its stamp, so that only the plan re-runs.
10. (m10) `♛`, `◇` and `≈` appear in no native source file today. The master row uses P3-02's gold border plus the text "Master". The `◇` marker is painted into the texture, so it is safe. Unresolved pile-ups are text in the tooltip, with no new glyph. `✓` is already used in two native files.
11. (m11) "Import into all flagged" is disabled while any child is `Pending`.
12. (m12) The application Import tests run with `clean_redundant_greenlines` both on and off (`app_save_io.rs:2605-2610`).
13. (m13) The stamp is taken **before** the read. S3 adds a test that injects a write between the stat and the read.
14. Withdrawn tests: `pile_up_needing_a_mix_is_not_checked` (it pinned M1's false negative) and `uncovered_child_addition_is_not_flagged_under_keep_unmatched` (it pinned M2's false negative).
15. `RowIntegrity` does not get a separate `ImportBlocked` variant. Native derives that state from `report.blocking > 0`, so the findings list stays available on a blocked row.
16. **The clean rule with the recommended answers (OD3 A, OD4 A, OD7 A).** `is_clean()` is true when `covered > 0`, `blocking == 0`, and `missing + extra + child_only + unresolved_pile_ups == 0`. `volume_only` and `uncovered_neutral` never block it. `discrepancies()` counts moments with Missing, Extra, child-only or an unresolved pile-up, each moment once. This replaces the formula in section 3.2.
17. **"Would Import change anything" is a separate rule.** Under OD4 A, Import never touches child-only sounds, so a row whose only discrepancies are child-only Extras is amber but Import cannot fix it. `import_would_change()` is true when `blocking == 0` and `missing + extra + unresolved_pile_ups + volume_only > 0` (child-only not counted). It, not `discrepancies() > 0`, drives the row's Import button and which children "Import into all flagged" ticks. A row with only child-only Extras shows no Import button; its tooltip says to remove them by hand. The "Import, then check" tests use fixtures with no child-only sounds, so they can end clean.

### 8.3 Revised tasks (supersede section 4)

Every slice is one branch and one PR, done test-first. Each runs its targeted tests during the work and `node tools/verify-handoff.mjs --auto` once before handoff, then `/ready-review` with a READY comment on the PR. Every slice runs `cargo test -p dawsu-application --test architecture`.

**S1: dry-run core (`dawsu-hitsounding`), about 110 min, effort high. No dependencies; can start now.**
- Step 0 (about 15 min): an `#[ignore]` probe `catalyst_import_options_problem_kinds` prints the problem kinds and count for the catalyst pair under `import_options()`. Record the result in the PR; it fixes the number the later tests use.
- Add `problem_is_mixable(problem, placement)` in `compile.rs` and have `mixes::can_render` call it (8.1 C1).
- Add `integrity.rs` with `check`: one dry run, a moment-count guard, `blocking` (C1), `PileUp` (M1), covered moments compared as Missing / Extra / VolumeOnly per lane (m8), and `covered` per m1. Uncovered moments are counted only.
- S1 adds no `is_clean()`. Its tests assert the counts that do not depend on owner answers: `missing`, `extra`, `volume_only`, `blocking`, `pile_ups`, `covered`, `child_objects` and `not_checked`.
- Tests: `identical_diffs_have_no_findings`, `child_missing_a_master_clap_is_missing`, `child_extra_whistle_is_extra`, `different_sample_set_is_one_missing_and_extra_moment`, `master_moment_without_child_object_is_ignored`, `custom_index_falling_back_to_skin_has_no_finding`, `volume_only_difference_is_volume_only`, `per_lane_gains_show_mixed_gains`, `blocking_problem_is_counted_not_compared`, `layered_master_on_unimported_child_is_pile_up`, `moment_count_mismatch_gives_not_checked_never_findings`, `taiko_child_is_unsupported_mode`, `empty_master_has_nothing_covered`, `all_outside_tolerance_has_nothing_covered`, `stacked_child_objects_are_both_covered`, `can_render_and_problem_is_mixable_agree` (in `dawsu-application`).
- Verify: `cargo nextest run -p dawsu-hitsounding`; `cargo nextest run -p dawsu-application mixes`; `cargo clippy -p dawsu-hitsounding -p dawsu-application --all-targets -- -D warnings`.

**S2: uncovered moments and the clean rule (`dawsu-hitsounding`), about 100 min, effort medium. Needs S1 and owner answers to OD3, OD4 and OD7.**
- Neutral and child-only classification (8.1 M2). `is_clean()`, `discrepancies()`, `nothing_to_compare()` and `import_would_change()` per the answers (8.2 items 16-17). The report fields `child_only` and `uncovered_neutral`.
- Tests: `plain_uncovered_slider_tail_does_not_block_clean`, `plain_uncovered_tail_in_another_sample_set_is_neutral`, `uncovered_child_clap_is_child_only_extra`, `row_with_only_child_only_extras_is_not_clean_and_import_would_not_change_it`, `blocking_problem_blocks_clean`, `unresolved_pile_up_blocks_clean`, `volume_only_does_not_block_clean_but_import_would_change_it`, `empty_master_is_nothing_to_compare_never_clean`, `coverage_counts_child_objects_with_a_master_moment`, `decompile_is_deterministic` (decompile twice; times and places match), and an `#[ignore]` catalyst timing test (m9).
- Integration tests in `crates/dawsu-hitsounding/tests/integrity.rs`: `catalyst_pair_reports_real_blocking_count`, using the number from S1 step 0. `import_then_check_is_clean` runs on a synthetic pair with `blocking == 0`, no pile-ups and no child-only sounds: check, then plan, then `TargetPlan.file.to_bytes()`, then check again.
- Verify: `cargo nextest run -p dawsu-hitsounding`; clippy as in S1.

**S3: master pick and background checks (`dawsu-application`), about 120 min, effort high. Needs S2 and P3-02's job slice merged.**
- Step 0 (about 15 min): measure the headroom of `lib.rs`, `async_jobs.rs`, `app_save_io.rs` and `mapset_overview.rs` with the architecture test. Check that P3-02's merged job has `rerun_requested`, the debounce, the hidden-panel gating and the folder `read_dir`. Check whether the job sets `Application::busy`. Record any drift in the PR.
- Add `mapset_overview/integrity.rs`, declared in `mapset_overview.rs`. It holds `RowIntegrity` with a per-row `integrity_rev`, the private `IntegrityCache`, `pick_master`, the accessors and the worker step.
- The cache key is `(master_key, child_stamp, listing_hash)`, with the stamp taken before the read (M4, m13).
- Clean open children are read from disk (M5a). A master memory edit sets `rerun_requested` (M5b). The job logs how long it takes (m9).
- Tests: `hitsounds_diff_is_auto_master`, `two_hs_diffs_make_master_ambiguous_and_show_no_findings`, `no_hs_diff_means_no_master_until_picked`, `object_less_hs_diff_is_not_auto_master`, `user_master_pick_survives_refresh_and_clears_on_folder_change`, `every_child_gets_a_report_after_poll`, `master_memory_edit_triggers_integrity_job_after_debounce`, `child_rewritten_on_disk_rechecks_only_that_child`, `clean_open_child_is_checked_from_disk`, `dirty_open_child_is_not_checked`, `adding_custom_sample_file_rechecks_all_children`, `removing_custom_sample_file_rechecks_all_children`, `write_between_stat_and_read_is_not_cached_as_current`, `unsupported_and_unreadable_rows_are_not_checked`, `master_only_recheck_publishes_one_view_revision_bump`, `no_check_runs_while_overview_hidden`.
- Verify: `cargo nextest run -p dawsu-application mapset_overview`; the architecture test.

**S4: closed master and the Import write path (`dawsu-application`), about 110 min, effort high. Needs S3.**
- Step 0 (about 15 min): re-read `app_save_io::load` and list every hit-affecting step in the module doc of `master_view.rs`.
- Add the read-only master loader `mapset_overview/master_view.rs` (8.1 M3) with the NotChecked fallback.
- Tests: `read_only_master_loader_matches_open_document_hits`, `closed_master_with_loose_hit_matches_open_master_findings`, `closed_master_with_left_out_pending_sample_uses_it`, `master_project_restore_failure_is_not_checked`, `import_on_catalyst_pair_reports_blocking_problems` (through `output::copy_report` on a scratch copy of the pair), `import_master_then_refresh_reports_clean`, `import_then_close_master_stays_clean`, `import_never_adds_moves_or_removes_objects`.
- The three `import_*_clean` tests and `import_never_adds_moves_or_removes_objects` each run with `clean_redundant_greenlines` on and off (m12). Their fixtures have no pile-ups and no child-only sounds.
- Verify: `cargo nextest run -p dawsu-application mapset_overview`; `cargo nextest run -p dawsu-application output`; the architecture test.

**S5: layered moments (`dawsu-application`), about 100 min, effort high. Needs S4.**
- Step 0 (about 20 min): find the exact entry point and mix-format preference Copy uses for a pile-up. Record whether one mix is one file or several role files (8.1 M1).
- Add pile-up resolution with Copy's staging renderer and the `has_contents` byte check, plus the render cache (8.1 M1).
- Tests: `layered_master_after_import_is_mixed_and_clean`, `layered_master_with_foreign_custom_file_is_missing`, `layered_master_render_is_cached_across_children`, `import_master_with_stacked_circles_renders_a_mix_and_stays_clean` (with `clean_redundant_greenlines` on and off).
- Verify: `cargo nextest run -p dawsu-application mapset_overview`; `cargo nextest run -p dawsu-application mixes`; the architecture test.

**S6: badges, markers, master picker and findings list (`dawsu-native`), about 120 min, effort medium. Needs S3 and P3-02's native slices.**
- Step 0: measure the non-test LOC of P3-02's native `mapset_overview.rs` and its rasterizer file. If needed, split first, as in section 4 S3 step 0.
- Add the `mapset_integrity` submodule (m3) as in section 3.4. It uses per-row texture keys (m2), the text "Master" with the gold border (m10), and a blocked state derived from `report.blocking` (8.2 item 15).
- Tests:
  - unit `child_markers_put_a_red_line_per_missing_and_a_hollow_diamond_per_extra`, `master_arrows_mark_the_union_of_children_missing_times`;
  - smoke `row_badges_show_check_count_and_master`, `blocked_row_badge_explains_green_line_fix`, `master_picker_appears_when_ambiguous_and_picking_rechecks`, `integrity_change_reuploads_only_the_changed_rows`, `master_arrows_reupload_when_union_changes`, `finding_click_on_other_diff_opens_and_centres`.
  - P3-02's `mapset_overview_draw_is_one_quad_per_row` and `overview_never_edits` stay green and unchanged. `overview_never_edits` may be extended to cover the badge, picker and list; it is never weakened.
- Verify: `cargo nextest run -p dawsu-native`; `cargo clippy -p dawsu-native --all-targets -- -D warnings`.

**S7: Import master hitsounds (`dawsu-native`), about 110 min, effort medium. Needs S4 and S6. S5 is needed before the manual check of layered moments.**
- Add `CopyDialog::start_import`, `ImportAsk`, `PendingImport` in the panel state, `drive_import`, the row buttons driven by `import_would_change()` (8.2 item 17), and the `lib.rs` call (at most 2 lines).
- Paths are normalised, the pending import is gated on busy, and it waits for `scene.path` (m5). It is cleared when the panel is hidden (m6).
- "All flagged" skips blocked and Pending children and says how many it skipped (C1, m11). The dialog shows the option-drift note (m4).
- Tests: unit `start_import_ticks_targets_and_submits_integrity_import_options`, `dialog_notes_when_options_differ_from_import_defaults`; smoke `import_on_child_with_master_open_opens_copy_review_for_that_child`, `import_from_child_while_child_open_opens_master_first_then_dialog`, `import_on_dirty_child_shows_save_prompt_and_cancel_drops_pending_import`, `import_all_flagged_skips_blocked_and_pending_children`, `import_button_disabled_on_blocked_row`, `no_import_button_on_child_only_row`, `busy_import_shows_toast_and_keeps_nothing_pending`, `pending_import_cleared_when_panel_hidden`, `master_path_with_unc_prefix_or_other_case_counts_as_open`.
- Manual GUI check in the built `dawsu-native` on a **copied** mapset with a `[Hitsounds]` difficulty and 3 children: steps 1-5 of section 4 S4, plus:
  6. the badge counts match the changed-object count in the Copy review;
  7. a blocked child shows the green-line text and a disabled button.
- Verify: `node tools/verify-handoff.mjs --auto`.

After S7 merges and the owner's GUI check passes, the orchestrator sets P3-03 `passes: true` in `roadmap-tasks.json` and fills in `acceptance` and `tests` from this section.

Estimate: S1 about 1.8 h, S2 about 1.7 h, S3 about 2 h, S4 about 1.8 h, S5 about 1.7 h, S6 about 2 h, S7 about 1.8 h; **about 12.8 h** plus reviews. OD7-B adds about 1 slice.

### 8.4 Added risks

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R12 | Import is refused for the whole batch because of one difficulty (C1) | `blocking` count, blocked badge, disabled button, "all flagged" skips blocked rows; OD7 | `import_on_catalyst_pair_reports_blocking_problems`, `import_all_flagged_skips_blocked_and_pending_children` |
| R13 | `✓` at layered moments that were never imported (M1) | Pile-ups block `✓` until the byte check shows the mix is in place | `unresolved_pile_up_blocks_clean`, `layered_master_after_import_is_mixed_and_clean` |
| R14 | An amber badge the user cannot fix, or child-only sounds that never show (M2) | Neutral and child-only split. Child-only gets an Extra marker and a "remove by hand" tooltip. No Import button on a row that Import cannot change | `plain_uncovered_slider_tail_does_not_block_clean`, `uncovered_child_clap_is_child_only_extra`, `no_import_button_on_child_only_row` |
| R15 | Findings change when the master is opened or closed (M3) | Read-only master loader with project restore, or NotChecked | `closed_master_with_loose_hit_matches_open_master_findings`, `import_then_close_master_stays_clean` |
| R16 | Stale findings after a sample file is added or removed (M4) | Listing hash in the cache key; re-list on every job | `adding_…` / `removing_custom_sample_file_rechecks_all_children` |
| R17 | Findings not refreshed after a master edit, or a clean open child never checked (M5) | `rerun_requested` on debounce expiry; read the clean open child from disk | `master_memory_edit_triggers_integrity_job_after_debounce`, `clean_open_child_is_checked_from_disk` |
| R18 | The read-only loader drifts from `app_save_io::load` | Parity test against the open document | `read_only_master_loader_matches_open_document_hits` |

### 8.5 Remaining risks and unverified assumptions
- The number of blocking problems under `import_options()` is not run yet. S1 step 0 records it. If most real mapsets have blocking problems, OD7 matters more than this plan assumes.
- The pile-up byte check assumes the mix renderer is byte-for-byte repeatable for the same layers, format and sample files. Copy's own reuse of existing mix files already depends on this (`has_contents`). If it fails (for example an encoder that is not deterministic), layered rows never show `✓`; they stay amber with "N layered moments not mixed".
- Rendering pile-ups costs audio decoding in the worker. It runs only for pile-up moments and is cached, but its cost on large mapsets is not measured; the per-job timing log added in S3 records it.
- How often a closed `[Hitsounds]` master has project-only hits or gains, and so would fall back to "Open the master to compare" if the loader fails, is not known. The S4 PR logs it for the catalyst mapset.
- The child's project is not updated by Copy. Restored editable gains or lane slots in a child's project may later re-apply over imported volumes when that child is opened and saved. This is existing Copy behaviour that P3-03 makes a one-click action. Check how gains are keyed (`app_save_io.rs:2846-2850`) before S7.
- Whether P3-02's overview job sets `Application::busy` is unknown. If it does, Import would hit the busy toast during every check. S3 step 0 checks this.
- Native LOC headroom and the P3-02 native file sizes are not measured yet (S6 step 0).
- The neutral rule (one hitnormal of any set) treats a custom-index hitnormal on an uncovered object as neutral, even if it plays a beatmap file. This is accepted for now; it can move to child-only if the owner wants.
