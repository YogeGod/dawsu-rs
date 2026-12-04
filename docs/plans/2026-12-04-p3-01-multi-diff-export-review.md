# P3-01: Multi-diff workflow, Export Review clarity, F8 (plan)

Status: owner-approved 2026-12-04; /plan-review Changes requested, folded in as section 7 (section 7 wins where it differs from sections 3-4). Roadmap slice `P3-01` (`roadmap-tasks.json`), plan entry `PL-P3-01`.
Owner decisions: vault `DECISIONS.md`, entry "2026-12-04 P3-01 scope".

## 1. Goal and non-goals

**Goal.** Pushing hitsounds to other difficulties reads as one flow with one vocabulary:
- every hitsound option has one name everywhere;
- Export never shows a green "passed" next to 0 matched;
- the mapper can see *why* a source moment did not land, unmatched moments first, and jump to each one;
- F8 / Shift+F8 step through problems by default.

**Non-goals.** These belong to RC-01 or later:
- a mixed sample set / index conflict check;
- 1-click Auto-Fix;
- Verify with MV;
- the slider-part model;
- minimal green-line compilation (WF-01 item 4);
- A/B downbeat loop audition;
- removing `Copy hitsounds…`, which stays as a secondary tool;
- a Shared Base redesign.

## 2. Current state

### Entry points
- **Export…:** `apps/native/src/header.rs:106` and File menu `menus_data.rs:27`. Both call `request_export_preview` / `run_export` (`crates/dawsu-application/src/export.rs:449`, `:567`).
- **Copy hitsounds…:** `menus_data.rs:88`, then `apps/native/src/copy_dialog.rs:175`, then `app.copy_hitsounds` (`app_save_io.rs:2599`).
- **Shared Base layer…:** `menus_data.rs:89`, then `apps/native/src/shared_base.rs:190-208` (`base_layer.rs:553/590/741`).
- **New / Generate hitsound difficulty:** `menus_data.rs:85/87`.

### Shared engine
Export and Copy both use `dawsu_hitsounding::copy` (`CopyOptions`; app `export.rs:4,99,467`). Only the UI and labels differ.

### Labels
The same option has different names (native files):

| Option | Copy dialog | Export | Shared Base |
|---|---|---|---|
| Tolerance | "Timing tolerance (ms)" (`copy_dialog.rs:212`) | "Match within" (`export.rs:1197`) | "Leniency (ms)" (`shared_base.rs:199`) |
| Later wins | "Later moment wins on nearby hits" (`:225`) | "Later moment wins" (`:1200`) | – |
| Slider and spinner ends | "Mute unmatched slider and spinner ends" (`:244`) | "Mute un-hit slider ends" (`:1241`) + "Spinner ends" (`:1289`) | – |
| Slider audio | "Add timed samples at slider ticks / during slides" (`:238-239`) | "Slider slide, whistle and tick audio" (`:1422`) | – |

### Status badges
- The "Read-back check passed" card (`apps/native/src/export.rs:1633-1645`) depends only on `verification.passed` (`crates/dawsu-application/src/output.rs:707`).
- The "✓ Verified" badges (`:1383`, `:1492`) depend on the same value.
- Neither checks the matched count. "Match coverage" (`:1616-1629`) is hidden when matched + unmatched = 0.

### Per-moment data
- `match_moments` (`crates/dawsu-hitsounding/src/copy.rs:440`) pushes source indexes into `dropped` in two cases (`:448`, `:453`): when there is no target moment, and when the nearest one is outside `leniency`.
- `slider::plan` (`:811`) later saves some of the dropped moments onto slider bodies.
- `TargetPlan.dropped: Vec<SongTime>` (`:278`) keeps only the times: no distance, no reason.
- Displaced moments under LaterWins are counted in `collisions` (`:263`).

### F8 and next problem
- F8 has no default binding. Only a legacy keymap entry, `"reviewOutput":["None+F8"]`, maps it to "Open export settings" (`crates/dawsu-application/src/commands.rs:586`; test `crates/dawsu-application/tests/commands.rs:67-90`).
- "Next problem" exists only as a status-bar button (`apps/native/src/status.rs:188-192`).

### Dead stub
The "Generate export style" submenu (`apps/native/src/menus.rs:333-340`, `menus_data.rs:91`) has one radio item that does nothing.

### Size
Non-test lines against the 800 cap:

| File | Non-test lines | Over the cap? |
|---|---|---|
| `crates/dawsu-hitsounding/src/copy.rs` | 1092 | yes |
| `crates/dawsu-application/src/export.rs` | 1037 | yes |
| `apps/native/src/export.rs` | 1921 | yes |
| `copy_dialog.rs` | 304 | no |

The three files over the cap may not grow. New code goes in extracted submodules.

## 3. Design

```mermaid
flowchart TD
  M[copy::match_moments] -->|MomentOutcome per source moment| P[TargetPlan.moments]
  S[copy_slider::plan] -->|rescued -> OnSliderBody| P
  P --> A[dawsu-application export preview + copy_hitsounds]
  A -->|ExportTargetReview: counts + moments| R[native export/review.rs: unmatched-first list, jump]
  A -->|matched == 0 && source moments > 0| W[Warning card replaces green]
  O[native hs_options.rs: one options panel, canonical labels] --> E[Export window]
  O --> C[Copy dialog]
  K[commands.rs default keymap] -->|F8 / Shift+F8| N[app next_problem / previous_problem]
  N --> ST[status bar button uses same command]
```

### 3.1 Per-moment outcome (`dawsu-hitsounding`)

The engine reports one outcome per source moment:

```rust
pub enum MomentOutcome {
    Matched { target_time: SongTime, distance_ms: f64 },
    OutsideTolerance { nearest_target: SongTime, distance_ms: f64 },
    NoTarget,                        // target diff has no moments
    DisplacedByLaterMoment { target_time: SongTime }, // LaterWins collision
    OnSliderBody { target_time: SongTime },          // rescued by copy_slider::plan
}
pub struct MomentReport { pub source_time: SongTime, pub outcome: MomentOutcome }
```

- **Where it goes:** `TargetPlan` gets `moments: Vec<MomentReport>` in source order. `dropped` and the counts stay as they are, so no caller breaks.
- **Matching:** `match_moments` already knows each distance. It records the distance instead of throwing it away.
- **Behaviour:** which moments match does not change.
- **Missing sample and suppressed by override:** these reasons from the roadmap are left out. The copy engine never sees sample files or Shared Base overrides. See Open assumptions A1.

### 3.2 Honest status (`dawsu-application` + native)

- A new pure function, `export_status(matched, unmatched, verification) -> ExportStatus`, gives one of three results: `Ok`, `ReadBackFailed` or `NothingMatched { reason }`. It goes in a new file, `crates/dawsu-application/src/export/status.rs`.
- **Reasons:** `TargetEmpty`, `SourceEmpty`, `AllOutsideTolerance { nearest_ms }`.
- The summary card shows the result as a warning. The per-row badge shows it too.
- Green appears only for `Ok`, which needs matched > 0 **and** a passed read-back. A target with 0 source moments counts as `Ok`, labelled "nothing to copy".

### 3.3 Review list (native)

- **New file:** `apps/native/src/export/review.rs`, extracted from `export.rs` so the window shrinks.
- **Per target:** the list shows unmatched moments first (OutsideTolerance, NoTarget, Displaced), then OnSliderBody, then Matched (folded). Each row has the source time, the reason and the distance in ms.
- **Jump:** clicking a row, or pressing Enter on it, seeks the playhead to the source time. It uses the same seek the status-bar problem jump uses.
- **Size cap:** at most 2,000 rows are drawn. The list uses `ScrollArea::show_rows`, so no per-frame scan grows.

### 3.4 One options panel and one set of labels (native)

New `apps/native/src/hs_options.rs` draws the shared copy options once. The Export window and the Copy dialog both call it. Canonical labels:

| Option | Canonical label |
|---|---|
| Tolerance | **Match within (ms)** (Shared Base "Leniency" renamed too) |
| Later wins | **Later moment wins** |
| Ends | **Mute unmatched slider ends** + **Mute unmatched spinner ends** |
| 5% | **Keep target hits at 5%** |
| Slider audio | **Slider slide, whistle and tick audio** |
| Volumes | **Copy volumes** |

- Tooltips keep their current meaning.
- The labels live in one `const` table, which a test asserts against.
- **Dead stub:** delete the "Generate export style" menu (`menus.rs:333-340`, `menus_data.rs:91`) and its command if nothing else uses it.

### 3.5 F8 / Shift+F8 (`dawsu-application` commands)

- **New commands:** `nextProblem` and `previousProblem`, on F8 and Shift+F8 in the default keymap. The status-bar button calls `nextProblem` too, so there is one code path.
- **Legacy keymap:** an explicit `"reviewOutput":["None+F8"]` in a user keymap still wins, because user bindings override defaults. The test at `tests/commands.rs:67-90` stays green unchanged.
- **Empty state:** with no problems, F8 does nothing and shows a status line saying there are no problems.

## 4. Tasks

Each task is TDD: write the test red first, then the code, then the gate. Each slice is one PR to `main`, with `/ready-review` and a READY comment.

1. **S0 Make room.** Move `match_moments`, `Matches` and `nearest` to `crates/dawsu-hitsounding/src/copy/matching.rs`. Move the review and summary drawing from `apps/native/src/export.rs` to `export/review.rs`. No behaviour change.
   - *Accept:* all existing tests pass unchanged. `tests/architecture.rs` ratchets lower the caps of `copy.rs` and `apps/native/src/export.rs`.
   - *Verify:* `node tools/verify-handoff.mjs --auto`.
2. **S1 Moment outcomes.** Add `MomentOutcome` and `TargetPlan.moments`.
   - *Accept:* unit tests in `copy/matching.rs` and `copy.rs`:
     - an exact match gives `Matched` with distance 0;
     - a moment 6 ms off with leniency 5 gives `OutsideTolerance` with distance 6;
     - an empty target gives `NoTarget`;
     - under LaterWins, the earlier moment gives `Displaced`;
     - a slider-rescued moment gives `OnSliderBody`;
     - `moments.len()` equals the number of source moments;
     - the existing `matched` and `dropped` counts are unchanged.
   - *Verify:* `cargo nextest run -p dawsu-hitsounding`, then the lazer oracle (the copy output must be byte-identical).
3. **S2 Honest status.** Add `export_status` and wire the card and badges to it.
   - *Accept:*
     - application tests: 0 matched with a passed read-back gives `NothingMatched(TargetEmpty)`, never `Ok`;
     - `egui_kittest` smoke test: an export preview into an empty target shows the warning text and no "Read-back check passed".
   - *Verify:* `cargo nextest run -p dawsu-application -p dawsu-native`.
4. **S3 Review list + jump.**
   - *Accept:* a smoke test on a fixture with 1 out-of-tolerance moment checks that:
     - the first row reads "Outside tolerance · 6 ms";
     - clicking the row moves the playhead to its source time;
     - the list is keyboard reachable.
   - *Verify:* `cargo nextest run -p dawsu-native`, plus a manual GUI check on a copied map.
5. **S4 Shared options panel + labels + stub removal.**
   - *Accept:*
     - a smoke test finds each canonical label in both Export and Copy, and none of the old labels;
     - Shared Base shows "Match within (ms)";
     - "Generate export style" is absent from the Map menu;
     - the 1024 px compact ribbon test still passes.
   - *Verify:* `cargo nextest run -p dawsu-native`, plus a manual GUI check.
6. **S5 F8.**
   - *Accept:* `tests/commands.rs` checks that:
     - the default keymap maps F8 to `nextProblem` and Shift+F8 to `previousProblem`;
     - the legacy F8 test still passes;
     - a smoke test with 2 problems steps forward and back.
   - *Verify:* `cargo nextest run -p dawsu-application -p dawsu-native`.

Finally, set `roadmap-tasks.json` P3-01 `passes: true` after S0-S5 merge and the owner's GUI check.

## 5. Risks and mitigations

- **Performance.** `moments` adds one entry per source moment, about 2k on a dense map, per target diff.
  - *Mitigation:* the list is built once per preview job on the worker, never per frame. Drawing uses `show_rows`.
- **Output change.** Changing the copy output by accident is the biggest risk.
  - *Mitigation:* S1 only records outcomes. The lazer oracle and save-pack fixtures must stay byte-identical.
- **Renamed labels.** They could confuse existing users.
  - *Mitigation:* tooltips keep their meaning. The owner accepted the rename.
- **F8 clash.** F8 could clash with a user keymap.
  - *Mitigation:* user bindings override defaults, and an existing test covers that.
- **Splitting large files** could cause merge conflicts with parallel work.
  - *Mitigation:* S0 lands first and alone, with no behaviour change.
- **Honest status.** It could wrongly warn on legitimate zero-moment targets.
  - *Mitigation:* `SourceEmpty` counts as `Ok` ("nothing to copy"), and a test covers it.

## 6. Open assumptions

- **A1:** "Missing sample" and "suppressed by override" are left out. The copy engine has no sample file data and no Shared Base override data. They can be added in RC-01, where sample checks live.
- **A2:** the review list sits in the Export window only. The Copy dialog shows the same `export_status` line but no list. *If the owner wants the list in Copy too, S3 grows by about 1 hour.*
- **A3:** the seek on click uses the existing playhead seek (`status.rs:188-192` path), and A/B looping is out of scope.
- **A4:** "Generate export style" has no saved setting to migrate. Check this in S4 before deleting it.

Estimate:

| Slice | Time |
|---|---|
| S0 | ~1.5 h |
| S1 | ~2 h |
| S2 | ~1.5 h |
| S3 | ~2.5 h |
| S4 | ~2 h |
| S5 | ~1 h |
| **Total** | **~10.5 h**, plus reviews |

## 7. Revision 1 after /plan-review (2026-12-04)

The review was run by a fresh subagent; it found no Critical issues and 6 Major ones. I checked M1, M2 and M3 against the code myself (`copy_dialog.rs:154` vs native `export.rs:157`; `copy.rs:604`; app `export.rs:355,527`). The owner answered Q1-Q3 the same day.

### Owner decisions
- **Q1 Labels:** shared labels only for options that really are the same: **Match within (ms)**, **Later moment wins**, **Copy volumes**.
  - The different options get honest distinct names:
    - Copy's legacy mute: "Mute slider ends by beat divisor".
    - Export's structured mute: "Mute unmatched slider ends".
    - Copy's tick and slide switches: "Timed samples at slider ticks" and "Timed samples during slides".
    - Export's "Slider slide, whistle and tick audio" keeps its name and gets a "base generation" tooltip.
  - There is no shared panel widget, and Copy output does not change.
- **Q2 Zero landed:** warn, never block Export.
- **Q3 Displaced (LaterWins):** it counts as landed, in its own "Overridden" group.

### Design changes (supersede sections 3.1-3.5 where they differ)
- **3.1 Moment outcomes**
  - `distance_ms` is the rounded difference the match decision uses (`copy.rs:452`).
  - With `copy_hitsounds == false`, `moments` is empty.
  - `copy_slider::plan` returns `(source_index, target_time)` for each rescued moment, so `copy_slider.rs` is touched too.
  - Moments are stored in `WritePlan`, keyed by target path, not in `TargetCounts`. That keeps the struct literals at native `export.rs:1928,2148` working.
- **3.2 Verdict**
  - `target_verdict(moments, copied, file_verification) -> TargetVerdict`. The old names `export_status` / `ExportStatus` are already taken.
  - Precedence, highest first:
    1. `ReadBackFailed`
    2. `Refused`
    3. `NotCopied`
    4. `NothingLanded{TargetEmpty | AllOutsideTolerance{nearest_ms}}`
    5. `Ok`
  - Landed = Matched, Displaced or OnSliderBody.
  - The card is green only if every included target is `Ok`; otherwise a warning names the targets.
  - The base row badge stays verification-only. Badges use per-file verification.
  - The Export gate at app `export.rs:584` is unchanged.
- **3.3 Review list**
  - Sorted on the worker. Groups: Unmatched (show_rows), Overridden, On slider body, Matched (each in a `CollapsingHeader`).
  - Clicking a row seeks the playhead in model time, matching the `OutputProblem.time` the status bar already seeks to. Export stays open.
- **3.5 F8**
  - The problem cursor moves from `apps/native/src/lib.rs:194` into `Application`. It is `pub(crate)`, bumps `view_revision`, and resets when `output_problems()` changes.
  - F8 steps `output_problems()` only, not coverage issues (N / Shift+N, `lib.rs:743-749`) and not review rows.
  - F8 is ignored while a modal is open (`lib.rs:617`).
  - The status-bar button calls `app.command("nextProblem")`.
  - The new definitions go in a submodule if `commands.rs` (855 of a 868+25 ceiling) has no room.

### Task changes
- **S0** also adds a copy-output byte snapshot test. It runs `copy_hitsounds` over 2-3 fixtures under Merge, LaterWins and slider-audio options, snapshotting the target `.osu` bytes. This is needed because the lazer oracle has no copy cases.
  - Ratchet caps: `copy.rs`, native `export.rs`, and `crates/dawsu-application/src/output.rs` (about 2378 of a 2378+25 ceiling) if it changes. The ratchet is `crates/dawsu-application/tests/architecture.rs`.
- **S1** extra tests:
  - a 5.4 ms offset at tolerance 5 matches when rounding gives 5;
  - hitsounds off gives empty moments;
  - a rescued moment gives `OnSliderBody` with its placement time;
  - the S0 snapshot is unchanged.
- **S2** depends on S1. Tests:
  - every verdict branch, in precedence order;
  - all moments on slider bodies gives `Ok`;
  - a card with one `NothingLanded` target among several is not green;
  - the base badge is unchanged;
  - the `run_export_in` gate tests are untouched.
- **S4**
  - Labels per Q1.
  - The stub removal also touches `menus.rs:181` and the tests at `menus.rs:455-458`. Those tests cover the removed feature, and the PR body says so.
  - A4: grep preferences and keymaps for `exportStyle` first.
- **S5** extra tests:
  - a saved override `play=[F8]` beats the default `nextProblem`;
  - F8 is ignored while Export is open;
  - the cursor resets when the problem set changes.

**Estimate:** about 13-14 h (was 10.5 h).

**Still unverified:**
- the seek time base;
- non-test LOC of `output.rs` today;
- `exportStyle` in saved prefs;
- dense mapsets with 15+ targets (not measured).
