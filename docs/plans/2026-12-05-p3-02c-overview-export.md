# P3-02c: Start → Overview → difficulty, and the Overview as a second Export screen — plan

Status: **owner-approved 2026-12-05; /plan-review Changes requested, folded in as §7 (§7 wins where it differs from §§2-6).** Not queued yet (owner: "Write plan only"). No code changes yet.
Date: 2026-12-05. Baseline: `main` @ `a1a8bc7` (F snapshot). Plan entry: PL-P3-02 (extends P3-02b).
Builds on [2026-12-04-p3-02b-overview-screen.md](2026-12-04-p3-02b-overview-screen.md) (P3-02b, with its Revision 1 in §8) and [2026-12-04-p3-01-multi-diff-export-review.md](2026-12-04-p3-01-multi-diff-export-review.md) (P3-01). Where this plan and P3-02b differ, P3-02b wins unless the difference comes from the export work in §3.2.

Owner request (2026-12-05):

> start screen --> new mapset diff overview screen --> select difficulty from there
>
> new mapset overview screen will also serve as a secondary supplementary export screen

Owner references: the mockup screenshot "dawsu-rs · Mapset-as-Tracks Overview" (Song row, pinned `[Hitsounds]` master, SR-sorted rows with `S` / Import from HS / Vol, info strip) and the current Start screen screenshot.

## 1. Goal and non-goals

**Goal.**
1. **Flow:** Start screen → (open any mapset) → **Overview screen** → pick a difficulty → editor. This is P3-02b's flow. It is built on track `R-P3-02b-SCR-1a` but **not merged**, so the first job is to land it on the new `main`.
2. **Overview as a second Export screen:**
   - an **Export…** button on the Overview, which opens the **same** Export window the editor uses;
   - each difficulty row says whether it is **in the export**, and has a toggle for it;
   - each row shows its **last export result** (matched / unmatched / written);
   - clicking that result opens the Export window's review for that difficulty.

   "Secondary" means the editor's Export… stays the main entry, and nothing about it changes.

**Non-goals:**
- A second export engine, a second Export window, or a separate set of export options. The Overview reuses `export::window`, `Choices` and `Application::request_export_preview` / `run_export` unchanged.
- Exporting from a source other than the `[Hitsounds]` master (§3.2 E1).
- Batch export of several mapsets.
- Anything P3-02b leaves out (Vol presets, section names, our own SR calculator).
- Hit placement or editing on the Overview. It stays read-only for hit objects (AGENTS.md guardrail 2). Its only file writes are the reviewed Export write, with backups.

## 2. Current state

### 2.1 On `main` @ `a1a8bc7`
- **No Overview screen.** `apps/native/src/overview_screen.rs` and `editor_screen.rs` are absent.
- **The old in-editor panel** `apps/native/src/mapset_overview.rs` is still there.
- **The Start screen** is `apps/native/src/start.rs`.

### 2.2 On track `R-P3-02b-SCR-1a` @ `961cfd0` (in review, not merged)
The track holds **46 commits** not in `main` (5 from SCR-1a, 41 from other tracks) on top of base `e0b64ac`; see §7.1.

**Overview screen** (`apps/native/src/overview_screen.rs`, 340 lines):
- `Screen { Editor, Overview }`, `PendingOpen { path, ms }` and `Ask::Open { path, ms }`;
- `State::arm_origin` for new-mapset opens (§8.2 M1);
- shortcut `F2` (`overview_screen.rs:17`).
- Row drawing lives in `overview_screen/rows.rs`.

**Editor body:** moved out of `lib.rs` into `editor_screen.rs`.

**Export is not on the Overview there:**
- `header.rs` returns before drawing **Export…** when `!editor` (track `header.rs:106-108`).
- `lib.rs` still draws `export::window(&ctx, &mut self.app, &mut self.export)` every frame (track `lib.rs:1030`). So the window works if it is opened, but nothing on the Overview opens it.

**It does not merge cleanly onto `a1a8bc7`.** `git merge-tree` reports 3 conflicts:
- `.ravenseat/guards.json` (content);
- `apps/native/src/smoke_tests/mapset_overview.rs` (add/add);
- `tools/roadmap-page.mjs` (add/add).

### 2.3 Export today
- **Source and targets:**
  - The source is the **open document**.
  - Targets are `Application::export_targets()` (`crates/dawsu-application/src/export.rs:549`): every difficulty in the mapset except the source and Generate's output.
- **Leaving a target out:**
  - Done natively by file name in `Choices.left_out` (`apps/native/src/export.rs:36`), filtered by `included_targets` (`apps/native/src/export.rs:147`).
  - `Choices` is a field of the native `Export` struct (`apps/native/src/export.rs:242-270`). That struct is also where the window keeps `open`, the per-target diff drawers and the review list (`moments: review_list::ReviewList`).
- **Per-target results:**
  - `Application::export_status()` (`export.rs:527`) exposes `preview: Option<&ExportPreview>`, `stale`, `running`, `writing` and `written`.
  - The preview's `plan.targets[i]` are `TargetCounts { path, matched, unmatched, changed, collisions, … }` (`crates/dawsu-application/src/output.rs:1192`).
- **A preview goes stale** when the open document, its generation, its edit version, its HS mode or a merge setting changes (`export.rs:509-525`).
- **Rows:** the overview rows are `DiffSummary` with `is_hs` (`crates/dawsu-application/src/mapset_overview.rs:42,48`). `order_rows` pins HS first (`:125`).

### 2.4 Size caps
- `apps/native/src/export.rs` has about 1350 non-test lines (`mod tests` at :1351), ratchet 1349 + 25 (`crates/dawsu-application/tests/architecture.rs:17,22`): about 24 lines of room (§7.2 M5).
- The `lib.rs` headroom must be re-measured after SCR-1a lands (P3-02b R6).

## 3. Design

```mermaid
flowchart TD
  St["Start screen: Open map / Recent / .osz / drop / osu! link"] -->|"request_open(picked .osu) + arm_origin"| Ov["Overview screen (P3-02b SCR-1a)"]
  Ov -->|"double-click / Enter / Open in editor"| Ed["Editor (that difficulty)"]
  Ed -->|"Overview button / F2 / View › Overview"| Ov
  Ov -->|"Export… (header)"| Q{"anchor is the master [Hitsounds]?"}
  Q -->|yes| W["export.open = true (same export::window)"]
  Q -->|"no"| R["request_open(master) with PendingOpen{then: Export}; stay on Overview"] --> W
  Ov -->|"row 'In export' toggle"| L["Export.choices.left_out (same field the window uses)"]
  W -->|"export_status().preview.plan.targets"| B["row result badge: matched · unmatched · written"]
  B -->|"click badge"| F["export.open = true, focus that target's review"]
```

### 3.1 Part A: land the flow (no new behaviour)
- **What:** rebase track `R-P3-02b-SCR-1a` onto `a1a8bc7` and resolve the 3 conflicts.
  - `.ravenseat/guards.json`: union of both sides' guard entries.
  - `smoke_tests/mapset_overview.rs`: keep the track's version. It moves or replaces the panel tests per P3-02b §8.2 M6 / m2. Then check that every assertion that exists on `main` either exists on the track or is listed as removed with a reason. Never weaken one (AGENTS.md "No Weakened Tests").
  - `tools/roadmap-page.mjs`: take `main`'s version. It is a tooling file outside this feature. Diff the two sides first, and keep any track-only change.
- **Then:** run the gate, `/ready-review`, and merge into `main` through a PR as the merge gate requires.
- **Then the queue's remaining P3-02b slices run:** SCR-1a2 (panel removal), SCR-1b and SCR-2, as P3-02b §4 orders them. This plan adds nothing to them.

### 3.2 Part B: the Overview as a second Export screen (new)
- **E1. The source is the master.**
  - The source is always the `[Hitsounds]` master row: P3-03's resolved master, else the first `is_hs`, as in P3-02b §8.3 m4.
  - Export copies the master's hitsounds into the other difficulties, so this matches the Overview's "master pinned on top" model.
  - **If the anchor is the master:** Export… sets `export.open = true`.
  - **If the anchor is not the master:** Export… calls `request_open(master)` and **stays on the Overview**, then opens the window once the master is the open document.
    - This reuses P3-02b's `PendingOpen`, with a new field `then: Then { Editor, Export }`. The Overview's rows keep `Then::Editor`.
    - The anchor's save prompt and the busy toast apply as they do for any open (P3-02b §8.2 M2).
- **E2. With no master,** Export… is disabled, with the reason "Needs a [Hitsounds] difficulty to export from". This matches SCR-2's Import rule.
- **E3. The "In export" toggle per row.**
  - A small checkbox in each non-master row header, labelled by tooltip "Include in export".
  - It reads and writes the **same** `Export.choices.left_out` the window uses. Unticking a row on the Overview unticks it in the window, and the other way round. There is no second copy of the state.
  - Problem rows (unreadable, unsupported mode) show the checkbox disabled, with the row's existing reason.
  - The master row has no checkbox, because it is the source.
  - The Generate output is already left out of `export_targets()`. Its row shows "Generated" instead of a checkbox.
- **E4. The result badge per row.**
  - **What it shows:** from `app.export_status()`, when the preview is current (`!stale`) and its `plan.source` is the master:
    - `matched N · unmatched M` from that row's `TargetCounts`;
    - "Written" after a write of this preview, using `written`/`write_id` as the window's write feedback does.
  - **Colours:** use P3-01's status rule. Green only when matched > 0 and the read-back passed. A warning when the source has moments and 0 matched. Otherwise neutral.
    - If P3-01's `export_status(matched, unmatched, verification)` function has not landed yet, the badge uses the same rule inline in the new file. It is replaced when P3-01 lands.
  - **When it shows nothing:**
    - no preview;
    - a stale preview, which shows "Out of date" in muted text, with the stale reason on hover;
    - a row that is not a target.
  - **Click:** opens the window and focuses that target's review. That means expanding its card and scrolling to it, through a new `Export::focus_target(path)`.
- **E5. Where the code goes.**
  - New file `apps/native/src/overview_screen/export_strip.rs`:
    - the header button;
    - the per-row checkbox and badge drawing;
    - the pure functions `row_export_state(row, &ExportStatus, &Choices, master) -> RowExport`, which the tests call directly.
  - `Export` gets two small `pub(crate)` methods, `left_out_mut()` and `focus_target(path)`. They go in a new `apps/native/src/export/overview_bridge.rs` submodule (an `impl Export` block), so `export.rs` does not grow.
  - **Input isolation stays as P3-02b SD7.**
    - Export… and the checkboxes are mouse-only.
    - No new key binding in this plan.
    - The window's own controls work as in the editor. It is a reviewed write with backups, the one write P3-02b already allows on the Overview.
- **E6. No new `Application` state.**
  - Everything is read from `export_status()` and `export_targets()`.
  - The open goes through `request_open`.
  - `view_revision` / `ViewStateToken` are untouched.

### 3.3 Why this shape
- One Export window and one `Choices` means the two screens can never disagree about options or targets.
- Using the master as the source is what users mean by "export" on a master-pinned overview. Opening it as the anchor reuses P3-02b's open path and save prompt instead of adding a "preview from a non-open document" mode to `dawsu-application`, which would touch the staleness rules in `export.rs:509`.

## 4. Tasks

Every slice is one branch and one PR, built test-first. Step 0 of each: `cargo test -p dawsu-application --test architecture`, recording the room in the touched files. Each runs its targeted tests during TDD, then `node tools/verify-handoff.mjs --auto` once before handoff.

**OVX-0: land R-P3-02b-SCR-1a on `a1a8bc7`.** Orchestrator merge, about 30-45 min plus review.
- Steps: rebase or merge `main` into the track, resolve the 3 conflicts as in §3.1, run `cargo nextest run -p dawsu-native` and the full gate, `/ready-review` on the PR, then merge.
- Acceptance:
  1. On `main`, opening a mapset from the Start screen shows the Overview.
  2. Double-click on a row opens that difficulty.
  3. F2 goes back.
  4. All P3-02b SCR-1a tests pass.
  5. No assertion from `main`'s `smoke_tests/mapset_overview.rs` is lost without a listed reason.
- Verify with the track's existing tests:
  - `opening_a_mapset_shows_the_overview_screen`
  - `double_click_row_opens_it_in_editor_and_centres_time`
  - `overview_button_returns_from_editor`
  - `overview_keys_never_edit`

  Then a manual run of the release exe on a **copied** map: Start → Open map → the Overview shows → double-click Expert → the editor opens at the clicked time → F2 → back on the Overview.

**OVX-1: Export… on the Overview, master as source (`dawsu-native`).** K, about 75 min. Needs OVX-0.
- **Changes:**
  - `export_strip.rs` (the header button and E2);
  - the `PendingOpen.then` field and its handling in `overview_screen.rs`;
  - the `lib.rs` `Ask` arm. Measure its room in step 0 and move the arm into `overview_screen::apply` if it is short.
- **Tests (red first):**
  - `overview_export_opens_the_export_window_when_master_is_open`
  - `overview_export_opens_master_first_and_stays_on_overview`
  - `overview_export_dirty_anchor_prompts_and_cancel_opens_nothing`
  - `overview_export_disabled_without_master_with_reason`
  - `overview_export_busy_shows_toast_and_opens_nothing`
  - `overview_export_never_switches_to_editor`
- **Acceptance:**
  1. From the Overview with any anchor, Export… ends with the Export window open, the master as its source, and the screen still on the Overview.
  2. No file changes until the user writes from the window.

**OVX-2: per-row "In export" toggle and result badge (`dawsu-native`).** K, about 90 min. Needs OVX-1.
- **Changes:**
  - E3 and E4 in `export_strip.rs`;
  - `export/overview_bridge.rs` with `left_out_mut()` and `focus_target(path)`.
- **Tests (red first):**
  - unit tests on `row_export_state`, using the existing preview fixtures in `apps/native/src/export.rs` tests:
    - `row_state_none_without_preview`
    - `row_state_out_of_date_when_preview_is_stale`
    - `row_state_counts_match_target_counts`
    - `row_state_warns_on_zero_matched_with_source_moments`
    - `row_state_written_after_write`
    - `master_row_has_no_toggle`
    - `generated_row_shows_generated_not_toggle`
  - smoke tests:
    - `overview_toggle_and_window_share_left_out` (untick on the Overview → the window's target is unticked, and back)
    - `badge_click_opens_window_focused_on_that_target`
    - `problem_row_toggle_disabled_with_reason`
    - `overview_export_toggles_never_edit` (the `.osu` bytes and `history.version()` are unchanged after toggling and clicking badges)
- **Acceptance:**
  1. The Overview shows which difficulties the next export writes into, and their last result.
  2. A toggle on either screen shows on both.
  3. A badge click lands on that difficulty's review.

**Order:**
1. OVX-0
2. OVX-1
3. OVX-2

OVX-1 and OVX-2 can run in parallel with SCR-1a2 / SCR-1b only if they own disjoint files. `overview_screen.rs` is shared, so run OVX-1 after SCR-1a2 or give it ownership of that file's `PendingOpen` block only. **Estimate:** about 3.5 h of work plus reviews.

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R1 | Conflict resolution in OVX-0 silently drops or weakens tests from `main` | Assertion-by-assertion comparison of the two `mapset_overview.rs` versions, with removals listed in the PR | `/ready-review` checklist; nextest pass count |
| R2 | Opening the master to export loses unsaved anchor edits | Reuse `request_open`'s save prompt; cancel leaves everything as it was | `overview_export_dirty_anchor_prompts_and_cancel_opens_nothing` |
| R3 | The Overview badge shows a result for a stale or other-source preview | Show counts only when `!stale` and `plan.source == master`; otherwise "Out of date" or nothing | `row_state_out_of_date_when_preview_is_stale` |
| R4 | Two copies of target selection drift apart | No copy: the Overview edits `Export.choices.left_out` in place | `overview_toggle_and_window_share_left_out` |
| R5 | `apps/native/src/export.rs` (over the cap) grows | New `export/overview_bridge.rs` submodule only; the architecture test ratchet | `cargo test -p dawsu-application --test architecture` |
| R6 | Export keys or the window leak edits into the hidden anchor | The window is the existing reviewed write; no new keys; P3-02b `overview_keys_never_edit` stays green | `overview_export_toggles_never_edit` |
| R7 | A green badge on 0 matched (P3-01's original bug) reappears on the Overview | Use P3-01's status rule | `row_state_warns_on_zero_matched_with_source_moments` |
| R8 | A release-only compile break (as `debug_drawer.rs` `Style::debug` was on 2026-12-05) | Run `cargo build -p dawsu-native --release --locked` once in OVX-0 | build exit code |

## 6. Open assumptions and owner questions
1. **"Secondary supplementary export screen"** is read as: the same Export window, opened from the Overview, plus per-row include toggles and result badges. Owner: is a full export panel **inside** the Overview (options and Write button on the screen, no window) wanted instead? That would be a larger slice, and would need `export.rs` split first.
2. **The source is always the master** (E1). Owner: should exporting from a non-master row as source ever be allowed from the Overview? Assumed no.
3. **"Select difficulty from there"** is P3-02b's double-click / Enter / Open in editor. No new selection model.
4. **The OVX-0 conflict resolution** assumes the track's `smoke_tests/mapset_overview.rs` is a superset or reasoned replacement of `main`'s. Unverified until the per-assertion comparison.
5. **`main` @ `a1a8bc7` has 2 failing tests** in `-p dawsu-application --test drum_rows_when_off`. Both are guard-test drift, not this feature:
   - `lane_replacement_takes_drum_row_groups_from_its_caller`
   - `drum_map_setup_reads_drum_rows_even_when_the_drums_view_is_off`

   OVX-0's "green gate" needs those fixed first, or recorded as known failures by the owner.
6. P3-01's `export_status` helper may not have landed. If not, E4 uses the same rule inline in `export_strip.rs`.

## 7. Revision 1 (plan review 2026-12-05, Changes requested; supersedes §§2-6 where they differ)

The orchestrator checked every Critical finding against the code before folding it in. C1 was checked on merge tree `43ed3bf`: it has no `mod mapset_overview` in `crates/dawsu-application/src/lib.rs` and no overview job in `async_jobs.rs`, while `overview_screen.rs` imports `dawsu_application::mapset_overview`, and `apps/native/src/mapset_overview.rs` is present. C3 was checked in the code: `close_cleanup` (`apps/native/src/export.rs:395`) calls `cancel_export_preview`, and `ExportSlot::clear` (`crates/dawsu-application/src/export.rs:251-259`) sets `preview` and `written` to `None`.

### 7.1 Critical

- **C1. The OVX-0 merge does not compile, and it silently keeps the snapshot's deletions.**
  - **Cause:** `a1a8bc7` is a full-tree snapshot. It removed things relative to `e0b64ac` that the track never touched, so git keeps the deletions without a conflict:
    - `pub mod mapset_overview;` in `crates/dawsu-application/src/lib.rs`;
    - the `mapset_overview` job in `async_jobs.rs`: the field, its `is_active` term and `poll_mapset_overview()`;
    - other code: the `smoke_tests/mod.rs` helpers `palette_lock` and `settle_jobs`, the `start_prefs.rs` tests, `busy_guard.rs` lines, `songs_index.rs` and `drum_preset_jobs.rs`.
  - **Effect:** the merge also brings back the orphan file `apps/native/src/mapset_overview.rs`, the old panel.
  - **Owner decision Q0 (2026-12-05), "Only restore overview":** the F snapshot is authoritative for everything it removed, **except the overview wiring**. OVX-0:
    1. restores `pub mod mapset_overview;` and the `async_jobs.rs` overview job (field, `is_active` term, poll);
    2. deletes the orphan `apps/native/src/mapset_overview.rs`;
    3. attaches a ledger to the PR: every file in `git diff --stat main <merge>`, and for each one the side kept (main, track or restored), with a reason.
  - **Verify:**
    - `cargo check --workspace --tests` on the merge commit;
    - `git ls-tree` shows no `apps/native/src/mapset_overview.rs`;
    - `opening_a_mapset_shows_the_overview_screen` passes, which needs the rows to fill.
- **C2. The test-loss guard pointed at an uncompiled file.** `main`'s `smoke_tests/mapset_overview.rs` is not declared in `smoke_tests/mod.rs`.
  - **Change:** OVX-0 compares **test names** across `e0b64ac`, `a1a8bc7` and the merge for `apps/native/src/smoke_tests/` and every `crates/*/tests`. It lists each removed test with its reason. Under Q0, removals that come from the snapshot are listed as "removed by the F snapshot (owner Q0)".
  - **Verify:** `cargo nextest list -p dawsu-native` and the workspace test counts before and after, in the PR.
- **C3. E4 badges cannot read `export_status()`.**
  - **Why:** closing the window clears the preview and `written`, and the open window is a modal over the rows. `written` is one total, not one per target. The read-back result is on `PlannedFile::verification()`, not on `TargetCounts`.
  - **Change:** a native-only `LastExport` in `overview_screen::State`. It holds `source`, the source `version`, `per_target: Vec<{ path, matched, unmatched, verified: Option<bool> }>` and `written_write_id: Option<u64>`.
  - **Capture:** on any frame where the window's preview is current (`!stale`) and `plan.source == master`, join the verification from `plan.files` by canonical path. Mark it written when `status.write_id` matches and `written.is_some()`.
  - **Invalidate:** when the master's `history.version()` or `document_generation()` changes.
  - **Edited target:** if a target row's `DiffSummary` stamp changes after the write, show "Written · file changed since".
  - **Tests:**
    - `badge_survives_closing_the_export_window`
    - `badge_shows_written_after_write_then_close`
    - `badge_clears_when_master_is_edited`

### 7.2 Major

- **M1. E3's shared `left_out`.** `Export.choices` reloads only inside `window()` when `for_map` changes (`apps/native/src/export.rs:421-457`), and it is saved only through `request_export_preview`.
  - **Change:**
    - Extract the `for_map` sync into `apps/native/src/export/overview_bridge.rs` as `sync_for_map(app, export)`, called by `window()` and by the Overview. This also shrinks `export.rs`.
    - Toggles are **enabled only when the open document is the master**. Otherwise they are disabled, with the tooltip "Open [Hitsounds] to choose targets".
    - Persistence: toggles are saved at the next preview or when the window closes. This is documented in the tooltip. Add no `Application` setter unless review asks for one, because a setter may raise an unsaved-changes prompt (unverified).
  - **Tests:**
    - `toggle_before_first_window_open_survives_open`
    - `toggles_disabled_when_anchor_is_not_master`
    - `toggle_persists_across_reopen_of_master`
- **M2. The master rule.** There is no P3-03 resolver on either branch. The rule:
  1. If the anchor is `is_hs`, it is the source.
  2. Otherwise, if exactly one row is `is_hs`, use that row.
  3. Otherwise Export… is disabled with "Several [Hitsounds] difficulties: open the one to export from".
  4. Other `is_hs` rows show a warning when they are export targets.
  - **Tests:**
    - `overview_export_uses_open_hs_anchor`
    - `overview_export_disabled_with_two_hs_and_non_hs_anchor`
- **M3. The "Generated" row.** `generate_receipt` is private, so the row is derived: a row is Generated when it is not in `export_targets()` and is not the source, while the master is open (M1). No new accessor.
- **M4. `Then::Export`.**
  - `overview_frame` must keep `Screen::Overview` for `Then::Export`, and set `export.open = true` on the landing frame before `window()` runs, so `sync_for_map` resets first.
  - The `IDLE_FRAMES` drop also clears `Then::Export`.
  - **Test:** `overview_export_failed_open_never_opens_window_later`.
- **M5. `focus_target`.**
  - **Room:** `export.rs` has about 24 lines of room. The M1 extraction comes first to free lines.
  - **Change:** add one `focus: Option<PathBuf>`. `draw_target_card` (`export.rs:1173`) consumes it with `scroll_to_me` and clears it after one use. It persists until the re-preview creates the card.
  - **What "focus" means:** scroll the target card into view. The Compare `.osu` drawer stays closed.
  - **Test:** `badge_click_opens_window_focused_on_that_target` asserts the card is visible after the preview lands.
- **M6. Added failure-path tests:**
  - closing the window, then the badge (C3);
  - a toggle with the window closed, then opening it (M1);
  - the anchor is not the master;
  - path matching, `TargetCounts.path` against `DiffSummary.path`: compare canonicalised paths with `\\?\` stripped (see track fix `616f330`); test `row_state_matches_non_canonical_paths`.

### 7.3 Minor

- **m1.** Commit the `debug_drawer.rs` release fix before OVX-0 (owner, 2026-12-05: branch and PR). Expect a conflict with the track's own fix `aa7088a`. R8's release build runs on the merge commit.
- **m2.** `row_export_state` gets a `source_moments: usize` input for the zero-matched warning.
- **m3.** `row_export_state(row, &LastExport, &Choices, master, source_moments)` takes plain data, so its tests build `TargetCounts` directly. The private fixtures in `export.rs` tests are not reachable from there.
- **m4.** Test `rows_ignore_clicks_under_open_export_window`. Keys are already blocked by `other_modal`; mouse blocking by the backdrop is unverified.
- **m5.** §2.1 corrected: on `main`, the old panel files exist only as uncompiled files.
- **m6.** P3-01's `export_status` helper is not in `apps/native/src`. E4's inline rule uses the C3 verification join.

### 7.4 Revised tasks

| Slice | Content | Estimate |
|---|---|---|
| **OVX-0** | Merge `main` into the track (not a rebase of 46 commits), resolve the 3 conflicts, apply C1 per Q0, then the C2 ledger. Run `cargo check --workspace --tests`, `cargo build -p dawsu-native --release --locked`, the full gate (with the 2 `drum_rows_when_off` failures handled per §6.5), `/ready-review`, the PR, and a manual run on a copied map | about 2-3 h + review |
| **OVX-1** | §4 OVX-1 plus M2 and M4 | about 90 min |
| **OVX-2a** | Toggles: M1 extraction, master-only toggles, M3, the M1 tests and the §4 E3 tests | about 90 min |
| **OVX-2b** | Badges: C3 `LastExport`, the verification join, M5 focus, the m2/m3 signature, the C3/M5/M6/m4 tests and the §4 `row_state_*` tests | about 2 h |

Order:
1. OVX-0
2. OVX-1
3. OVX-2a
4. OVX-2b

E6 is amended: no new `Application` state, and no setter (M1).

### 7.5 Remaining risks
- The merged tree has not been compiled. C1 may hide more compile breaks.
- Mouse blocking by the modal backdrop is unverified (m4).
- Whether a `left_out` change marks the project dirty is unchecked (`app_save_io.rs:391`).
- How the preview behaves after a write is untraced: targets change on disk, but `plan.version` tracks only the source.
- `is_hs` behaviour with 0-object HS difficulties is unexercised.
