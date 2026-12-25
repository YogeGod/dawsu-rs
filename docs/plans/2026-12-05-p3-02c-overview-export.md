# P3-02c: Start → Overview → difficulty, and the Overview as a second Export screen — plan

Status: **owner-approved 2026-12-05; /plan-review Changes requested, folded in as §7 (§7 wins where it differs from §§2-6).** The Overview itself is on `main`; the export part (OVX-1, OVX-2a, OVX-2b) is not built and not queued (owner: "Write plan only").
Date: 2026-12-05. Baseline: `main` @ `a1a8bc7` (F snapshot). Plan entry: PL-P3-02 (extends P3-02b).
Builds on [2026-12-04-p3-02b-overview-screen.md](2026-12-04-p3-02b-overview-screen.md) (P3-02b, with its Revision 1 in §8) and [2026-12-04-p3-01-multi-diff-export-review.md](2026-12-04-p3-01-multi-diff-export-review.md) (P3-01). Where this plan and P3-02b differ, P3-02b wins unless the difference comes from the export work in §3.2.

Owner request (2026-12-05):

> start screen --> new mapset diff overview screen --> select difficulty from there
>
> new mapset overview screen will also serve as a secondary supplementary export screen

Owner references: the mockup screenshot "dawsu-rs · Mapset-as-Tracks Overview" (Song row, pinned `[Hitsounds]` master, SR-sorted rows with `S` / Import from HS / Vol, info strip) and the current Start screen screenshot.

## 1. Goal and non-goals

**Goal.**
1. **Flow:** Start screen → (open any mapset) → **Overview screen** → pick a difficulty → editor. This is P3-02b's flow, and it is on `main`.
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

The Overview screen is on `main` (`apps/native/src/overview_screen.rs`). Its header hides **Export…** (`apps/native/src/header.rs`). The line numbers below are from 2026-12-05. Older text: this file at commit edda3c21.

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
- The `lib.rs` headroom must be measured again before the work starts (P3-02b R6).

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

### 3.2 The Overview as a second Export screen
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

**OVX-1: Export… on the Overview, master as source (`dawsu-native`).** K, about 75 min.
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

## 5. Risks and mitigations

| # | Risk | Mitigation | Check |
|---|---|---|---|
| R2 | Opening the master to export loses unsaved anchor edits | Reuse `request_open`'s save prompt; cancel leaves everything as it was | `overview_export_dirty_anchor_prompts_and_cancel_opens_nothing` |
| R3 | The Overview badge shows a result for a stale or other-source preview | Show counts only when `!stale` and `plan.source == master`; otherwise "Out of date" or nothing | `row_state_out_of_date_when_preview_is_stale` |
| R4 | Two copies of target selection drift apart | No copy: the Overview edits `Export.choices.left_out` in place | `overview_toggle_and_window_share_left_out` |
| R5 | `apps/native/src/export.rs` (over the cap) grows | New `export/overview_bridge.rs` submodule only; the architecture test ratchet | `cargo test -p dawsu-application --test architecture` |
| R6 | Export keys or the window leak edits into the hidden anchor | The window is the existing reviewed write; no new keys; P3-02b `overview_keys_never_edit` stays green | `overview_export_toggles_never_edit` |
| R7 | A green badge on 0 matched (P3-01's original bug) reappears on the Overview | Use P3-01's status rule | `row_state_warns_on_zero_matched_with_source_moments` |

## 6. Open assumptions and owner questions
1. **"Secondary supplementary export screen"** is read as: the same Export window, opened from the Overview, plus per-row include toggles and result badges. Owner: is a full export panel **inside** the Overview (options and Write button on the screen, no window) wanted instead? That would be a larger slice, and would need `export.rs` split first.
2. **The source is always the master** (E1). Owner: should exporting from a non-master row as source ever be allowed from the Overview? Assumed no.
3. **"Select difficulty from there"** is P3-02b's double-click / Enter / Open in editor. No new selection model.
4. P3-01's `export_status` helper may not have landed. If not, E4 uses the same rule inline in `export_strip.rs`.

## 7. Revision 1 (plan review 2026-12-05, Changes requested; supersedes §§2-6 where they differ)

The orchestrator checked every Critical finding against the code before folding it in. C3 was checked in the code: `close_cleanup` (`apps/native/src/export.rs:395`) calls `cancel_export_preview`, and `ExportSlot::clear` (`crates/dawsu-application/src/export.rs:251-259`) sets `preview` and `written` to `None`.

### 7.1 Critical

- **C1. Merging the Overview onto the full-tree snapshot `a1a8bc7` (the F snapshot; this merge was slice OVX-0, now done).**
  - **Owner decision Q0 (2026-12-05), "Only restore overview":** the F snapshot is authoritative for everything it removed, **except the overview wiring**. OVX-0:
    1. restores `pub mod mapset_overview;` and the `async_jobs.rs` overview job (field, `is_active` term, poll);
    2. deletes the orphan `apps/native/src/mapset_overview.rs`;
    3. attaches a ledger to the PR: every file in `git diff --stat main <merge>`, and for each one the side kept (main, track or restored), with a reason.
  - **Verify:**
    - `cargo check --workspace --tests` on the merge commit;
    - `git ls-tree` shows no `apps/native/src/mapset_overview.rs`;
    - `opening_a_mapset_shows_the_overview_screen` passes, which needs the rows to fill.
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

- **m2.** `row_export_state` gets a `source_moments: usize` input for the zero-matched warning.
- **m3.** `row_export_state(row, &LastExport, &Choices, master, source_moments)` takes plain data, so its tests build `TargetCounts` directly. The private fixtures in `export.rs` tests are not reachable from there.
- **m4.** Test `rows_ignore_clicks_under_open_export_window`. Keys are already blocked by `other_modal`; mouse blocking by the backdrop is unverified.
- **m6.** P3-01's `export_status` helper is not in `apps/native/src`. E4's inline rule uses the C3 verification join.

### 7.4 Revised tasks

| Slice | Content | Estimate |
|---|---|---|
| **OVX-1** | §4 OVX-1 plus M2 and M4 | about 90 min |
| **OVX-2a** | Toggles: M1 extraction, master-only toggles, M3, the M1 tests and the §4 E3 tests | about 90 min |
| **OVX-2b** | Badges: C3 `LastExport`, the verification join, M5 focus, the m2/m3 signature, the C3/M5/M6/m4 tests and the §4 `row_state_*` tests | about 2 h |

Order:
1. OVX-1
2. OVX-2a
3. OVX-2b

E6 is amended: no new `Application` state, and no setter (M1).

### 7.5 Remaining risks
- Mouse blocking by the modal backdrop is unverified (m4).
- Whether a `left_out` change marks the project dirty is unchecked (`app_save_io.rs:391`).
- How the preview behaves after a write is untraced: targets change on disk, but `plan.version` tracks only the source.
- `is_hs` behaviour with 0-object HS difficulties is unexercised.
