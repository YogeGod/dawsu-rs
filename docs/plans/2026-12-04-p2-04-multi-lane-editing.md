# P2-04: FEAT-02 multi-lane editing (plan, rev 2, 2026-12-04)

**Status:** approved by the owner on 2026-12-04.
- **`/plan-review`** (independent subagent) returned **Changes requested**: 1 Critical, 7 Major and 7 Minor findings. Every Critical and Major finding was confirmed against the code. This revision folds them in, marked **[R-Cn / R-Mn / R-mn]**, together with the owner's answers to the review's four questions (section 6).
- **Base:** `phase-2-ui` @ `35cf0fe`.
- **Review policy:** phase-batched (owner decision 2026-12-04). Slices land on `phase-2-ui`, and one catch-all `/ready-review` runs before the Phase 2 merge to `main`.

**Spec:** `docs/MASTER_ROADMAP.md:143` (`FEAT-02`; removed in `a334afe`, read with `git show a334afe^:docs/MASTER_ROADMAP.md`). Built: `roadmap-tasks.json` P2-04 `passes: true`:
- multi-lane selection (Click/Ctrl/Shift) with unified undo;
- cross-lane marquee and range selection that is kept on tool switch;
- Cubase Info Line relative edits, with Ctrl/Cmd for absolute;
- sample-set folder headers;
- drag `.wav`/`.ogg` from Media or the OS, plus a live folder watcher.

Vault `plans/2026-12-03-issue-205-alpha-test.md:27-28` asks to:
- keep the active lane clear;
- keep the selection through folder changes and reorder;
- apply bulk edits only to selected lanes, with one undo each;
- define how mixed lane types are handled.

The approved proposal `plans/proposals/2026-11-18-selected-lanes-volume.md` says the lane selection is **independent** of the hit selection. "Selected lanes" means the overlap of the two.

## Owner decisions (2026-12-04, popups)
- **Scope:** everything in the spec.
- **Bulk edits:** Mute/Solo, Colour, Remove. Lane gain stays single-lane.
- **Number entry:** Cubase style. Enter shifts every selected hit by the change; Ctrl+Enter (Cmd on Mac) sets them all.
- **TDD seams** (only these get tests):
  1. the `Application` lane-selection API;
  2. a pure Inspector entry rule;
  3. headless `egui_kittest` journeys.
- **No `egui_dnd`.** Extend the existing custom drag.
- **A lane is never moved into another sample-set folder.** The move is refused.
- **Volume panel:** keeps today's rule (selected hits, else the active lane). The lane selection does not drive it. [R-M1]
- **Undo of a bulk remove** brings the lanes back selected. [R-M2]
- **Import formats:** wav and ogg are copied as they are. flac and mp3 are converted to wav on import. The mapset watcher keeps mirroring files already in the map, mp3 included. [R-M4]
- **Library watcher:** polls folder modified times; no `notify` dependency. [R-M5]

## 1. Goal and non-goals

**Goal.** A mapper can work on several lanes as one:
- select lanes with Click, Ctrl-click and Shift-click on lane headers;
- mute, solo, colour or remove the selected lanes in one action;
- type a value once in the Inspector to shift or set every selected hit;
- drag folders into a new order;
- drop several sample files as one undo step;
- see new library samples in the Media tab without reopening.

**Non-goals (skipped on purpose):**
- **Lane gain for many lanes.** Not chosen.
- **Moving a lane into another folder.** The folder is its sample set.
- **Undo for mute and solo.** These are session state today.
- **Dragging several selected lanes at once.** A header drag moves only the lane under the pointer. [R-m5]
- **Keyboard shortcuts for bulk Mute/Solo.** No plain `M`/`S` lane binding exists, and plain S is tap-record. [R-m1]
- **Selection-aware lane actions in the Mixer and in Keysounds.** [R-m5]
- **Shift-click hit range across rows.** It covers one row by design (`tools.rs:572-591`).

## 2. Current state (mapped on `08ea388`; review-checked)

| Area | State | Evidence |
|---|---|---|
| Lane selection | **Missing**. There is only `active_lane: usize`. Header clicks send `Action::Activate`, and Ctrl/Shift are ignored. | `crates/dawsu-application/src/lib.rs:449, 907, 1032-1037`; `apps/native/src/timeline.rs:1491-1499, 1587-1593`; `apps/native/src/lib.rs:1194` |
| Active lane by slot | `active_lane_slot` / `restore_active_lane` key the active lane by slot identity, which survives Replace and hidden lanes | `app_editing.rs:468-491` |
| Volume panel rule | Lanes of the selected hits, else the active lane. `volume_rows`, `volume_bars` and `shows_volume` must agree | `timeline.rs:491, 502-509, 561`; `apps/native/src/lib.rs:1164-1193` |
| "Selected lanes" volume scope | Lanes of the selected hits, through `lane_slot` | `inspector_selection.rs:261-269` |
| Mute/Solo | Folder-wide through `presentation::mix_lanes(lanes, op, clicked)`. Native `mix()` treats the first lane as the clicked one. Not in undo | `presentation.rs:479-501`; `apps/native/src/lib.rs:378-381`; `app_playback.rs:633-657` |
| Colour | `set_lanes_color(keys)` | `dawsu-editor-composer/src/colors.rs:15-55`; `dawsu-application/src/colors.rs:209` |
| Remove | `delete_lane` checks `history.version() == expected_revision` per call, then **hides** the lane and removes its hits in one `apply`. It refuses slider lanes, protected hitnormals and hidden lanes. | `dawsu-application/src/lane_edit.rs:362-400`; composer `lane_edit.rs:9-40` |
| Undo | Whole-snapshot `EditHistory`. While a transaction is open, `can_undo`/`can_redo` are false and later `begin` calls nest into it | `dawsu-editor/src/history.rs:93-194` |
| History moves | undo, redo, `go_to_history`, and internal undos in MIDI import and record | `app_editing.rs:445`; `midi_import.rs:701`; `midi_record.rs:805, 905, 1002` |
| Row members | Folded family heads and Drums rows hold several lanes (`members`) | `timeline.rs:307-338` |
| Hit marquee, tool switch | Exists; the selection is kept by construction; **untested** | `tools.rs:394-397, 613-623, 808-838`; `app_editing.rs:246-254` |
| Inspector Start | The typed time moves the earliest selected hit there and keeps the spacing. Unchanged text is ignored | `inspector_selection.rs:227-232, 352-378`; `workflows.rs:83-103` |
| Inspector Volume | Readout, slider and ±5; **no numeric field**; no Ctrl logic | `inspector_selection.rs:380-425` |
| Enter handling | A single-line `TextEdit` gives up focus only on plain Enter (`return_key = NONE+Enter`). Ctrl+Enter never triggers `lost_focus()` | `egui-0.37.0 widgets/text_edit/builder.rs:160` |
| Status overwrite | `apply_timeline_edit` writes "No matching hits changed" when nothing changes | `edit_workflows.rs:79-81` |
| Folder headers | Fold and folder-wide M/S exist. `folder_order` has no UI. `lane_order_history` stores `lane_order` only and is tied to the "Reorder lanes" label in 3 places | `lanes.rs:107-127`; `project.rs:230-242`; `lane_edit.rs:230-328` |
| Drop | One undo step per file. The OS drop and picker turn flac into 16-bit WAV. Media refuses flac. The watcher takes wav/ogg/mp3. Native cannot open a history transaction | `timeline_dnd.rs:505-535`; `lane_edit.rs:170-185, 615-639`; `media_pool.rs:71-75` |
| Watcher | Polls the mapset folder every 1 s, only while a map is open. The Media index walks subfolders. `invalidate` clears it, so the tab goes blank | `sample_watch.rs`; `app_save_io.rs:2673-2679`; `dawsu-media-pool/src/index.rs:108-137, 249-258` |
| Mouse help | Already describes lane selection and folder drag. Keep it true in each slice | `commands.rs:841-845` |

**Size limits.** These files are near their line limits: composer `lib.rs` (about 5 lines left), `app_playback.rs` (about 8), application `lib.rs` (tight). Application `lane_edit.rs` is at about 675 of 800, so measure it in each slice. New logic goes in new modules:
- `dawsu-application/src/lane_selection.rs`
- `dawsu-application/src/lane_bulk.rs`
- `apps/native/src/inspector_entry.rs`
- `apps/native/src/folder_dnd.rs`

## 3. Design

```mermaid
flowchart TD
  subgraph native["apps/native"]
    HD["lane header click (Click/Ctrl/Shift)"] -->|"Action::SelectLane{members, click, shown}"| SEL
    HM["M / S / colour / − on a header"] -->|"mix_from_header / colours / delete_lanes dialog"| BULK
    IE["inspector_entry.rs (pure)<br/>entry_edit(shown, typed, absolute)"] --> INS["Inspector Start + new Volume field<br/>Enter / Ctrl+Enter"]
    INS -->|"TimelineEdit + selection_volume"| APPED
    FD["folder_dnd.rs"] -->|"Action::ReorderFolders"| LO
    DROP["OS / Media drop"] -->|"drop_samples"| DS
  end
  subgraph app["dawsu-application"]
    SEL["lane_selection.rs<br/>slot ids · filter-on-read"]
    BULK["lane_bulk.rs<br/>mix_from_header · delete_lanes (one apply)"]
    APPED["SetSelectionStart → composer move_selection_to"]
    LO["lane_order_history: (lane_order, folder_order)"]
    DS["drop_samples: one committed step"]
  end
  subgraph pool["dawsu-media-pool"]
    MP["MediaPoolCache::refresh(root)<br/>keeps old index until commit"]
  end
```

### 3.1 Lane selection (seam 1) [R-M2, R-m3]
- **State.** `Application` keeps `selected_lanes: Vec<SampleIdentity>` of **slot identities** (as `active_lane_slot` does), plus a Shift anchor.
  - It is not saved.
  - It is cleared when another map opens, at the spot where muted/solo are cleared when `preserve` is none (`app_save_io.rs:1588-1596`), and when the map closes (`:248`, `:302`).
- **Reading.** `selected_lanes()` filters on read and returns only lanes shown now, using the same visibility test as `restore_active_lane`.
  - Hidden, removed and slot-only lanes drop out.
  - No hook is needed after undo, redo, `go_to_history` or MIDI undos.
  - Undoing a remove brings those lanes back selected (owner decision).
- **API.** `select_lane(members, click, shown)`:
  - `members` holds the header row's lanes. A folded family head or a Drums row selects all its members.
  - `click` is Plain, Toggle (Ctrl/Cmd) or Range (Shift).
  - `shown` is the visible lanes in header order.
- **Click rules.**
  - **Plain:** replaces the selection, sets the anchor and makes the lane active.
  - **Toggle on:** adds the lanes and makes them active.
  - **Toggle off:** removes them and leaves the active lane alone.
  - **Range:** anchor-to-click within `shown`; the anchor is kept. With no anchor, it acts like Plain.
  - Every change bumps `view_revision`.
- **Who uses it.**
  - the "Selected lanes" volume scope (`selected_lane_identities`, keeping `lane_slot`);
  - the header highlight (selected and active lanes drawn differently);
  - the S2 bulk actions.

  `volume_rows`, `volume_bars` and `shows_volume` are **unchanged** (owner decision).
- **Native.** Store a per-row `lane_selected` flag when the lane data is rebuilt (on a revision change). There is no per-frame lookup.

### 3.2 Bulk lane edits (seam 1 + 3) [R-C1, R-m2, R-m4, R-m5]
- **Mute/Solo.** `Application::mix_from_header(clicked, op)`:
  - if the clicked lane is selected, it applies to the whole selection; otherwise to the clicked lane only;
  - it always passes `clicked` explicitly to `mix_lanes`.
  - Folder-header M/S is unchanged. Mute and Solo stay outside undo.
- **Colour.** The colour popover and the header colour wheel (`timeline.rs:1515`), used on a selected header, paint every selected lane through `set_lanes_color`: one undo step.
- **Remove.** The "−" button on a selected header opens a confirm dialog.
  - **The dialog** shows the lane count and hit count, and names the lanes that will be **skipped**: slider lanes, protected hitnormals that hold hits, and lanes already hidden.
  - **When it opens,** it captures the selected lanes and `history.version()`.
  - **On confirm,** `Application::delete_lanes(map, lanes, version)` in `lane_bulk.rs`:
    1. checks the version once;
    2. checks each lane against the composer's own conditions;
    3. removes the eligible lanes in **one** `history.apply("Delete N lanes")`, which hides them and removes their hits, as `show_lanes`/`delete_lane` do;
    4. restores the active lane once;
    5. reports the skipped lanes in the status.
  - It **never opens a `begin` that a return could leave open**.
  - The "−" button stays hidden in the Drums view, as today.

### 3.3 Inspector number entry (seam 2 + 3) [R-M3, R-m6]
- **Rule** (`apps/native/src/inspector_entry.rs`): `entry_edit(shown, typed, absolute) -> EntryEdit::{Shift(d), Set(v), Nothing}`.
  - Relative with an unchanged value gives `Nothing`.
  - Absolute always gives `Set`, even when the value is unchanged.
  - Clamping stays in the application.
- **Keys.**
  - **Plain Enter** keeps today's pattern: `lost_focus` plus `consume_key(NONE, Enter)`.
  - **Ctrl/Cmd+Enter:** while the field `has_focus()`, call `consume_key(Modifiers::COMMAND, Key::Enter)` and then give up focus.
- **Volume.** A **new** numeric field sits next to the range readout; the readout stays.
  - It shows the volume of the earliest selected hit; ties go to header order.
  - Before applying, refresh the "Selected lanes" scope, as ±5 does.
  - Shift calls `selection_volume(d, true)`; Set calls `selection_volume(v, false)`.
  - Text that doesn't parse, or a value outside 0–100, restores the shown value.
- **Start.**
  - **Shift:** `MoveSelectionStart`, as today.
  - **Set:** a new `TimelineEdit::SetSelectionStart(ms)` calls the composer's `move_selection_to(ms) -> Result<bool, &'static str>` (in `workflows.rs`), which moves every selected hit to `ms`.
  - If two selected hits share a lane, it returns `Err("Two selected hits share a lane; Ctrl+Enter would stack them")`. The application shows that message instead of "No matching hits changed".
- **Tooltip:** "Enter: shift all · Ctrl+Enter: set all".
- **Files:** the wiring goes in `inspector_selection.rs`; the rule in `inspector_entry.rs`; the composer change goes in `workflows.rs`. Its tests run `-p dawsu-editor-composer`.

### 3.4 Cross-lane marquee and tool switch
Already works. S4 only adds a seam-3 test.

### 3.5 Folder headers [R-M6]
- **Drag.** Dragging a folder header reorders the folders. It writes `LaneLayout.folder_order`, extending the custom drag in a new `folder_dnd.rs`.
- **Undo.** `lane_order_history` stores the before/after pair `(lane_order, folder_order)`. `undo_with_layout`, `redo_with_layout` and `apply_lane_order_for_history_jump` match both "Reorder lanes" and "Reorder folders".
- **Lane drops.** A lane dragged into another folder shows the not-allowed cursor and a status message. Lanes stay in their folder.

### 3.6 Drag-in and watcher [R-M4, R-M5, R-M7]
- **Multi-file drop.** `Application::drop_samples(map, target, files)` applies every file that succeeds as one committed undo step, reports failed files by name, and never leaves a transaction open. Native only calls it.
- **Formats** (owner decision):
  - imports copy wav and ogg as they are;
  - flac and mp3 are converted to 16-bit WAV through the existing `stage_sample_source` path;
  - Media drops follow the same rule;
  - the mapset watcher keeps mirroring files already in the map, mp3 included.
- **Library watcher.** `MediaPoolCache::refresh(root)` in `dawsu-media-pool`:
  - it keeps the old index until the new scan commits, so the tab never blanks;
  - the change check walks directories only, reading each folder's live `fs::metadata().modified()`, with a folder cap;
  - it waits until two readings in a row match;
  - it runs only while the Media tab is shown, on a worker thread, independent of any open map;
  - mtime tests sleep at least 30 ms (NTFS rule).

## 4. Tasks (slices on `phase-2-ui`; TDD at the agreed seams only, one test → one implementation per cycle)
Each slice: a branch stacked on `phase-2-ui` → red/green cycles → full gate → commit → owner GUI check (UI slices) → fast-forward into `phase-2-ui`.

### S1: Lane selection API + header clicks. About 3–4 hours.
**Seam 1** (`dawsu-application/src/tests/lane_selection.rs`):
- `plain_click_selects_one_lane_and_activates_it`
- `ctrl_click_toggles_and_keeps_others`
- `toggle_off_keeps_the_active_lane`
- `shift_click_selects_the_shown_range_from_the_anchor`
- `range_without_anchor_acts_as_plain`
- `selection_survives_lane_reorder_and_fold`
- `replace_sample_keeps_the_lane_selected`
- `folded_family_head_selects_its_layers`
- `history_jump_and_undo_drop_hidden_lanes` (remove → selection shrinks; undo → back selected; `go_to_history` too)
- `opening_another_map_clears_it`
- `selected_lanes_scope_uses_the_lane_selection`

**Seam 3** (`smoke_tests/lane_select.rs`):
- `ctrl_and_shift_click_on_headers_select_lanes`
- `selected_and_active_lanes_look_different`
- `header_drag_still_reorders_after_selection_clicks`

**Accept:** the volume panel rows are unchanged (the existing panel tests stay green).

### S2: Bulk Mute/Solo, Colour, Remove. About 3 hours.
**Seam 1:**
- `mute_on_a_selected_lane_mutes_the_selection_only`
- `mute_on_an_unselected_lane_mutes_only_it`
- `colour_paints_every_selected_lane_in_one_step`
- `remove_selected_lanes_is_one_undo_step`
- `bulk_remove_skips_protected_and_slider_lanes_and_undo_still_works` (afterwards `can_undo()` is true)
- `bulk_remove_with_a_stale_revision_changes_nothing`

**Seam 3:**
- `m_on_a_selected_header_mutes_all_selected`
- `remove_selected_lanes_asks_names_skips_then_undoes_in_one_step`

### S3: Inspector entry rule + fields. About 3 hours.
**Seam 2** (worked literals):
- `entry_edit(70, 80, false) = Shift(10)`
- `entry_edit(70, 80, true) = Set(80)`
- `entry_edit(70, 70, false) = Nothing`
- `entry_edit(70, 70, true) = Set(70)`
- `entry_edit(1000, 1500, false) = Shift(500)`

**Seam 3:**
- `enter_shifts_all_selected_volumes` (70/75 typed 80 → 80/85)
- `ctrl_enter_sets_all_selected_volumes` (→ 80/80)
- `ctrl_enter_with_the_shown_value_still_sets_all` (→ 70/70)
- `enter_shifts_start_and_ctrl_enter_lines_hits_up`
- `ctrl_enter_start_refusal_message_is_shown`

**Verify:** add `-p dawsu-editor-composer`.

### S4: Marquee and tool-switch guard. About 30 minutes.
- **Seam 3:** `cross_lane_marquee_survives_tool_switches`.

### S5: Folder drag-reorder. About 3 hours.
- **Seam 3:**
  - `dragging_a_folder_header_reorders_folders_and_undoes`
  - `a_lane_dropped_into_another_folder_is_refused`
- **Seam 1:**
  - `folder_order_is_saved_and_restored`
  - `folder_reorder_undoes_through_go_to_history`

### S6: Drop grouping, formats, library watcher. About 3–4 hours.
- **Seam 1:**
  - `a_multi_file_drop_is_one_undo_step`
  - `a_failed_file_in_a_multi_drop_keeps_the_others_as_one_step`
  - `flac_and_mp3_imports_become_wav`
  - `a_new_file_in_a_library_subfolder_appears_without_blanking_the_index`
- **Seam 3:** `dropping_two_files_adds_two_lanes_and_one_undo_removes_both`

**Every slice verifies with:**
- `cargo nextest run -p dawsu-application -p dawsu-native` (plus `-p dawsu-editor-composer` in S3, `-p dawsu-media-pool` in S6)
- `cargo clippy --workspace --all-targets -- -D warnings`
- `node tools/verify-handoff.mjs --auto`

**Done when:**
- S1–S6 are on `phase-2-ui` with green gates and GUI checks;
- `roadmap-tasks.json` P2-04 is set to `passes: true`;
- the vault `now.md` is updated.

### Manual GUI checklist
Use a copied map in `dawsu-native.exe`.
- **S1:**
  1. Ctrl-click two lane names, then Shift-click a third. **Expected:** the right lanes are highlighted, and the active lane looks different.
  2. Drag a header. **Expected:** it still reorders.
- **S2:**
  1. Click M on a selected header. **Expected:** all selected lanes mute.
  2. Remove them. **Expected:** the dialog lists any skipped lanes.
  3. Press Ctrl+Z. **Expected:** all lanes return together, still selected.
- **S3:**
  1. Select hits at volumes 70 and 75 and type 80 in the new Volume field. **Expected:** Enter gives 80/85; Ctrl+Enter gives 80/80.
  2. Press Ctrl+Enter without changing the value. **Expected:** 70/70.
- **S5:** drag Soft set above Normal. **Expected:** the order changes; Ctrl+Z restores it.
- **S6:**
  1. Drop two wav files. **Expected:** one Ctrl+Z removes both lanes.
  2. Drop a flac. **Expected:** it becomes a wav lane.
  3. Copy a wav into a library subfolder. **Expected:** the Media tab shows it within about 3 s, and the list never blanks.

## 5. Risks and mitigations
| Risk | Mitigation |
|---|---|
| Bulk remove leaves a transaction open, so undo is lost for the session | One `apply` after checking every lane; never `begin` without `commit`; failure-path tests (S2) |
| The volume panel draws one set of lanes and edits another | The panel rule is unchanged (owner decision); existing panel tests stay green |
| The selection goes stale after Replace, hide or history jumps | Slot identities plus filter-on-read; tests cover Replace, undo and `go_to_history` |
| Ctrl+Enter is swallowed by `TextEdit` | Explicit `consume_key(COMMAND, Enter)` while the field has focus; journey test |
| Absolute Start stacks or merges hits | Refused when two selected hits share a lane; the message is shown in the status |
| Line ceilings (composer `lib.rs`, `app_playback.rs`, application `lib.rs`, `lane_edit.rs` near 800) | New modules; architecture test in every gate |
| A Ctrl/Shift header click arms the lane reorder drag | Modifiers are read on release without motion; journey `header_drag_still_reorders_after_selection_clicks` |
| A library scan on huge folders, or a long copy, keeps restarting it | Folder cap, wait for two matching readings, old index kept, runs only while the Media tab is shown |
| A watcher scan bumps the history version while the remove dialog is open, causing a false refusal | Already possible today; the message tells the user to retry |
| Converting mp3 changes behaviour for anyone who dropped mp3 before | Matches the RC rule (`MASTER_ROADMAP.md:135`); the GUI check covers it |

## 6. Decisions and assumptions
**Settled by the owner on 2026-12-04:** see "Owner decisions" above. That includes the review's four questions: the volume panel keeps today's rule; undo brings removed lanes back selected; flac and mp3 convert to wav; the watcher polls.

**Slice order:** S1 → S2 → S3 run as one chain, stopping at one GUI check covering S1–S3. Then S4 → S5 → S6.

**Assumptions:**
- Mute and solo stay outside undo.
- The RC mp3 ban comes from `MASTER_ROADMAP.md:135`, not re-checked against the live osu! Ranking Criteria.
- `MASTER_ROADMAP.md:82` lists FEAT-02 under Phase 4, while the ledger runs it as P2-04. The ledger wins.
