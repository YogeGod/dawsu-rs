# P2-03 — FEAT-01: Split-zone ruler and Cycle Region (plan, 2026-12-04)

**Status:**
- Approved by the owner on 2026-12-04; the decisions are in section 6.
- `/plan-review` (independent subagent) returned **Changes requested**: 0 Critical, 5 Major. All five Major findings were confirmed against the code, and this revision folds them in (marked **[R-Mn]**), along with the Minor ones (**[R-mn]**).
- Base: `main` @ `596d52a`.

**Spec source:** `docs/MASTER_ROADMAP.md:121` (`FEAT-01`; the file was removed in `a334afe`, read it with `git show a334afe^:docs/MASTER_ROADMAP.md`). Built: `roadmap-tasks.json` P2-03 `passes: true`. It asks for:
- an upper ruler band for the Cycle locators: `P` to selection, an inverted skip range, click to toggle;
- a lower band for the snapped playhead and vertical-drag zoom;
- a sample-accurate audio-callback wrap with a `CC 123` flush.

Vault `plans/2026-12-03-issue-205-alpha-test.md:26` adds two requirements: reuse the existing locators, and define behaviour with cycle off and at the song's end.

## 1. Goal and non-goals

**Goal.** A mapper sees L, R and the cycle range on the ruler, and sets them with the mouse.
- The cycle loops with no gap and no hanging notes. The jump is a hard, sample-exact cut, as today (owner decision 6.8) **[R-m10]**.
- A reversed range (R before L) skips that stretch during playback.
- Dragging up or down on the lower ruler zooms.

**Non-goals (skipped on purpose):**
- **Moving the whole region:** dragging the cycle region body to move L and R together. Add it when someone asks; edge drags cover setting it. (`RulerGesture::Move` already exists for later.)
- **Undo for locator changes.** Locators are transport state, not map data, and are not undoable today.
- **Horizontal panning during the vertical zoom drag** (Ableton does this). Add it after the first GUI check if it is missed.
- **Marker tracks or cycle markers** (Cubase-style named ranges).
- **A declick fade at the wrap** (owner decision 6.8).
- **Any change to the session file format.** The fields `locator_left`, `locator_right` and `cycle` already exist ([project.rs:71-72](../../crates/dawsu-application/src/project.rs#L71)).

## 2. Current state (checked on `596d52a`)

**Already done (no task needed):**
- **`P` key.** `P` is bound to Locators to selection ([editing_commands.rs:137-142](../../crates/dawsu-editor/src/editing_commands.rs#L137)), and `Alt+P` to Play locator range (`:150`). The logic is in [commands.rs:84-123](../../crates/dawsu-application/src/commands.rs#L84).
- **Locator keys.** Cycle toggle is `L` or NumPad `/` (`editing_commands.rs:128-132`); Jump to L/R is NumPad 1/2; Ctrl+NumPad 1/2 sets L/R at the playhead (`:153-172`, bound in `commands.rs:680-727`).
- **Sample-accurate wrap.** `Mixer::render` ([dawsu-audio/src/lib.rs:1138-1152](../../crates/dawsu-audio/src/lib.rs#L1138)):
  - shortens each sub-block so it ends exactly at R;
  - then calls `seek_internal(left, false)`, which resets the live instrument source and the FX graph (`lib.rs:1098-1107`) with no declick;
  - is covered by the test `mixer_cycle_wrap_splits_live_block_and_resets_once` (`lib.rs:3507`).
  The clock DLL re-anchors on a wrap whenever `cycle_wraps` changes (`lib.rs:2540-2553`).
- **CC flush.** The live drum-VST source's `reset()` sets `needs_reset` ([drum_vst.rs:398-401](../../crates/dawsu-application/src/drum_vst.rs#L398)), and the next block flushes. The flush helper `flush_channel` (`midi_state.rs:117-175`) always emits CC 64 = 0, explicit Note Offs, CC 123 and CC 120. Existing tests: `drum_vst.rs:463-489` (reset) and `:794-798` (stop).
- **Audio-thread allocation.** `rt_no_alloc.rs:120` already exercises a cycle with zero allocations.
- **View updates.** `cycle_changed()` pushes `(L, R)` to audio and bumps the view revision ([app_playback.rs:565-574](../../crates/dawsu-application/src/app_playback.rs#L565)).
- **Locator gesture maths (unused).** `RulerGesture { Left, Right, Draw, Move, Seek }::apply` ([presentation.rs:371-433](../../crates/dawsu-application/src/presentation.rs#L371)) does the busy guard, snap, clamp, flag stops and `set_locators`. It has no callers. Its `Draw` sorts L and R (`:419`), so it cannot make a skip range **[R-M5]**.
- **Colours.** The scheme tokens exist in every scheme: `cycle`, `locator`, `reverse` and `loop` ([schemes.rs:212-242](../../apps/native/src/schemes.rs#L212)). The Preferences rows at `schemes.rs:305-309` are greyed as "not drawn by native" (`:6-8, :538`).
  - `gridCycle` writes the `loop` key, not `cycle` (`:376-378`) **[R-m2]**.
  - `rulerReverse` also drives `error` (`:443`) **[R-m2]**.

**Gaps:**
1. **Locators are not drawn.** `apps/native` never reads `locator_left`, `locator_right` or `cycle_enabled` except for the transport's Cycle button ([transport.rs:130-151](../../apps/native/src/transport.rs#L130)).
2. **The ruler has no cycle gestures.** `update_ruler_scrub` claims every press from `top` to `lanes_top` ([follow_ui.rs:150-167](../../apps/native/src/follow_ui.rs#L150)) and seeks on the press itself (`:174-176`). Its bookmark-pin hit test is computed from the same `top` (`:161`) **[R-M2]**. The status-bar hints promise "Drag: Set cycle loop, Ctrl+Click: L locator, Alt+Click: R locator" ([status.rs:102](../../apps/native/src/status.rs#L102)). Those hints are false today, and Ctrl+Click clashes with FIX-04's "Ctrl bypasses snap".
3. **Reversed locators do nothing in audio.** `render` requires `right > left` (`lib.rs:1144`). The app also switches cycle off when it loads a reversed range (`app_save_io.rs:1619`, `app_playback.rs:223`).
4. **Reload clamps L to a provisional length [R-M3].**
   - On load, both locators are clamped to `duration_ms()` (`app_save_io.rs:1613-1618`).
   - While the song decodes, `duration_ms()` falls back to the document's last-hit-based length ([app_playback.rs:36-46](../../crates/dawsu-application/src/app_playback.rs#L36), `document.rs:238`).
   - The pending fix-up stores and restores R only (`app_save_io.rs:1671-1675`, `app_playback.rs:218-225`).
   - So an L past that provisional length is lost. Loops already have this bug in rare cases; skip ranges (L near the song's end) would hit it often.
5. **The gesture guards key on one flag [R-M4].** The overview recentre (`timeline.rs:952-960`), lanes and volume (`:1084-1087`) and the roll (`:1360`) are blocked only by `view.ruler_scrubbing`. A new cycle or zoom gesture that sets no flag would leak into them.
6. **No vertical-drag zoom on the ruler.** The helpers exist: `zoom_view` ([zoom_sliders.rs:34-38](../../apps/native/src/zoom_sliders.rs#L34)), where `factor > 1` zooms **out**, and `View::zoom_out_cap` ([timeline.rs:91](../../apps/native/src/timeline.rs#L91)). `x_of` and `ms_of` are relative to `time_left`.
7. **The setters do not clamp** (`lib.rs:1039-1052`), and they stay that way: clamping against the provisional duration would collapse L and R. Clamping comes from `snap_playhead_ms`, which already clamps to `[0, duration_ms]` (`playhead_snap.rs:118-134`), and `RulerGesture` clamps too.

**Size limits** (`crates/dawsu-application/tests/architecture.rs`; legacy baseline plus 25 lines of margin). Non-test lines were measured with an approximation of `non_test_loc`; each slice confirms them with the architecture test before and after:
- `apps/native/src/timeline.rs`: about 1942 of a 2005 ceiling. `Action` (`:591`) and `View` live here. Paint and gesture code goes in the new `cycle_ruler.rs`, and the ruler tick-paint block (`:1208-1225`) moves there, so the file shrinks.
- `crates/dawsu-audio/src/lib.rs`: about 2781 of a 2783 ceiling. The cycle logic goes in the child module `cycle.rs`: a pure `cycle_step` plus an `impl Mixer` helper, which can read private fields. The inline block at `:1142-1152` becomes a call of three lines or fewer **[R-m3]**.

**Ruler geometry today.**
- `RULER_H` is 40 px (`timeline.rs:786`).
- Bar numbers sit at top + 10 (`:1219`).
- Bookmark pins take the bottom 16 px (`follow_ui.rs:161`).
- The return-anchor diamond is drawn at top + 1..+11 (`timeline_ux.rs:292-299`).
- The FIX-04 smoke test clicks at top + 30 ([fix04_follow_and_snap.rs:85-86](../../apps/native/src/smoke_tests/fix04_follow_and_snap.rs#L85)). It asserts the playhead right after a press with no motion (`:120-121`, `:153-157`) **[R-M1]**.

## 3. Design

```mermaid
flowchart TD
  subgraph native["apps/native"]
    CR["cycle_ruler.rs (new)<br/>paint ruler + cycle band<br/>upper-band gesture → RulerGesture action<br/>lower-band axis lock + vertical zoom"]
    FU["follow_ui.rs<br/>scrub (scrub_top), pins keep top"]
    TL["timeline.rs<br/>calls both; guards read view.ruler_scrubbing"]
    SC["schemes.rs / theme.rs<br/>cycle · locator · reverse · loop"]
  end
  subgraph app["dawsu-application"]
    RG["RulerGesture::apply (extended)<br/>Draw keeps direction · Toggle · snap_playhead_ms<br/>10 ms minimum · busy guard"]
    LD["load: L != R; two-locator pending restore"]
  end
  subgraph audio["dawsu-audio"]
    CY["cycle.rs (new)<br/>cycle_step (pure) + Mixer helper"]
    MX["Mixer::render<br/>split sub-block at boundary<br/>seek_internal(L) → source.reset(); cycle_wraps += 1"]
    VST["live VST source<br/>needs_reset → CC64=0, NoteOff, CC123, CC120"]
  end
  TL --> CR & FU
  CR -- "Action::RulerGesture on release" --> RG
  FU -- "Action::Seek" --> RG
  RG -- "set_locators → cycle_changed → Command::Cycle" --> MX
  MX --> CY
  MX --> VST
```

### 3.1 Ruler split (keep `RULER_H` = 40)
**Upper band: top 0–12 px (cycle band).** The band edge is one constant, `CYCLE_BAND_H = 12.0`, in `cycle_ruler.rs`.

Drawing **[R-m2]**:
- The L and R flags use the scheme's `locator` colour.
- The span `min(L,R)..=max(L,R)` is filled with:
  - `cycle` when cycle is on and L < R;
  - `reverse` when cycle is on and R < L.
  When cycle is off, it is outlined in `locator`.
- The lane tint uses the `loop` token for a loop (it already carries alpha), and `reverse` at the same alpha for a skip. This is Cubase-like from memory, unconfirmed.
- Add `cycle`, `locator`, `reverse` and `loop` to `theme::Palette`:
  - `DARK` takes the Obsidian values (`#ffd60a`, `#8e8e96`, `#ff453a`, `#5ac8fa14`), so `obsidian_is_the_palette_the_app_had` (`schemes.rs:631-633`) stays green;
  - `native_palette` maps all four explicitly.
- The return-anchor diamond is painted above the flags **[R-m8]**.

**Lower band: 12–40 px (playhead band).** It keeps the ticks, bookmark pins and the FIX-04 snapped scrub.
- Bar numbers move to top + 13.
- A 13 px semibold label is about 16 px tall, so it overlaps the pins by about 5 px. If the GUI check shows a collision, use a 12 px label **[R-m8]**.

### 3.2 Upper-band gesture (Cubase-like from memory, unconfirmed; commit on release)
| Gesture | Result |
|---|---|
| Drag left-to-right | L = start, R = end, cycle on |
| Drag right-to-left | L = start, R = end, so R < L: a **skip range**, cycle on |
| Press within 6 px of a flag, then drag | Moves only that flag. It stops at the other locator. The nearer flag wins, and R wins a tie **[R-m6]** |
| Click (< 4 px of motion) inside `min(L,R)..=max(L,R)`, or on a flag | Toggles cycle |
| Click outside the span | Snapped seek (as FIX-04), no cycle change (owner decision 6.3) |
| Ctrl/Cmd held | Bypasses snap (same meaning as FIX-04) |

**The maths lives in `dawsu-application` [R-M5].** `RulerGesture::apply` is extended, not duplicated:
- `Draw` keeps the drag direction.
- A new `Toggle` variant flips cycle.
- `Left` and `Right` keep their stop-at-other-locator rule.
- Snapping goes through `app.snap_playhead_ms(raw, bypass)`, so Ctrl and snap behave exactly as FIX-04, and the clamp comes with it.
- A result shorter than 10 ms is dropped, including zero length **[R-m4]**.
- The existing `is_busy()` and finite guards stay.
- The Tauri-era `path: &Path` argument is dropped; native has one document.

**Native side.**
- `apps/native` keeps the draft L and R in `View` while dragging and draws them.
- On release it sends one `Action::RulerGesture { kind, from, to, bypass }`, handled next to `Action::Seek` (`apps/native/src/lib.rs:1102`).
- A press and a release in the same frame count as a click (kittest pushes both in one step) **[R-m5]**.

**Input routing [R-M2, R-M4].**
- `update_ruler_scrub` gets a `scrub_top` parameter (`top + CYCLE_BAND_H`) for its press test, and keeps `top` for the bookmark-pin test.
- `update_cycle_band` handles upper-band presses with the same `blocked`, `hovered` and `pointer_on_background` checks.
- While the cycle gesture is active, it keeps `view.ruler_scrubbing` true, so the existing guards at `timeline.rs:954, 1084-1087, 1360` cover it.
- An upper-band press sends no `Seek` until release, and then only for an outside-span click.

**Fresh maps [R-m7].** The default L..R covers the whole song (`app_save_io.rs:1614-1618`), so every top-strip click toggles cycle until the locators are set. This is expected, and the hints and checklist say so.

### 3.3 Lower band: vertical-drag zoom (Bitwig documents ruler drag-zoom [off]; Ableton-like from memory, unconfirmed)
**Scope.** The lower ruler band only (top + 12 to top + 40). The song row (top + 40 to `lanes_top`) keeps seek-on-press **[R-m13]**. The bookmark-pin press (FIX-08) is checked first.

**The gesture is decided before anything moves (owner decision 6.6).** A press in the lower band records the press point, sets `view.ruler_scrubbing = true` **[R-M4]**, and sends nothing yet. Then:
- **Horizontal motion of 4 px first:** snapped scrub, exactly as FIX-04, with the first seek sent then.
- **Vertical motion of 4 px first:** **zoom**. Each frame applies `factor = exp(-dy_frame · 0.01)`, where `dy_frame` is the per-frame pointer delta, so dragging down gives `factor < 1`, which zooms in. It goes through `zoom_view(view, press.x - time_left, factor, View::zoom_out_cap(..))` **[R-m1]**. No seek is sent, and `ruler_scrubbing` stays true until release, so a drag that leaves the ruler cannot recentre the overview or touch the lanes.
- **Release under 4 px**, including a press and release in the same frame: one snapped seek (a click).

**FIX-04 test change, approved under decision 6.6 [R-M1].** Rewritten with assertions of the same strength:
- `fix04_follow_and_snap.rs:119-121` becomes: after the press only, the position is unchanged and `ruler_scrubbing` is true; after a horizontal move of 4 px or more, the position is the snapped value (1625).
- `:152-157` becomes the same with Ctrl, comparing raw values (about 1148).
- The click assertions (`:89-108`) and the drag-across-the-tempo-change assertion (`:123-130`) stay as they are.

The hint "Drag up/down: Zoom" is added for the lower band.

### 3.4 Audio: one boundary rule (`dawsu-audio/src/cycle.rs`, new) [R-m3]
`cycle_step(position_ms, cycle: Option<(f64, f64)>, ms_per_frame) -> (jump_to: Option<f64>, frames_to_boundary: Option<usize>)`. `frames_to_boundary` is measured from the position **after** any jump. With ε = `ms_per_frame * 1e-4` (as `lib.rs:1146`):
- **Loop (L < R):** at or past R − ε, jump to L, and the boundary is R (measured from L after a wrap). This is the current behaviour, moved unchanged.
- **Skip (R < L):**
  - inside `[R − ε, L)`: jump to L, with no boundary afterwards;
  - before R − ε: the boundary is R;
  - at or past L: no boundary.
- **L == R:** nothing.

**In the mixer.**
- Every jump, loop or skip, calls `seek_internal(left, false)` and increments `cycle_wraps`.
- Both modes jump to L, so the clock re-anchor at `lib.rs:2552` (`cycle.map(|(l, _)| l)`) stays correct unchanged.
- The jump is a hard cut, as today (decision 6.8).

**Playback that starts or seeks inside a skipped span** jumps to L at the start of the next block.

**Past the song's end** there is no auto-stop in `dawsu-audio` or `dawsu-application` today. A skip range with L at the song's end behaves as cycle off does today **[R-m11]**.

### 3.5 Application rules [R-M3]
- **The cycle condition on load** (`app_save_io.rs:1619`, `app_playback.rs:223`) becomes `L != R`.
- **The pending tuple** becomes `(pre_duration, saved_left, saved_right, saved_cycle)`.
  - It is armed when `saved_left > pre_duration`, or when `saved_right` is missing or greater than `pre_duration`.
  - On `SongReady`, if neither locator changed since load, both are restored, each clamped to the real duration, and then `cycle = saved_cycle && L != R`.
- **The file format is unchanged.** An older build that opens a session with a saved skip range turns cycle off, which is harmless.
- **Cycle off:** locators are still drawn, and playback ignores them.
- **R at the song's end:** R is clamped to the duration, and the wrap happens there.

## 4. Tasks (three slices on the Phase 2 integration branch)

**Branching (user decision 2026-12-04, phase-batched review).** Cut `phase-2-ui` from `origin/main` once. Each slice is a branch stacked on `phase-2-ui` and merges into it after:
- a green local gate on its exact commit;
- a GUI check, for UI slices.

There is no per-slice `/ready-review`. At the end of Phase 2 (after P2-05), one independent `/ready-review` covers `origin/main...phase-2-ui` and posts a `READY` comment on the integration PR, and only then does it merge to `main`. Proposal: vault `agents/context-proposals/2026-12-04-phase-batched-review.md`.

### S1 — Audio skip range and reload rules (`dawsu-audio`, `dawsu-application`). About 2–3 hours.
1. **Failing tests first**, `cycle.rs` unit tests:
   - `loop_wraps_at_right_and_splits_block`;
   - `loop_boundary_measured_from_left_after_wrap`;
   - `skip_jumps_from_right_to_left_once`;
   - `skip_epsilon_before_right_jumps_without_a_one_frame_block`;
   - `start_inside_skip_span_jumps_to_left`;
   - `past_left_in_skip_mode_has_no_boundary`;
   - `equal_locators_do_nothing`.
2. **Mixer tests** (modelled on `lib.rs:3507`):
   - `mixer_skip_range_splits_block_and_resets_once`;
   - `mixer_skip_jump_counts_as_a_wrap` (`cycle_wraps == 1`).
3. **Add `cycle.rs`** and replace the inline block. **Accept:**
   - the tests above pass;
   - `mixer_cycle_wrap_splits_live_block_and_resets_once` still passes;
   - the architecture test passes, with the `lib.rs` count measured before and after.
4. **`rt_no_alloc.rs`:** add a reversed `harness.cycle(Some((2500.0, 100.0)))` pass. **Accept:** zero allocations, and the position ends past 2500 ms, which proves a jump happened **[R-m12]**.
5. **`drum_vst.rs` test `cycle_wrap_flushes_sustain_and_all_notes_off` [R-m9]:**
   - inject CC 64 = 127 in-module with `source.midi_state.track_event(0xB9, 64, 127)`;
   - trigger a held note;
   - call `reset()`, then process one block;
   - assert that the `RecordingProcessor` events of that block contain CC 64 = 0, a Note Off for the held pitch, CC 123 and CC 120, in that order.

   **Accept:** the test passes. If it fails, fix only the flush in `reset` or the next-block path.
6. **Apply the `L != R` rule and the two-locator pending restore.** **Accept:**
   - `reversed_cycle_survives_reload` (synchronous);
   - `reversed_cycle_survives_async_reload`, with L at the song's end and past the provisional length: exact L, R and cycle after `SongReady`, and after save then reopen;
   - the existing `project_workflow_b.rs:2187-2213` stays green.

   No existing test asserts that a reversed range turns cycle off (checked: `project_workflow_b.rs:2197-2305`, `async_song_decode.rs:99`, `dawsu-editor/tests/timeline.rs:226`).
7. **Verify:**
   - `cargo nextest run -p dawsu-audio -p dawsu-application`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `node tools/verify-handoff.mjs --auto`

### S2 — Cycle band: drawing, gesture, colours, hints (`apps/native`, `dawsu-application`). About 3–4 hours.
1. **New `apps/native/src/cycle_ruler.rs`** (under 400 lines): `paint_ruler(..)`, which receives the moved tick block with bar numbers at top + 13; `paint_cycle_band(..)`; and `update_cycle_band(..)`.
2. **`timeline.rs`** calls these three. `update_ruler_scrub` gets `scrub_top`, and the pin test keeps `top`. The cycle gesture sets `view.ruler_scrubbing`. **Accept:**
   - the architecture test passes;
   - `timeline.rs` non-test lines do not grow;
   - an upper-band press sends no `Seek` before release.
3. **Extend `RulerGesture`** in `dawsu-application`:
   - `Draw` keeps direction;
   - add `Toggle`;
   - snap through `snap_playhead_ms(raw, bypass)`;
   - add the 10 ms minimum;
   - drop the `path` argument.

   Unit tests: draw forward and back, flag stops, zero and short lengths dropped, Toggle, the busy guard. Native sends `Action::RulerGesture { kind, from, to, bypass }`.
4. **Colours:**
   - add `cycle`, `locator`, `reverse` and `loop` to `Palette`, with `DARK` on the Obsidian values, and map them in `native_palette`;
   - flip `schemes.rs:305-309` to native, and update the module doc at `:6-8` and the tooltip at `:538`;
   - the Reverse Cycle row's text notes that it also sets the error colour.
5. **Hints.** `status.rs:102` ruler hints become: "Drag top strip: Cycle range · Click in range: Cycle on/off · Click outside: Move playhead · Drag right-to-left: Skip range · Ctrl: No snap".
6. **Headless tests** in a new `smoke_tests/cycle_ruler.rs` (egui_kittest):
   - `upper_band_drag_sets_locators_and_cycle_on` (snapped values);
   - `upper_band_reverse_drag_makes_skip_range`;
   - `upper_band_click_inside_span_toggles_cycle`;
   - `upper_band_click_outside_span_seeks_snapped`;
   - `upper_band_press_does_not_scrub`;
   - `dragging_l_flag_moves_only_l`;
   - `flag_drag_stops_at_other_locator`;
   - `ctrl_drag_bypasses_snap`;
   - `tiny_ctrl_drag_loop_is_dropped`;
   - `one_ruler_gesture_action_per_gesture`;
   - `reverse_tint_uses_reverse_colour` (paint shapes);
   - the bookmark-pin test at `timeline.rs:2168` stays green.
7. **Verify:**
   - `cargo nextest run -p dawsu-native -p dawsu-application`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - the full gate
8. **Manual GUI check** on a copied map (checklist below).

### S3 — Lower-band vertical zoom (`apps/native`). About 1–2 hours.
1. **Pending, scrub and zoom states** in the scrub state used by `follow_ui.rs` (`scrub_top` from S2). `ruler_scrubbing` is true from the press.
2. **Tests:**
   - `vertical_drag_down_zooms_in_and_keeps_press_time_within_1px`;
   - `vertical_drag_does_not_move_the_playhead`;
   - `vertical_zoom_drag_into_overview_does_not_recentre`;
   - `vertical_drag_stops_at_zoom_out_cap`;
   - `horizontal_drag_still_scrubs_without_zoom`;
   - `song_row_press_still_seeks_on_press`;
   - the rewritten FIX-04 assertions (3.3).
3. **Hint:** "Drag up/down: Zoom" for the lower band.
4. **Verify:** as in S2, plus a manual GUI check.

**Done when:**
- all three slices are merged into `phase-2-ui` with green gates and GUI checks;
- `roadmap-tasks.json` P2-03 is set to `passes: true` on `phase-2-ui`;
- the vault `now.md` is updated.

The `main` merge waits for the Phase 2 catch-all review.

### Manual GUI checklist (S2 and S3)
Open a copy of any map from `tests/fixtures/save-pack` in the built `dawsu-native.exe`, then:
1. **Fresh map:** click the top strip of the ruler. **Expected:** cycle toggles, because the default range covers the whole song.
2. **Loop:** drag left-to-right in the top strip. **Expected:** a band in the scheme's cycle colour (yellow in Obsidian). Press Space and it loops with no gap and no hanging notes; the cut at the loop point is hard, as today.
3. **Skip range:** drag right-to-left. **Expected:** a band in the scheme's reverse colour (red), and playback jumps over it.
4. **Clicks:** click inside the band. **Expected:** the band greys out and playback stops looping. Click the top strip outside the band. **Expected:** the playhead jumps there, and cycle does not change.
5. **`P` key:** select hits and press `P`. **Expected:** L and R jump to the selection.
6. **Zoom:** drag down on the lower ruler. **Expected:** zooms in around the pointer, and the playhead does not move. Drag down past the ruler into the lanes. **Expected:** still zooming, and no hits selected.
7. **Drum VST:** with a drum VST loaded (ideally a high-latency kit), hold a long cymbal across the loop end. **Expected:** the tail cuts at the wrap and no note hangs. Note any hit just after L that does not sound (see the risks).

## 5. Risks and mitigations
| Risk | Mitigation |
|---|---|
| A 12 px strip is too thin to hit | The hit zone is the full 12 px, plus 6 px horizontal slop around the flags. Check at 125% and 150% DPI in the GUI check. If needed, raise `CYCLE_BAND_H`, the only constant |
| Bar labels overlap pins by about 5 px | Accept it, or use a 12 px label if the GUI check shows a collision |
| The `lib.rs` line cap breaks (about 2 lines free) | An `impl Mixer` helper in `cycle.rs` makes the call site three lines or fewer. The architecture test runs in the S1 gate |
| A reversed range was lost on reload during async decode | Two-locator pending restore, plus the async reload test (S1.6) |
| A new gesture leaks into the overview, lanes or roll | `view.ruler_scrubbing` stays true through cycle, pending and zoom gestures. Kittest drags from the ruler into the overview |
| A tiny loop resets every frame (CPU spike, MIDI flush spam) | `RulerGesture` drops results under 10 ms. Kittest covers it |
| After S1 and before S2, a reversed range skips audio with nothing drawn | It is already reachable today (Ctrl+NumPad 1 after Ctrl+NumPad 2 at an earlier time, then `L`). S1 and S2 both land on `phase-2-ui`, so `main` never has one without the other |
| Hard cut at the wrap or skip can click on loud material | Accepted by the owner (decision 6.8). Same as today |
| Drum-VST hits in `[L, L + plug-in latency)` do not trigger after a wrap or skip. `reset()` clears `last_block_end_ms` (`drum_vst.rs:361-371, 398-401`) | Older gap, not caused by this plan. It is observed in manual check 7, and gets its own follow-up if it is audible |
| Deferring the first seek by 4 px makes ruler clicks feel late | A click seeks on release, within one frame. Check it in the GUI test |
| The phase-end review finds problems late | `/plan-review` runs first. Each slice keeps its gate and GUI check. Fixes land on `phase-2-ui` before the `main` merge |
| A hidden flaky test makes the gate red | Rerun with `--stress-count`. The #227 review lists sibling tests that share the pid folder (PR #227 comment) |

## 6. Decisions (owner, 2026-12-04, popups) and assumptions
- **6.1 Band split:** keep 40 px, with a 12 px top strip.
- **6.2 Skip semantics:** Cubase-like R-before-L skip. Still unconfirmed against Cubase itself.
- **6.3 Strip click:** toggle cycle inside the span; seek outside it.
- **6.4 / 6.6 Lower-ruler press:** the gesture is decided after 4 px, so a zoom drag never moves the playhead, and dragging down zooms in. This covers the approved FIX-04 test rewrite in 3.3.
- **6.7 Ledger verify commands:** `roadmap-tasks.json` P2-03 lists `dawsu-audio` and `dawsu-native` only. The slices also run `dawsu-application` tests. The ledger is not edited.
- **6.8 Wrap sound:** keep the hard, sample-exact cut. No declick fade.
- **Review mode:** phase-batched on `phase-2-ui`, with `/plan-review` kept.

**Assumptions:**
- Locator changes stay out of undo.
- The old Tauri arrange view's reversed band (`dawsu-editor/src/transport.rs:45-49`) meant the same skip behaviour.
- `dawsu-editor::Locators` stays unused by the app. `Application`'s `f64` fields remain the source of truth.
- Roll chord marks on the ruler use `p.warning` (`roll.rs:553-562`), the same yellow as Obsidian's cycle. They sit in the lower band, so confusion should be small; this is checked in the GUI pass.
