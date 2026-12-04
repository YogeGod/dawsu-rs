# P2-04: FEAT-02 multi-lane editing (plan, 2026-12-04)

Status: **approved by the owner 2026-12-04** (chain: plan-review, then S1-S3). Base: `phase-2-ui` @ `08ea388`. Under the phase-batched review policy (owner decision 2026-12-04), slices land on `phase-2-ui`; one catch-all `/ready-review` runs before the Phase 2 merge to `main`.

Spec: [docs/MASTER_ROADMAP.md:143](../MASTER_ROADMAP.md) (`FEAT-02`) asks for:
- multi-lane selection (Click/Ctrl/Shift) with unified undo;
- cross-lane marquee and range selection that survives a tool switch;
- Cubase Info Line relative-delta edits, with Ctrl/Cmd for absolute;
- sample-set folder headers (`egui_dnd` is named);
- drag `.wav`/`.ogg` from Media or the OS, and a live folder watcher.

Vault `plans/2026-12-03-issue-205-alpha-test.md:27-28` adds:
- keep the active lane clear;
- selection must survive folder changes and lane reorder;
- edits apply only to selected lanes, with one undo per bulk action.

The approved proposal `plans/proposals/2026-11-18-selected-lanes-volume.md` already defines the volume parity ("Selected lanes" scope, Set all vs Relative).

## Owner decisions (2026-12-04, popup)
- **Scope:** everything in the spec.
- **Bulk lane edits:** Mute/Solo, Colour, Remove. Lane gain stays single-lane.
- **Number entry:** Cubase style. Enter applies the change as a delta to every selected hit; Ctrl+Enter (Cmd on Mac) sets every selected hit to the typed value.
- **TDD seams** (only these get tests):
  1. the `Application` lane-selection API;
  2. a pure Inspector value rule;
  3. headless `egui_kittest` journeys.

## 1. Goal and non-goals

**Goal.** A mapper can work on several lanes as one:
- Select lanes with Click, Ctrl-click and Shift-click on lane headers.
- Mute, solo, colour or remove all selected lanes with one action.
- Type a value once in the Inspector and apply it to every selected hit, as a shift or as an exact value.
- Drag folders into a new order.
- Drop several sample files as one undo step.
- See new samples in library folders without reopening.

**Non-goals (skipped on purpose):**
- **Lane gain for many lanes.** Not chosen; add it when asked.
- **Moving a lane into another sample-set folder.** A folder is the lane's sample set (`lanes.rs:96-103`, Normal/Soft/Drum), so a move would rewrite that lane's hits. It is an owner decision (6.2), recommended no.
- **Undo for mute and solo.** They are session state outside history today (`app_playback.rs:633-657`); they stay that way.
- **Shift-click hit-range selection across rows.** By design it covers the clicked row only (`tools.rs:572-591`).

## 2. Current state (mapped on `08ea388`)

| Area | State | Evidence |
|---|---|---|
| Lane selection | **Missing**. One `active_lane: usize` only. Header clicks send `Action::Activate`. Ctrl and Shift are ignored. | `crates/dawsu-application/src/lib.rs:449, 907, 1032-1037`; `apps/native/src/timeline.rs:1491-1499, 1587-1593`; `lib.rs:1194` |
| "Selected lanes" today | Lanes that hold selected hits, else the active lane | `timeline.rs:502-509`; `inspector_selection.rs:261-269`; header highlight `timeline.rs:1466` |
| Mute/Solo for many lanes | Folder-wide via `Action::Mute/Solo(Vec<String>)` → `presentation::mix_lanes`; not in undo | `timeline.rs:1434-1441, 1519-1523`; `presentation.rs:479-501` |
| Colour for many lanes | `set_lanes_color(keys)`, one undo step | `dawsu-editor-composer/src/colors.rs:15-55`; `dawsu-application/src/colors.rs:209` |
| Remove lane | One lane per call, one step each | `dawsu-application/src/lane_edit.rs:362-400`; `dawsu-editor-composer/src/lane_edit.rs:9` |
| Undo | Whole-snapshot `EditHistory`; nested `begin`/`commit` gives one step | `dawsu-editor/src/history.rs:93-176` |
| Hit marquee across lanes | Exists; additive with Ctrl/Shift | `dawsu-editor/src/tools.rs:613-623, 665-673, 755-768` |
| Selection on tool switch | Kept by construction; **untested** | `app_editing.rs:246-254`; `tools.rs:394-397, 808-838` |
| Inspector Start | Typed time moves the earliest selected hit there and keeps spacing (a relative shift) | `inspector_selection.rs:352-378`; `workflows.rs:83-103` |
| Inspector Volume | Slider: absolute when uniform, delta when mixed. ±5 relative. Batch mode combo (Set all / Scale / Relative). No Ctrl logic. | `inspector_selection.rs:28-111, 282-294, 400-411, 538-616` |
| Folder headers | Fold and folder-wide M/S exist. `LaneLayout.folder_order` exists but has no UI. Lane reorder is custom and only within one folder. **No `egui_dnd`.** | `lanes.rs:107-127`; `timeline.rs:1420-1447`; `project.rs:230-242`; `timeline_dnd.rs:228-500` |
| OS / Media drop | Exists. A multi-file OS drop makes one step per file. Accepted formats differ: OS drop takes flac, Media rejects it, the watcher takes wav/ogg/mp3. | `timeline_dnd.rs:15-24, 179-226, 505-535`; `lib.rs:532-537, 602-607, 1228-1252` |
| Watcher | Polls the **mapset folder** every 1 s; library folders are not watched; no `notify` | `sample_watch.rs:10, 73-110`; `app_save_io.rs:2673-2698, 2740-2765` |

**Size limits** (approximate non-test lines against the ceiling; each slice measures before and after with the architecture test):
- **Near the ceiling:** `dawsu-editor-composer/src/lib.rs` (about 5 lines left), `app_playback.rs` (about 8), `dawsu-application/src/lib.rs` (tight).
- **Some room:** `apps/native/src/timeline.rs` (about 53 left), `apps/native/src/lib.rs` (about 70), `inspector.rs` (about 98).

New logic goes in new modules: `dawsu-application/src/lane_selection.rs`, `apps/native/src/inspector_entry.rs`, `apps/native/src/folder_dnd.rs`. Existing files only gain a field, a call or a match arm.

## 3. Design

```mermaid
flowchart TD
  subgraph native["apps/native"]
    HD["lane header click<br/>Click / Ctrl / Shift"] -->|Action::SelectLane| AP
    MS["M / S / colour / remove<br/>on a selected lane"] -->|Action::Mute/Solo/Colour/RemoveLanes over selection| AP
    IE["inspector_entry.rs (pure)<br/>apply_entry(values, shown, typed, absolute)"] --> INS["Inspector Start / Volume fields<br/>Enter = relative, Ctrl+Enter = absolute"]
    INS -->|TimelineEdit| AP
    FD["folder_dnd.rs<br/>folder header drag"] -->|Action::ReorderFolders| AP
    DROP["OS / Media drop"] -->|one grouped op| AP
  end
  subgraph app["dawsu-application"]
    AP["lane_selection.rs<br/>select_lane, selected_lanes, prune"]
    BULK["bulk ops: mix_lanes, set_lanes_color,<br/>remove_lanes (one undo step)"]
    WATCH["sample_watch: + library roots"]
  end
  AP --> BULK
```

### 3.1 Lane selection (seam 1: `Application` API)
- **State.** `selected_lanes: Vec<SampleIdentity>` in `Application`, keyed by lane identity, not by scene row, so it survives reorder, fold and folder changes. Plus an `anchor` for Shift. It is not saved and is cleared when another map opens.
- **API** in a new `lane_selection.rs` (`impl Application`): `select_lane(lane, LaneClick::{Plain, Toggle, Range})`, `selected_lanes() -> &[SampleIdentity]`, `clear_lane_selection()`.
  - **Plain** replaces the selection with that one lane and makes it active.
  - **Toggle** (Ctrl/Cmd) adds or removes it, and the active lane follows the click.
  - **Range** (Shift) selects from the anchor to the clicked lane in the shown header order, which native passes in as the visible lane order.
- **Housekeeping.** Lanes that no longer exist are pruned after remove, undo and redo. Every change bumps `view_revision`.
- **Who uses it.** `volume_rows()` and `selected_lane_identities()` use the lane selection when it is non-empty, and keep today's fallback (lanes of selected hits, else the active lane). The header highlight shows lane selection and active lane separately (issue-205: "keep the active lane clear").

### 3.2 Bulk lane edits (seam 1 + seam 3)
- **Mute / Solo.** M or S on a header that is part of the selection applies to every selected lane through the existing `presentation::mix_lanes(lanes, op, clicked)`. On a header outside the selection, it applies to that lane only, as today. The `M` / `S` shortcuts act on the selection when one exists. Not undoable, as today.
- **Colour.** The colour popover, opened from a selected lane, paints all selected lanes through the existing `set_lanes_color(keys)`: one undo step.
- **Remove.** "Remove lane" on a selected lane removes all selected lanes and their hits in **one** undo step: `begin` / remove each / `commit` in `lane_edit.rs`, using the nested history at `history.rs:93-176`. A confirm dialog names how many lanes and hits go.

### 3.3 Inspector number entry (seam 2: pure rule)
- **The rule** lives in `apps/native/src/inspector_entry.rs`: `apply_entry(values: &[f64], shown: f64, typed: f64, absolute: bool) -> Vec<f64>`. Relative adds `typed − shown` to each value; absolute gives every value `typed`. Clamping stays in the existing application calls.
- **What the field shows.** The earliest selected hit's value (Cubase shows the first event).
- **Volume:**
  - Enter → `selection_volume(typed − shown, relative = true)`.
  - Ctrl+Enter → `selection_volume(typed, relative = false)`.
  - The Batch Volume mode combo and ±5 stay as they are.
- **Start time:**
  - Enter → `MoveSelectionStart(earliest + (typed − shown))`, the same as today.
  - Ctrl+Enter → every selected hit moves to `typed`. Two selected hits on the same lane would land on one moment, so the edit is refused with a status message ("Two selected hits share a lane; Ctrl+Enter would stack them"). It needs a composer helper `move_selection_to(ms)` in `workflows.rs`, not composer `lib.rs`.
- **Tooltip** on both fields: "Enter: shift all · Ctrl+Enter: set all".

### 3.4 Cross-lane marquee and tool switch
This already works: the marquee spans rows, and `set_tool` keeps `selected` and `range`. This slice only **adds tests** (seam 3): marquee across 3 lanes, switch Select → Draw → Range → Select, then assert the hit selection and range are unchanged.

### 3.5 Folder headers (seam 3)
- **Folder drag.** Dragging a folder header above or below another folder reorders the folders: it writes `LaneLayout.folder_order` and is undoable, like lane reorder through `lane_order_history` (`lane_edit.rs:230-323`).
- **Implementation.** Extend the existing custom drag in `timeline_dnd.rs` (moved to a new `folder_dnd.rs`) rather than adding `egui_dnd`. Owner decision 6.1: a new dependency needs a yes, and its egui 0.37 support is unverified.
- **Lane drags stay within their folder**, as today. If a lane is dropped into another folder, the drop is refused with a "not allowed" cursor and a status message (decision 6.2).

### 3.6 Drag-in and watcher (seam 1 + 3)
- **Multi-file OS drop** becomes one operation and one undo step. `apply_os_audio_drop` wraps the replace and the lane adds in one `begin`/`commit`.
- **One accepted format list** shared by OS drop, Media drop and the watcher: wav, ogg, mp3. osu! does not play flac hitsounds, so flac is refused everywhere with a status message. Today the OS drop accepts it; the existing Media test that rejects flac stays.
- **Library watcher.** The existing 1 s poller also scans the configured library roots for new or removed files and marks the Media index stale, so the tab refreshes. No `notify` dependency. The scan is shallow per root with an entry cap, so a huge library does not stall it. It runs off the UI thread, as today.

## 4. Tasks (slices on `phase-2-ui`, TDD at the agreed seams only)
Each slice: a fresh branch stacked on `phase-2-ui` → red/green cycles one test at a time → full gate → commit → owner GUI check (UI slices) → fast-forward into `phase-2-ui`.

### S1: Lane selection API + header clicks (`dawsu-application`, `apps/native`). About 3 hours.
- **Seam 1 tests** (`src/tests/lane_selection.rs`):
  - `plain_click_selects_one_lane_and_activates_it`
  - `ctrl_click_toggles_and_keeps_others`
  - `shift_click_selects_the_shown_range_from_the_anchor`
  - `selection_survives_lane_reorder_and_fold`
  - `removed_lanes_leave_the_selection` (including after undo/redo)
  - `opening_another_map_clears_it`
- **Seam 3 journeys** (`smoke_tests/lane_select.rs`):
  - `ctrl_and_shift_click_on_headers_select_lanes`
  - `selected_and_active_lanes_look_different` (fill colours read from shapes)
- **Accept:** `volume_rows` uses the lane selection when present (existing `the_volume_panel_shows_the_active_or_selected_lanes` stays green).

### S2: Bulk Mute/Solo, Colour, Remove. About 2–3 hours.
- **Seam 1 tests:**
  - `remove_selected_lanes_is_one_undo_step`
  - `colour_paints_every_selected_lane_in_one_step`
  - `mute_on_a_selected_lane_mutes_the_selection_only`
- **Seam 3 journeys:**
  - `m_on_a_selected_header_mutes_all_selected`
  - `remove_selected_lanes_asks_then_undoes_in_one_step`

### S3: Inspector entry rule + fields. About 2 hours.
- **Seam 2 tests** with worked examples from the spec (independent literals):
  - `[70, 75]` shown 70, typed 80 → relative `[80, 85]`, absolute `[80, 80]`;
  - start `[1000, 1250]` shown 1000, typed 1500 → relative `[1500, 1750]`, absolute `[1500, 1500]`;
  - an empty selection gives an empty result.
- **Seam 3 journeys:**
  - `enter_shifts_all_selected_volumes`
  - `ctrl_enter_sets_all_selected_volumes`
  - `ctrl_enter_start_with_two_hits_on_one_lane_is_refused`

### S4: Marquee and tool-switch guard tests. About 30 minutes.
- **Seam 3 journey:** `cross_lane_marquee_survives_tool_switches`.

### S5: Folder drag-reorder. About 3 hours.
- **Seam 3 journeys:**
  - `dragging_a_folder_header_reorders_folders_and_undoes`
  - `a_lane_dropped_into_another_folder_is_refused`
- **Seam 1 test:** `folder_order_is_saved_and_restored`.

### S6: Drag-in grouping, formats, library watcher. About 2–3 hours.
- **Seam 1 tests:**
  - `a_multi_file_os_drop_is_one_undo_step`
  - `flac_is_refused_everywhere`
  - `a_new_file_in_a_library_root_marks_media_stale`
- **Seam 3 journey:** `dropping_two_files_adds_two_lanes_and_one_undo_removes_both`.

**Every slice verifies with:**
- `cargo nextest run -p dawsu-application -p dawsu-native`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `node tools/verify-handoff.mjs --auto`

**Done when:**
- S1–S6 are on `phase-2-ui` with green gates and GUI checks;
- `roadmap-tasks.json` P2-04 is set to `passes: true`;
- the vault `now.md` is updated.

### Manual GUI checklist (per UI slice)
Use a copied map in `dawsu-native.exe`:
1. **Select:** Ctrl-click two lane names, then Shift-click a third. **Expected:** the right lanes are highlighted, and the active lane looks different.
2. **Mute:** press M on one of them. **Expected:** all selected lanes mute.
3. **Remove:** remove the selected lanes, then Ctrl+Z. **Expected:** all return together.
4. **Number entry:** select hits with volumes 70 and 75 and type 80. **Expected:** Enter gives 80/85; Ctrl+Enter gives 80/80.
5. **Folders:** drag the Soft set folder above Normal. **Expected:** the order changes and Ctrl+Z restores it.
6. **Drop:** drop two wav files from Explorer. **Expected:** two lanes appear, and one Ctrl+Z removes both.
7. **Watcher:** copy a wav into a library folder. **Expected:** the Media tab shows it within about 2 s.

## 5. Risks and mitigations
| Risk | Mitigation |
|---|---|
| The composer `lib.rs`, `app_playback.rs` and application `lib.rs` line ceilings | New modules; the existing files gain only a field or a call each; the architecture test runs in every gate |
| Selection keyed by identity goes stale after undo or redo of a remove | `prune` after every history move (`removed_lanes_leave_the_selection`) |
| Ctrl+click on a header is already used: Alt opens colour, the drag zone arms reorder (`timeline_dnd.rs:380-412`) | Ctrl/Shift are read only on release, without motion, so a drag still reorders; Alt keeps colour. Covered by a journey |
| Bulk remove is destructive | A confirm dialog with counts, one undo step, and a test that undo restores everything |
| Ctrl+Enter on Start stacks hits | Refused when two selected hits share a lane; journey test |
| Library scan cost on large libraries | A shallow scan per root with an entry cap, off the UI thread, at the existing 1 s poll; no per-frame work |
| Refusing flac on OS drop changes behaviour | osu! cannot play flac hitsounds; the status message says so. Called out in the GUI check |
| Folder order now in undo | Same mechanism as lane reorder (`lane_order_history`), so it is not marked dirty |

## 6. Decisions (owner) and assumptions
1. **`egui_dnd` dependency.** **Decided 2026-12-04:** no new dependency; extend the existing custom drag (`timeline_dnd.rs`).
2. **Lane moved into another folder.** **Decided 2026-12-04:** refuse it with a "not allowed" cursor and a status message. The lane's sample set and its hits never change.
3. **Order of slices.** Still open. Recommended: S1 → S2 → S3 → S4 → S5 → S6, with a GUI check after S2, S3, S5 and S6. A chain can run S1–S3 back-to-back and stop at the first GUI check.

**Assumptions:**
- "Live folder watcher" means library folders feeding the Media tab; the mapset folder is already watched.
- Mute and solo stay outside undo.
- `MASTER_ROADMAP.md` lists FEAT-02 under Phase 4 (`:82`), but the roadmap ledger runs it as P2-04. The ledger wins.
