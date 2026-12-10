# P3-03 S3 + S6: show cross-difficulty integrity in the Mapset Overview (plan refresh)

Status: **draft, waiting for owner approval.** This is gap #1 of [the MV/MT gap report](../research/2026-12-11-mapset-verifier-mapping-tools-gap-report.md). Plan entry PL-P3-03.

**This plan does not redesign anything.** The design, the owner decisions (OD1-OD7) and the full test lists are in the reviewed plan [2026-12-04-p3-03-cross-diff-integrity.md](2026-12-04-p3-03-cross-diff-integrity.md), especially §3.3, §3.4, §8.1-§8.3. This document:

- checks that plan against `main` as of today (`a661d00`);
- picks the two slices that put results on screen;
- records what has drifted since 2026-12-04.

## 1. Goal and non-goals

**Goal:** when the Mapset Overview (`F2`) is open, each difficulty row shows whether its hitsounds match the master (hitsound) difficulty. The overview shows:

- a badge with the count of differences;
- red / hollow markers at Missing / Extra moments;
- a "Master" label;
- a master picker when there is more than one candidate;
- a findings list whose items jump to the moment.

**Non-goals (later slices of the same plan):**

- S4: checks against a closed master, and the Import write path.
- S5: resolving layered moments (pile-ups). They show as "layered, not compared" until S5.
- S7: the "Import master hitsounds" button.
- Copying Mapset Verifier's majority-vote rule (see §6, Q1). No MV source or wording is used (`tools/mv-oracle/README.md:5`).

## 2. Current state (checked 2026-12-11 on `a661d00`)

| Fact | Evidence |
|---|---|
| S1 dry-run core is merged | `6c59f0d`, merge `a44f3d3` |
| S2 uncovered moments and the clean rule are merged | `8135ff0`, `0711ba1`, merge `06354cc` |
| `integrity` is compiled again after the snapshot drop | `crates/dawsu-hitsounding/src/lib.rs:21` (`pub mod integrity;`); restored in `0d6a32b` |
| Pure API ready: `check(master, master_file, child_file, folder_files, options, cancel) -> IntegrityOutcome`, `import_options()`, and `IntegrityReport::{is_clean, discrepancies, import_would_change}` | `crates/dawsu-hitsounding/src/integrity.rs:36-38, 127-149, 168-190` |
| No caller outside tests | only `crates/dawsu-application/tests/document.rs:796` and `crates/dawsu-hitsounding/tests/integrity.rs` |
| The overview job exists: a worker thread, `rerun_requested`, a debounce, and visible-panel gating | `crates/dawsu-application/src/mapset_overview.rs:248-296, 342, 370-384, 491` |
| `DiffSummary` has no integrity field yet | `mapset_overview.rs:53-69` |
| `is_hs_row(version, hit_count)` exists for the master pick | `mapset_overview.rs:129` |
| Size: `mapset_overview.rs` is 1258 lines, tests start at :698, so about 690 non-test LOC; `async_jobs.rs` is capped at 660 | `crates/dawsu-application/tests/architecture.rs:33` |

**Drift from the 2026-12-04 plan:**

- **D1.** The native side shipped as `apps/native/src/overview_screen.rs` plus `overview_screen/{rows,view,ruler,…}.rs` (P3-02b), not `mapset_overview.rs`. The new UI goes in a new `apps/native/src/overview_screen/integrity.rs` instead of `mapset_integrity.rs`. `overview_screen.rs` is 710 lines with tests at :699, so it has about 700 non-test LOC and no room to grow: add only the module line and the calls.
- **D2.** The volume lane, Listen and sections were added after the plan (`overview_screen/volume_lane.rs`, `listen.rs`, `sections_ui.rs`). The integrity markers must not cover the volume lane. They draw in the hit row only.
- **D3.** The old plan has S3 waiting on S2 and "P3-02's job slice". Both are merged now, so S3 can start.

## 3. Design (unchanged from the 2026-12-04 plan; summary)

```mermaid
flowchart LR
  subgraph worker [overview worker thread]
    R[read rows + Arc OsuFile] --> P[pick_master]
    P --> C{cache hit?\nmaster_key, child_stamp, listing_hash}
    C -- no --> K[integrity::check\nimport_options]
    C -- yes --> X[reuse report]
    K --> S[RowIntegrity per row]
    X --> S
  end
  S -->|JobMsg| A[Application: MapsetOverview rows\nbump view_revision]
  A -->|ViewStateToken| N[native overview_screen/integrity.rs\nbadge, markers, picker, list]
  N -->|pick master| A
  N -->|click finding| O[open diff + centre playhead]
```

The design has three layers:

- **Application (S3).** New file `crates/dawsu-application/src/mapset_overview/integrity.rs`, declared from `mapset_overview.rs`. It contains:
  - `RowIntegrity { Master, Pending, NoMaster, NotChecked(reason), Report(Arc<IntegrityReport>) }`;
  - `pick_master` (the user's pick, else exactly one `is_hs` row with hits, else Ambiguous or None, per OD1);
  - a private cache keyed on `(master_key, child_stamp, listing_hash)`;
  - a worker step that runs as the last step of the existing overview job, never in `update`.

  Only the pick and the row state reach the UI, through accessors. `view_revision` rises on each change. A dirty open child is shown as `NotChecked("unsaved")`. A clean open child is read from disk (§8.1 M5a).
- **Native (S6).** New file `apps/native/src/overview_screen/integrity.rs`. It contains:
  - the badge (count, "Master", or a blocked state with the green-line text);
  - per-row markers, drawn into the existing row texture and re-uploaded only when that row's `integrity_rev` changes;
  - the master picker, shown only when the pick is Ambiguous or None;
  - the findings list, where a click opens the difficulty and centres its time.

  The overview still never edits a file.
- **RC guard (§3.5 of the old plan).** The check is read-only and places nothing. A fix stays a user action, in S7.

## 4. Tasks

| # | Task | Acceptance | Verified by |
|---|---|---|---|
| 0 | **Size and drift check** (about 15 min) | Non-test LOC of `mapset_overview.rs`, `overview_screen.rs`, `overview_screen/rows.rs` and `async_jobs.rs` are recorded. If any task would push a file over 800, or over its ratchet in `architecture.rs`, split that file first. | `cargo test -p dawsu-application --test architecture` |
| 1 | **S3 application: pick, cache, worker step** (about 2 h) | Every test name in the old plan §8.3 S3 passes. The names include `hitsounds_diff_is_auto_master`, `two_hs_diffs_make_master_ambiguous_and_show_no_findings`, `object_less_hs_diff_is_not_auto_master`, `user_master_pick_survives_refresh_and_clears_on_folder_change`, `every_child_gets_a_report_after_poll`, `child_rewritten_on_disk_rechecks_only_that_child`, `dirty_open_child_is_not_checked`, `adding_custom_sample_file_rechecks_all_children`. No `integrity::check` call on the UI thread. | `cargo nextest run -p dawsu-application mapset_overview` |
| 2 | **S3 timing log** | The job logs the integrity step's time per mapset (m9). On the 811-change catalyst fixture the step finishes off-thread without blocking a frame. | log line in the test output; existing `catalyst` probe |
| 3 | **S6 native: badge, markers, picker, list** (about 2 h) | Every unit and smoke test name in the old plan §8.3 S6 passes. `mapset_overview_draw_is_one_quad_per_row` and `overview_never_edits` stay unchanged and green. Markers stay out of the volume lane (D2). | `cargo nextest run -p dawsu-native`; `cargo clippy -p dawsu-native --all-targets -- -D warnings` |
| 4 | **New smoke test for D2** | `integrity_markers_do_not_draw_over_volume_lane` passes. | `cargo nextest run -p dawsu-native overview` |
| 5 | **Docs** | FEATURE-COVERAGE.md:18 no longer lists "wiring integrity into Mapset Overview health badges" as open. Import Master HS stays listed. | diff review |
| 6 | **Gate + GUI check** | Full gate is green. Manual check on a **copied** mapset with a `[Hitsounds]` difficulty and 3 children: badges show, the picker shows with 2 HS difficulties, a finding click opens the right difficulty at the right time, and no file mtime changes. | `node tools/verify-handoff.mjs --auto`; owner GUI check, with results and the SHA pasted in the PR |

Delivery: one branch, two commits (S3, then S6), one PR, and `/ready-review` before merge. Estimate: **about 4.5 h** plus review.

## 5. Risks and mitigations

| Risk | Mitigation |
|---|---|
| A large mapset (10+ difficulties, catalyst-sized) makes the job slow | The cache only re-checks pairs whose key changed; the `cancel` closure is wired to a job reset; the time is logged (task 2). |
| A stale report after a sample file is added or removed | `listing_hash` is part of the key (tests in task 1). |
| The master is the open, dirty document | Its key uses `history_version`; a memory edit sets `rerun_requested` after the debounce (old plan M5b). |
| `overview_screen.rs` has no room | Only the `mod` line and the calls go there; the logic lives in `overview_screen/integrity.rs` (task 0). |
| Pile-ups look like "nothing wrong" before S5 | They show as "layered, not compared" and count in `discrepancies()`, so a pile-up is never shown as clean (`integrity.rs:178`). |
| GPU texture churn | Re-upload per row only when that row's `integrity_rev` changes (old plan m2). |

## 6. Open questions for the owner

- **Q1. Add an MV-style "majority" check when there is no master?** MV compares every difficulty with all the others and warns when more than half have an addition that this one lacks. dawsu's decided rule (OD1) shows nothing until a master exists or is picked.
  - **Recommend: no, not in this slice.** The master pick already covers the usual hitsound-difficulty workflow. A majority rule adds a second meaning of "inconsistent" to the same badge.
  - If yes, it becomes a separate later slice that reimplements the behaviour, not the code.
- **Q2. Keep S4/S5/S7 as later slices?** **Recommend: yes.** This PR only shows results; Import comes after.

## 7. Open assumptions

- The old plan's test lists still match the shipped `overview_screen` structure. Task 0 confirms this, and any test name that has to change is listed in the PR with the reason.
- `is_hs_row` (`mapset_overview.rs:129`) still has the semantics the old plan assumed (named HS difficulty **and** hits for an auto master).
- The catalyst fixture used by the S1 probe is still in `tests/fixtures/` (not checked yet).

## 8. Revision 1 after /plan-review (2026-12-11): Changes requested, fixes folded in

The orchestrator checked every Critical and Major finding against the code. All of them hold. **This section overrides §3 and §4 wherever they differ.**

**Q3 (closed master), taken as recommended under the owner's chain approval: (b).** While the master is not the open document, every child shows `NotChecked("Open the master to compare")`. The findings list says this before a click opens a child. S4 (the closed-master loader) stays the next slice.

### 8.1 Fixes

- **C1. Rows are live meshes, not textures** (`apps/native/src/overview_screen/rows.rs:8-11`).
  - Markers are painter shapes that are not `Shape::Mesh` (`line_segment` / `rect_filled`), culled to the visible time the same way `row_mesh` is.
  - Marker time lists are cached per `(path, integrity_rev)` next to `rows::State`.
  - The real test is `draw_is_one_mesh_per_row` (`apps/native/src/smoke_tests/overview_screen.rs:641`). It stays unchanged.
  - The old "reupload" tests are dropped. New test: `marker_lists_rebuild_only_on_integrity_rev_change`.
- **M1. Closed master:** Q3 (b) above. Test: `closed_master_rows_are_not_checked`.
- **M2. The pinned row is not the master pick.** Native currently pins `rows.first().filter(is_hs)` (`overview_screen.rs:492`), and `is_hs` is also true for any named difficulty with no objects (`desktop_services.rs:19`).
  - The pinned row and the "Master" label follow `mapset_master()`.
  - Ambiguous or None pins nothing and shows the picker.
  - Test: `pinned_row_follows_master_pick_not_first_is_hs`.
- **M3. Early returns in `run_job`** (`mapset_overview.rs:588-591`).
  - The integrity step runs after `Rows` and before the star lookup, and sends its own `JobMsg::Integrity { generation, master_key, results }`.
  - Test: `integrity_runs_when_all_stars_known_and_without_songs`.
- **M4. Integrity does not live on `DiffSummary`.** `rebuild_open_row` replaces the open row every debounce (`mapset_overview.rs:449-466`).
  - Results go in a side map `HashMap<PathBuf, (RowIntegrity, integrity_rev)>` on the overview jobs state, read through `mapset_row_integrity(path)`.
  - Each message is tagged with `(generation, master_key)` and dropped when either no longer matches.
  - A master pick or a master key change sets `cancel` on the running job and `rerun_requested`.
  - Tests: `master_pick_during_job_discards_old_results`, `open_row_rebuild_keeps_integrity`.
- **M5. Nothing starts a job on a sample change.** `osu_watch` counts only `.osu` files (`osu_watch.rs:182`).
  - When `sample_watch` reports added files, set `rerun_requested`.
  - Removals are caught on the next refresh trigger. This is a known limit, written in the module doc.
  - Test: `adding_custom_sample_file_rechecks_all_children`, through `poll_mapset_overview` with no `.osu` write. The removal test is dropped.
- **M6. The open child's state is worked out when it is read.** While the open document is dirty, the accessor returns `NotChecked("Save to compare with the master")` with no job.
  - Test: `editing_clean_open_child_flips_to_not_checked_without_a_job`.

### 8.2 Minor fixes

- **m1.** The open master's `folder_files` is the same list `Source::from_document` gives (`output.rs:30-42`), pending samples included. `listing_hash` hashes that list. Test: `open_master_pending_sample_is_in_listing`.
- **m2.** Task 2 becomes an `#[ignore]` application timing test: copy the catalyst save-pack pair into a temp folder as 1 master + N children, run the job, and print the integrity time in ms.
- **m3.** Only `run_job` calls the integrity submodule's worker step. A `debug_assert!` checks that it is not on the thread that created `Application`.
- **m4.** Task 0 also measures `crates/dawsu-application/src/lib.rs` (legacy cap). Hook logic goes in the submodule.
- **m5.** The badge number is `discrepancies()`, with no extra "uncovered" term.
- **m6.** Superseding a job (M4) bounds the repeated re-checks while the master is being edited. The timing log stays.
- **m7.** The D2 test asserts every marker shape lies inside its row rectangle.
- **m8.** The cache travels in `JobInput` and comes back in `JobMsg::Integrity`, so a reset job cannot write into another folder's cache. A master change re-reads the children, which is accepted.

Revised estimate: **about 5.5 h**.
