# Snapshot restore audit: what a1a8bc7 dropped (R-FIX-SNAPSHOT)

Date: 2026-12-05. Track: R-FIX-SNAPSHOT (branch `queue/R-FIX-SNAPSHOT`, base `a15d90d`).

Commit `a1a8bc7` ("chore: replace repository contents with F:\GitHub\dawsu-rs snapshot") replaced the tree of its
parent `e0b64ac` with an older local copy. Owner decision 2026-12-05: restore every merged feature, test and doc it
dropped; list anything that looks deliberately removed.

## Method

1. `git diff --name-status e0b64ac a1a8bc7`: 58 paths (M, A, D).
2. For each modified code file: compare the snapshot blob with every older version of that file on `main`
   (`git log e0b64ac -- <file>`). **Every modified file in the snapshot is byte-identical to an older `main`
   version** (table below). So the snapshot holds no snapshot-only edit in a modified file: undoing its hunks
   restores merged work and reverts no snapshot-only change.
3. Restore by reverse-applying the snapshot hunks per file (`git diff a1a8bc7 e0b64ac -- <files> | git apply`),
   never over files changed after the snapshot (`app_editing.rs`, `drum_view.rs`, `drum_preset_jobs.rs`, PR #254).
4. Files the snapshot added (A) are kept unchanged.

Verdicts: **a** = merged work lost, restored here; **a-open** = merged work lost, not restored here (reason given);
**b** = snapshot-only or post-snapshot work, kept; **c** = unclear, owner decides.

## Modified files

| File | Snapshot equals main at | Verdict | Commit(s) that added the lost code | Done |
|---|---|---|---|---|
| `.ravenseat/guards.json` | 075de07 | a | cd252c7 (G-2), 5de99e1 (G-3), e056729 (G-4) | Restored G-2, G-3, G-4 |
| `crates/dawsu-hitsounding/src/lib.rs` | d9a8411 | a | 6c59f0d (P3-03 S1) | `pub mod integrity;` back; its 16 tests compile again |
| `crates/dawsu-hitsounding/src/compile.rs` | ed46f72 | a | 6c59f0d | `problem_is_mixable` back |
| `crates/dawsu-hitsounding/src/drums.rs` | b2ef627 | a | e936e0d (R-I129-FU1) | `MAX_AUDIO*` consts public again |
| `crates/dawsu-songs/src/songs_index.rs` | 0f7d685 | a | 36b47e8 (P3-02 S1a) | `stars_for` + 2 tests back (the 91 lines) |
| `crates/dawsu-application/src/app_playback.rs` | a6e82a3 | a | 85ac32f (P3-04 S2), c2b1240 | `mod cue_schedule;` + call back; its 5 tests compile again |
| `crates/dawsu-application/src/mixes.rs` | 2ac8cbf | a | 6c59f0d | `can_render` uses `problem_is_mixable`; test `can_render_and_problem_is_mixable_agree` back |
| `crates/dawsu-application/src/osu_watch.rs` | 7b9ccde | a | 36b47e8 | `siblings_initialised` + test `osu_watch_flags_first_sibling_added_to_single_diff_set` back |
| `crates/dawsu-application/src/drum_library.rs` | 075de07 | a | e936e0d | uses the public `MAX_AUDIO*` consts again |
| `apps/native/src/drum_setup.rs` | 075de07 | a | e936e0d | Save carries "Include samples from preset"; kittest `kittest_drum_map_setup_save_includes_preset_samples` back |
| `apps/native/src/drum_setup_presets.rs` | 075de07 | a | e936e0d | picker back; separate "Save map with these samples…" button gone again (as merged) |
| `apps/native/src/event_color.rs` | a99cffd | a | bfb86c9 | `palette_lock` use back |
| `apps/native/src/smoke_tests/mod.rs` | 9932eed | a | 9eca7f5 | `palette_lock`, `settle_jobs` back |
| `apps/native/src/smoke_tests/drum_map_setup.rs` | 075de07 | a | 9eca7f5 | `settle_jobs` calls back |
| `apps/native/src/smoke_tests/fix04_follow_and_snap.rs` | c628ab3 | a | bfb86c9 | `palette_lock` use back |
| `apps/native/src/smoke_tests/start_prefs.rs` | 4c6ee50 | a | 2d1281f, bfb86c9 | `always_on_top_switch_survives_a_restart` + `palette_lock` back |
| `apps/native/src/smoke_tests/wave1_bugs.rs` | d6fb70e | a | bfb86c9 | `palette_lock` uses back |
| `crates/dawsu-application/src/lib.rs` | 075de07 | a-open | 36b47e8 | Not restored: see "Overview wiring" |
| `crates/dawsu-application/src/async_jobs.rs` | 075de07 | a-open | d2d2274 (P3-02 S1b) | Not restored: see "Overview wiring" |
| `crates/dawsu-application/src/app_save_io.rs` | f5ca09f | a-open | d2d2274 | Not restored: see "Overview wiring" |
| `crates/dawsu-application/tests/busy_guard.rs` | 075de07 | a-open | d2d2274 | Not owned by this track; part of the overview unit |
| `crates/dawsu-application/tests/architecture.rs` | ef70716 | c | 85ac32f | Snapshot raised the `app_playback.rs` cap 763 to 835. After the cue_schedule restore the file fits 763 again. Not owned: owner/orchestrator may lower it back to 763 |
| `Cargo.toml` | e2032d3 | c | edc68f5 (#251) | Workspace `serde` lost `alloc`, `serde_json` lost `float_roundtrip`. Only `dawsu-test-support` still enables `float_roundtrip`, so release builds parse floats without it. Not owned (protected) |
| `tools/git-hooks/pre-commit` | bd28b1a | c | mode 100755 -> 100644 | Exec bit lost. Not owned |
| `queue.config.json` | - | c | cd252c7, 5de99e1 | Quick gates `drum_rows_when_off` and `stale_job_status` (G-2, G-3) dropped; `panelMode` float -> beside. Not owned (protected); orchestrator restores the two gate lines |
| `assets/osu-defaults-cc-by-nc/LICENSE.txt` | - | b | - | Line endings only (`git diff --ignore-all-space --ignore-cr-at-eol` is empty); text unchanged |
| `crates/dawsu-application/src/app_editing.rs`, `drum_view.rs`, `drum_preset_jobs.rs` | 075de07 | a (done) | dd3eba6, 0f747c6 | Already restored by PR #254 (R-FIX-DRUMROWS); untouched here |

## Overview wiring (a-open)

The P3-02 S1b overview job is one unit across four files: `pub mod mapset_overview;` (application `lib.rs`), the
`mapset_overview` slot in `AsyncJobsState` (field, `is_active` term, `poll_mapset_overview()` in `async_jobs.rs`),
`mapset_overview_after_job` in `app_save_io.rs`, and the `NOT_IN_IS_BUSY` entry in `tests/busy_guard.rs`. The busy
guard is the quick gate and fails on an unlisted job slot, and this track does not own `tests/busy_guard.rs`. OVX-0 has
not started (2026-12-05), so the unit goes to OVX-0 (plan `2026-12-05-p3-02c-overview-export.md` §7.1 C1 step 1) or to a
task that owns `busy_guard.rs`. The patch is ready: `git diff a1a8bc7 e0b64ac -- crates/dawsu-application/src/lib.rs
crates/dawsu-application/src/async_jobs.rs crates/dawsu-application/src/app_save_io.rs
crates/dawsu-application/tests/busy_guard.rs` applies cleanly on this branch.

Until then the application `mapset_overview.rs` and `mapset_overview/sections.rs` stay uncompiled, so their 32 tests
do not run.

## Added by the snapshot (A): kept (b, uncompiled unless noted)

Never on `main` before `a1a8bc7`. Kept unchanged (no snapshot change reverted):
- `apps/native/src/mapset_overview.rs`, `apps/native/src/smoke_tests/mapset_overview.rs`: old overview panel, not
  declared. OVX-0 deletes the panel per §7.1 C1 step 2.
- `crates/dawsu-hitsounding/src/volume_group.rs`, `volume_raster.rs`, `volume_raster/place.rs`,
  `volume_raster/tests.rs`, `green_line_text.rs`: not declared in `lib.rs` (P3-05 drafts?). Owner: keep, wire or drop.
- `crates/dawsu-application/src/tests/volume_curve_probe.rs`: not declared in `tests/mod.rs`.
- `crates/dawsu-audio/tests/exclusive_schedule.rs`: an integration test, so it compiles and runs.
- `tools/ravenseat-gander-feed.mjs`, `tools/roadmap-page.mjs`, `.obsidian/*`.
- Docs: `docs/plans/2026-12-04-p3-02b-overview-screen.md`, `docs/plans/2026-12-04-v2-scope.md`,
  `docs/queue/plain-words.md`.

## Docs and agent files

Handled by branch `docs/idea-mine-2026-12-05` (not touched here): `.claude/agents/*` (5 deleted files),
`CLAUDE.queue.md`, `README.md`, `docs/plans/2026-12-04-p3-04-audition-sections.md`,
`docs/plans/2026-12-04-p3-05-volume-automation.md`, `docs/queue/plan-register.md`, `docs/queue/queue.md`.

## Post-snapshot changes kept (b)

`apps/native/src/debug_drawer.rs` (release-build fix 87c79ba), `tools/setup-roadmap-harness.ps1` (87c79ba), the
PR #254 test in `drum_preset_jobs.rs`.

## Owner list (c)

1. Overview wiring unit (needs `tests/busy_guard.rs`): OVX-0 or a new task.
2. `Cargo.toml` serde features from #251 (`float_roundtrip` affects release float parsing).
3. `tests/architecture.rs` cap for `app_playback.rs`: back to 763?
4. `queue.config.json`: restore the G-2/G-3 quick-gate lines; `tools/git-hooks/pre-commit` exec bit.
5. Uncompiled snapshot additions (volume_* drafts, `volume_curve_probe.rs`, old native overview panel).

## E: main (remotes/e/rewindmain)

Track R-FIX-EMAIN, 2026-12-05. Owner decision 2026-12-05 (chat, "Also restore E: main"). The old E: checkout's main
(tip `1700a94`, 2026-12-04 23:05) forked from GitHub `main` at `e0b64ac` and holds 51 commits (8 merges) that `main`
lacks. Base of this track: `main` @ `74a4173`.

### Method

1. `git log --no-merges main..remotes/e/rewindmain` (43 commits) and `git diff --name-only main remotes/e/rewindmain`
   (40 paths).
2. For each differing path, compare the blobs at the fork `e0b64ac`, `main` and E: main.
   - `main` equals the fork: only E: changed the file, so E's version is taken whole. Nothing newer on `main` can be
     reverted this way.
   - E: equals the fork: `main` is newer (R-FIX-DRUMROWS, R-FIX-SNAPSHOT, R-OVX-WIRE, R-P3-04-S3a/b,
     R-FIX-SNAPSHOT-2, #252, #253). `main` kept.
   - Both changed: decided by hand (below).
3. A commit whose files are not in the `main`-to-E: diff is already on `main` by content: the F snapshot `a1a8bc7`
   brought those files in, but the snapshot did not declare the modules (see "Added by the snapshot" above). This
   section supersedes the "not declared" lines above for `volume_group.rs`, `volume_raster*`, `green_line_text.rs`,
   `volume_curve_probe.rs` and the old native overview panel: they are now declared and their tests run.

### Commits

| Commit | What | Verdict | Done |
|---|---|---|---|
| 9a009dc | P3-05 S0 Level floor, `level_at`, green-line text helpers | a | `mod green_line_text;`, `LEVEL_MIN_VOLUME`, `level_at` + 3 tests, `compile.rs` uses the shared helpers |
| b320bca | P3-05 S0 ignored probe (legacy envelope Export x2) | a | `mod volume_curve_probe;` in `crates/dawsu-application/src/tests/mod.rs`, next to `main`'s `overview_playback` |
| 7f0671d | P3-05 S0 plan note | b | Plan file identical on `main` |
| c3d08e5, b32efbf, 981b384 | P3-04 S1 exclusivity tests | b | `crates/dawsu-audio/tests/exclusive_schedule.rs` identical on `main` |
| e28b91e | P3-04 S1 plan note | b | Identical on `main` |
| 4ea60cc, 70ce18b | P3-05 S3 group editing math | a | `pub mod volume_group;`; its tests compile and run |
| 0daebb5, 53a74b4 | P3-05 S1a volume-curve rasterizer (+ r1 fix) | a | `pub mod volume_raster;`; 35 `volume_raster` tests listed and green |
| e3bf32c, 20d8f0a, 2c78c39, 4289da6 | P3-02 S2 in-editor mapset overview panel | a | `mod mapset_overview;` + `mapset_overview::show(...)` in `apps/native/src/lib.rs`, smoke test module, `OVERVIEW_H` / `DEFAULT_WITH_OVERVIEW` harness sizes (E's merged test changes, taken verbatim) |
| 0112ba9, 49c474f | P3-02 S2b star ratings, remembered on/off and height, View row | a | `show_mapset_overview` / `mapset_overview_height` preferences + round-trip test, `Start::songs_cache`, View › Mapset overview toggle (menus test 11 -> 12 ids) |
| a688557 | P3-02 FLAKY-QUAD quad test fix | a | Smoke test file identical on `main`; compiled again via the smoke test module |
| 3abb93c, 2aa5f05 | P3-02 CHROME-CACHE icon textures per egui Context | a | `apps/native/src/chrome.rs` taken from E: |
| aa7088a | F12 drawer compiles in release builds | b | `main`'s 87c79ba makes the same `cfg(debug_assertions)` fix; E's version is that fix plus rustfmt. `main` kept |
| e4cd1f6 | Guard G-3 narrowed to its stale-job-status lesson | a | `.ravenseat/guards.json` taken from E: (`main` equalled the fork) |
| 5ced885, 93aa2c8, c750114, ac30aff, 4b25599 | P3-02b Overview screen plan | b | `docs/plans/2026-12-04-p3-02b-overview-screen.md` identical on `main` |
| 0425414 | dawsu 2.0 scope | b | Identical on `main` |
| 97e5b4d, c314437, 5f40072, 07db5dc, cfb5a41 | Gander feed, roadmap page | b | Identical on `main` |
| c989bb9, 79a7ad7 | `docs/queue/plain-words.md` | b | Identical on `main` |
| 50a6cd4, cd1f80e | `.claude/agents/*`, `CLAUDE.queue.md` | b | Identical on `main` (PR #255 area) |
| 1700a94 | Revert "Ravenseat 0.21.0" (`docs/queue/*`) | b | Files identical on `main` |
| 48ad040 | `CLAUDE.md` "hold the owner's hand" section | c | Not owned; `main` also has a newer repo line. Owner list item 6 |
| 0888f81, 646b715, 2305f53, 3c20061 | `queue.config.json` | c | Not owned, protected. Owner list item 7 |
| (no commit) | `.obsidian/*` | c | Exist on `main` only; not touched |

Paths where `main` is newer and was kept: `AGENTS.md`, `README.md`, `apps/native/src/export.rs`,
`apps/native/src/debug_drawer.rs`, `assets/osu-defaults-cc-by-nc/LICENSE.txt`, application `app_playback.rs`,
`drum_preset_jobs.rs`, `export.rs`, `keysound_ops.rs`, `mapset_overview.rs`, `mapset_overview/playback_target.rs`,
`tests/overview_playback.rs`, `tools/setup-roadmap-harness.ps1`, and the docs `p3-02c-overview-export.md`, this audit,
and `docs/research/*`.

### Owner list (E: main)

6. `CLAUDE.md`: add 48ad040's "Ravenseat: hold the owner's hand" section? (Keep `main`'s GitHub repo line.)
7. `queue.config.json`: E: main changed reviewers (3c20061), an away loop (0888f81) and settings resets
   (646b715, 2305f53). Compare with `main` and pick.
8. The old in-editor overview panel code is back (P3-02 S2/S2b). Decided in fix round 1 (owner answer relayed by the
   orchestrator): it ships **hidden by default** (`Preferences::show_mapset_overview` default `false`, also for old
   preference files); View › Mapset overview still shows it. The tests assert hidden by default and shown after the
   toggle. Plan `2026-12-05-p3-02c-overview-export.md` §7.1 C1 (Q0) has OVX-0 delete
   `apps/native/src/mapset_overview.rs` later: remove `mod mapset_overview;` and the `mapset_overview::show(...)` line
   in `apps/native/src/lib.rs`, the View row (`menus.rs`, `menus_data.rs`) and `mod mapset_overview;` in
   `apps/native/src/smoke_tests/mod.rs`.
