# Plan: Cubase-Style Volume & Velocity Lane Smart Controls

**Branch:** `t3/cubase-volume-smart-controls` (base: `origin/release/v1.4.0-alpha.1`, `68201a2`)  
**Date:** 2026-12-02  
**Visual spec locked via `/grill-with-pics`:** Round 1 Option B + Round 2A Option A + Round 2B Option X

---

## 1. Goal and Non-Goals

### Goal
Add Cubase Pro 16-style **Controller Display Selection Smart Controls** to both the **Hitsounds Volume lane** (`5..=100%`) and the **Keysounds Velocity lane** (`1..=127` MIDI velocity), powered by one shared pure-Rust transform engine:
1. Show a translucent selection box with **5 always-visible handle pills** (exposing **8 vertical transform modes**, with `Alt` live-swapping corner/center modes) whenever **2+ bars/notes are selected** (via timeline box select, `Ctrl+A`, or dragging a marquee directly inside the Volume/Velocity lane).
2. Implement all **8 vertical Cubase transform modes**:
   - **1 · Tilt Left** (top-left pill)
   - **2 · Compress Left** (`Alt` + top-left pill)
   - **3 · Scale Vertically** (top-center-left pill)
   - **4 · Move Vertically** (top-center-right pill, plus dragging the upper box border)
   - **5 · Compress Right** (`Alt` + top-right pill)
   - **6 · Tilt Right** (top-right pill)
   - **8 · Scale Around Absolute Center** (bottom-right pill)
   - **9 · Scale Around Relative Center** (`Alt` + bottom-right pill)
3. Provide **Option A drag feedback** (ghost original bars, dashed pivot/center anchor line, floating numeric HUD pill positioned clear of handle badges) and **Option X narrow-selection handling** (floating 116 px top handle rail centered over boxes narrower than 116 px, clamped inside lane bounds).
4. Guarantee **preview on drag, 1 atomic undo step on release**, `Escape` / right-click cancel restores originals cleanly, and zero regressions to existing bar click/drag, `Shift+drag` Ramp, or double-click volume bubble.

### Non-Goals
- **No Handle #7 (Horizontal Stretch):** Explicitly excluded so osu! hits never drift off gameplay object timestamps.
- **No file-format, schema, or saved-data migrations.**
- **No new third-party dependencies.**
- **No Tauri UI changes** (`dawsu-native` pure-Rust desktop app only).

---

## 2. Current State

- **Pure ramp math:** `crates/dawsu-editor/src/volume_ramp.rs:1-76` implements `RampShape`, `ramp_at`, and `ramp` with `SAVED_VOLUME_FLOOR = 5`.
- **Hitsounds controller strokes:** `crates/dawsu-application/src/controller.rs:9-360` implements `ControllerStroke::{Drag, Paint, Spread}` with `VolumeBar` (preserving per-hit differences and `SAVED_VOLUME_FLOOR = 5` under R15 so sounds already quieter than 5% are not pushed lower; silent 0% stays unchanged). `Application::select_box` (`crates/dawsu-application/src/app_editing.rs:281-340`) already supports selecting hits by `(from_ms, to_ms, rows, additive, active_lane)`.
- **Hitsounds Volume lane UI:** `apps/native/src/timeline.rs:1058-1117, 1783-1905` draws bars via `volume_bars(lanes_data, active_lane)` (`timeline.rs:516`), handles plain bar click/drag via `Action::MomentVolume` (`timeline.rs:1067-1070`), `Shift+drag` / `Ramp` tool via `Action::Pointer` (`timeline.rs:1071-1091`), and double-click numeric entry via `crate::volume_bubble::show` (`timeline.rs:1897`). Legacy LOC ratchet for `timeline.rs` is `1980` (`+25` margin in `crates/dawsu-application/tests/architecture.rs:31`).
- **Keysounds Velocity lane UI & backend:** `apps/native/src/roll.rs:35, 651-741` currently tracks single selection (`roll.selected: Option<usize>`), single-bar drag (`roll.velocity`), and `Shift+drag` ramp (`roll.ramp`). `crates/dawsu-keysounding/src/editing.rs:284-305` provides `set_velocity` (single value for selected indices); `crates/dawsu-application/src/keysound_session.rs:1598-1610` dispatches `"set_velocity"` and `"velocity_ramp"` with single-step undo snapshots. Legacy LOC ratchets: `roll.rs` `1140`, `main.rs` `1548`, `keysound_session.rs` `2488` (`+25` margin each).

---

## 3. Design

### Architecture & Module Boundaries

```mermaid
flowchart TD
    A["crates/dawsu-editor/src/volume_transform.rs\nPure 8-mode math + ValueBounds (zero deps)"]
    B["crates/dawsu-application/src/controller_transform.rs\nHitsounds VolumeTransformStroke (1 undo step, scoped lanes, R15 floor)"]
    C["crates/dawsu-keysounding/src/editing.rs\nset_velocities(notes, &[(idx, vel)])"]
    D["crates/dawsu-application/src/keysound_session.rs\nJSON action 'set_velocities' (1 undo step)"]
    E["apps/native/src/volume_handles.rs\nShared UI: selection box, 5 handle pills, Option X narrow rail,\nOption A ghosts + pivot line + HUD, lane marquee, AccessKit"]
    F["apps/native/src/timeline.rs\nThin hook into Volume lane (~15 LOC)"]
    G["apps/native/src/roll.rs\nMulti-note selected_notes + thin hook into Velocity lane (~20 LOC)"]
    H["apps/native/src/main.rs\nDispatch VolumeTransform & VolumeMarquee actions (~12 LOC)"]

    A --> B
    A --> E
    C --> D
    B --> H
    D --> G
    E --> F
    E --> G
    F --> H
```

Every new production file stays well under the 800 non-test LOC cap, and edits to legacy-ratcheted files (`timeline.rs`, `roll.rs`, `main.rs`, `keysound_session.rs`) stay well inside their `+25` LOC margins.

### Mathematical Specification (`crates/dawsu-editor/src/volume_transform.rs`)

Given selected items `i = 0..N` (`N >= 2`) with timestamp `t_i`, original value `v_i`, time bounds `t_min = min(t_i)`, `t_max = max(t_i)`, span `S = t_max - t_min`, normalized time position:
- `u_i = if S <= 1e-6 { 0.5 } else { ((t_i - t_min) / S).clamp(0.0, 1.0) }`
- Selection mean `M = (sum_i v_i) / N` (computed over non-silent original values; fallback `abs_center` if empty).
- Value bounds:
  - **Hitsounds:** `ValueBounds::HITSOUNDS = { floor: 5, max: 100, abs_center: 52.5, preserve_silent: true, respect_subfloor: true }`. For any original `v_i`: if `preserve_silent && v_i == 0`, output stays `0`; otherwise `item_floor = if respect_subfloor { v_i.min(floor) } else { floor }` (matches R15 in `controller.rs:173` and `workflows.rs:333`).
  - **Keysounds:** `ValueBounds::KEYSOUNDS = { floor: 1, max: 127, abs_center: 64.0, preserve_silent: false, respect_subfloor: false }`.

Drag input is vertical pointer displacement in value units: `delta_v = current_value_f64 - start_value_f64` (upward drag = positive `delta_v`, downward drag = negative `delta_v`), plus a smooth scale factor derived from `delta_v`:
- `scale_factor(delta_v) = (1.0 + delta_v / (range * 0.5)).clamp(0.0, 3.0)` where `range = (max - floor) as f64` (`95.0` for Hitsounds, `126.0` for Keysounds). Dragging up half the lane doubles spread/scale (`×2.0`); dragging down half the lane collapses to `×0.0` (flat).

The 8 Cubase modes (`TransformMode`):
1. **`TiltLeft` (Handle 1 — TL):** Rightmost bar fixed (`u = 1`), leftmost moves by `delta_v`:
   - `v'_i = v_i + delta_v * (1.0 - u_i)`
   - Pivot visual: anchor dot at right endpoint `(t_max, v_right)`, dashed line from `(t_min, clamp(v_left + delta_v))` to `(t_max, v_right)`.
2. **`CompressLeft` (Handle 2 — `Alt` + TL):** Compress/expand around selection mean `M`, weighted linearly to the left (`w_i = 1.0 - u_i`):
   - `f = scale_factor(delta_v)`
   - `v'_i = M + (v_i - M) * (1.0 + (f - 1.0) * (1.0 - u_i))`
   - Pivot visual: dashed horizontal yellow mean line at `M`.
3. **`ScaleVertically` (Handle 3 — Top-Center-Left):** Multiplicative scale from 0 (clamped to `item_floor..=max`):
   - `f = scale_factor(delta_v)`
   - `v'_i = v_i * f`
   - Pivot visual: dashed horizontal baseline at bottom (`floor`).
4. **`MoveVertically` (Handle 4 — Top-Center-Right & Top Border):** Uniform vertical offset:
   - `v'_i = v_i + delta_v`
   - Pivot visual: dashed horizontal line at shifted mean `clamp(M + delta_v)`.
5. **`CompressRight` (Handle 5 — `Alt` + TR):** Compress/expand around selection mean `M`, weighted linearly to the right (`w_i = u_i`):
   - `f = scale_factor(delta_v)`
   - `v'_i = M + (v_i - M) * (1.0 + (f - 1.0) * u_i)`
   - Pivot visual: dashed horizontal yellow mean line at `M`.
6. **`TiltRight` (Handle 6 — TR):** Leftmost bar fixed (`u = 0`), rightmost moves by `delta_v`:
   - `v'_i = v_i + delta_v * u_i`
   - Pivot visual: anchor dot at left endpoint `(t_min, v_left)`, dashed line from `(t_min, v_left)` to `(t_max, clamp(v_right + delta_v))`.
7. **`ScaleAroundAbsoluteCenter` (Handle 8 — BR):** Expand/compress dynamics around fixed lane center `C = abs_center` (`52.5%` / `64`):
   - `f = scale_factor(delta_v)`
   - `v'_i = C + (v_i - C) * f`
   - Pivot visual: dashed horizontal cyan line at `abs_center`.
8. **`ScaleAroundRelativeCenter` (Handle 9 — `Alt` + BR):** Expand/compress dynamics around selection mean `M`:
   - `f = scale_factor(delta_v)`
   - `v'_i = M + (v_i - M) * f`
   - Pivot visual: dashed horizontal yellow line at `M`.

Rounding & clamping: `v'_i.round_ties_even().clamp(item_floor as f64, bounds.max as f64) as i32`, with `NaN`/`Inf` sanitized to `v_i`.

### Locked Visual & Interaction Contract (`apps/native/src/volume_handles.rs`)

- **Activation:** Whenever `selected_bars.len() >= 2` (in Hitsounds: `shown.iter().filter(|b| b.selected)` with at least 2 distinct timestamps; in Keysounds: `roll.selected_notes.len() >= 2` for notes in the active track).
- **Selection box geometry:**
  - Horizontal span: `[min_selected_x - 10.0, max_selected_x + 10.0]` clipped horizontally to `volume_lane` (with guard: only rendered when intersecting `volume_lane`).
  - Vertical span: full lane height `[lane.top() + 4.0, lane.bottom() - 2.0]` (Option B).
  - Fill `rgba(90, 200, 250, 0.08)`, border `1.2 px` `rgba(90, 200, 250, 0.65)`.
- **5 Always-Visible Dark Handle Pills (Option B) + Narrow Rail (Option X):**
  - Each pill is `18×18 px` (22×22 px hit target per `daw-ui-presets` "hit area larger than what is drawn"), `#1c1c1f` fill, `#3a3a41` border, active/hovered `#084266` fill + `#5ac8fa` border/icon.
  - When `box_width >= 116.0`:
    - TL `(x0 + 13, top + 13)`: `TiltLeft` (or `CompressLeft` when `Alt` held)
    - Top-Center-Left `(mid - 12, top + 13)`: `ScaleVertically`
    - Top-Center-Right `(mid + 12, top + 13)`: `MoveVertically`
    - TR `(x1 - 13, top + 13)`: `TiltRight` (or `CompressRight` when `Alt` held)
    - BR `(x1 - 13, bot - 13)`: `ScaleAroundAbsoluteCenter` (or `ScaleAroundRelativeCenter` when `Alt` held)
    - Upper border strip (`top..top+10`, excluding corner/center pills) also starts `MoveVertically` (Cubase #4 fidelity).
    - Bottom-left subtle `Alt: Compress / Rel` hint chip when `box_width >= 180.0` (lights accent when `Alt` is held).
  - When `box_width < 116.0` (Option X):
    - Selection box top drops by `24 px` (`lane.top() + 28.0`) and a crisp `116×22 px` floating rail (`#151517`, `#5ac8fa` border) sits at `lane.top() + 4.0`, centered over `mid` and clamped inside `[lane.left() + 4.0, lane.right() - 120.0]`, connected by a 1 px vertical leader line to the box top, housing all 5 pills spaced cleanly with zero overlap.
- **Modifier toggling mid-drag:**
  - Holding or releasing `Alt` **mid-drag** while dragging TL, TR, or BR live-switches between the paired modes (`TiltLeft <-> CompressLeft`, `TiltRight <-> CompressRight`, `ScaleAroundAbsoluteCenter <-> ScaleAroundRelativeCenter`) and recomputes immediately from the immutable pre-drag snapshot — no stuck state, no drift!
- **Active Drag Feedback (Option A):**
  - Draw translucent white ghost bars (`rgba(255, 255, 255, 0.14)`) at every selected bar's original pre-drag height behind the live bars.
  - Draw the dashed pivot/center line (+ yellow `#ffd60a` anchor dot for Tilt Left/Right).
  - Draw a floating numeric HUD pill (`#1c1c1f`, `#5ac8fa` border) anchored near the bottom-left of the box (or outside if narrow), never overlapping any handle pill: e.g. `Tilt Left  −26%`, `Compress Right  ×0.74`, `Move  +14%`, `Scale V  ×1.25`, `Rel Center  ×1.40`.
  - Pressing `Escape` or right-clicking during a handle drag cancels the stroke and restores original volumes/velocities cleanly with zero undo entry.
- **Pointer priority inside Volume / Velocity lane (prevents conflicts):**
  1. Active handle drag (continues until primary release or cancel).
  2. Active marquee selection drag (continues until primary release).
  3. Handle pill / upper-border press (when 2+ bars selected and not `Shift`-ramping) -> starts handle transform drag!
  4. `Shift+drag` or `Ramp` tool -> existing Ramp gesture (unchanged).
  5. Double-click on bar (Hitsounds) -> existing `volume_bubble` numeric entry (unchanged).
  6. Plain press within `BAR_REACH_PX` (`10 px`) of a bar -> existing bar volume/velocity drag (unchanged; in Keysounds, clicking a bar selects it, `Ctrl`/`Shift`+click toggles membership in `selected_notes`).
  7. Plain press on empty lane background (outside `BAR_REACH_PX` of any bar, not `Alt`-paint) -> starts **Volume/Velocity Marquee Selection**! Draws dashed cyan marquee rect; on drag/release selects all visible bars whose `x` lies within `[x0, x1]` (Hitsounds calls `app.select_box(from_ms, to_ms, &volume_scope, additive, None)`; Keysounds updates `roll.selected_notes` & `roll.selected`). Click without drag (`< 3 px`) on empty background clears volume selection cleanly.
- **AccessKit accessibility:**
  - Every handle pill registers `resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, mode.accessible_label()))` (e.g. `"Tilt Left"`, `"Scale Vertically"`, `"Move Vertically"`, `"Tilt Right"`, `"Scale Around Absolute Center"` — updating to `"Compress Left"`, `"Compress Right"`, `"Scale Around Relative Center"` when `Alt` is held) so screen readers and `egui_kittest` can locate and drag every handle cleanly.

### Backend Integration

- **Hitsounds (`crates/dawsu-application/src/controller_transform.rs` + `app_editing.rs`):**
  - Add `ControllerStroke::Transform(VolumeTransformStroke)` or dedicated `Application` methods:
    - `begin_volume_transform(&mut self, mode: TransformMode, scope: Option<&[usize]>) -> bool`: snapshots selected `VolumeBar`s (time, shared volume, per-lane gains), starts `composer.history.begin(mode.undo_label())`, returns `false` if `< 2` distinct moments or busy.
    - `update_volume_transform(&mut self, mode: TransformMode, delta_v: f64)`: recomputes every bar from the immutable pre-drag snapshot via `dawsu_editor::volume_transform::apply_transform`, mutates `composer.history.edit(true, ...)` only when values changed, bumps `view_revision`.
    - `finish_volume_transform(&mut self)`: commits 1 undo step if changed, else `composer.history.cancel()` (clean dirty flag on no-op!).
    - `cancel_volume_transform(&mut self)`: restores original values via `composer.history.cancel()`, bumps `view_revision`.
  - Scoped lanes: `VolumeBar` already preserves per-hit offsets within a moment; each hit's original gain in `bar.gains` is transformed individually (just like `VolumeSpread::apply` in `controller.rs:180-191`) and `collapse_uniform_moment_volume` keeps moment storage tidy.
- **Keysounds (`crates/dawsu-keysounding/src/editing.rs` + `keysound_session.rs` + `apps/native/src/roll.rs`):**
  - Add pure `pub fn set_velocities(notes: &[KeysoundNote], updates: &[(usize, u8)]) -> Vec<KeysoundNote>` (clamps each to `1..=127`, ignores out-of-bounds indices, leaves all other fields untouched).
  - Add `"set_velocities"` arm in `keysound_session.rs` (one atomic undo snapshot, updates track notes from JSON array `updates: [[index, velocity], ...]`).
  - In `Roll` (`apps/native/src/roll.rs`): add `pub selected_notes: std::collections::BTreeSet<usize>` (synced when `selected` changes or notes are deleted/refreshed). While dragging a handle in Velocity lane, `volume_handles` previews transformed velocities directly over `roll`'s painted bars (with zero backend chatter mid-drag!), and on release emits one `Ask::Send(json!({ "kind": "set_velocities", "trackId": track, "updates": [...] }))` -> single undo step!

---

## 4. Tasks (Ordered, with Acceptance Criteria & Verification)

1. **Task 1 — Pure 8-mode transform engine (`crates/dawsu-editor/src/volume_transform.rs`, exported in `crates/dawsu-editor/src/lib.rs`)**
   - *AC:* All 8 `TransformMode` variants, `ValueBounds::HITSOUNDS` and `ValueBounds::KEYSOUNDS`, `apply_transform`, `transform_mean`, `hud_readout`, and edge cases (`N < 2`, equal timestamps `S == 0`, `NaN`/`Inf`, silent `0%`, sub-5% R15 preservation, clamping `[5..=100]` and `[1..=127]`, `delta_v == 0` identity).
   - *Verify:* `cargo test -p dawsu-editor volume_transform` (unit tests for every mode & edge case).

2. **Task 2 — Hitsounds backend stroke (`crates/dawsu-application/src/controller_transform.rs` + thin `Application` methods in `app_editing.rs` / `lib.rs`)**
   - *AC:* `begin_volume_transform` / `update_volume_transform` / `finish_volume_transform` / `cancel_volume_transform` apply live previews from immutable pre-drag snapshot, respect lane scope and R15 5% floor, commit as **1 undo step** (so single `Ctrl+Z` restores exact pre-drag volumes), cancel cleanly on no-op or `Esc`, and bump `view_revision`.
   - *Verify:* `cargo test -p dawsu-application controller_transform` (integration tests covering all 8 modes, multi-lane scope, 5% floor, no-op cancel, single-step undo/redo).

3. **Task 3 — Keysounds batch velocity mutation (`crates/dawsu-keysounding/src/editing.rs` + `crates/dawsu-application/src/keysound_session.rs`)**
   - *AC:* `set_velocities` updates arbitrary `(noteIndex, velocity)` pairs clamped to `1..=127`; `"set_velocities"` JSON action commits in **1 Keysounds undo step** (`undo` restores all notes at once).
   - *Verify:* `cargo test -p dawsu-keysounding set_velocities` and `cargo test -p dawsu-application keysound_session` (unit + session undo/redo test).

4. **Task 4 — Shared Smart Handles UI (`apps/native/src/volume_handles.rs`) + thin hooks in `timeline.rs`, `roll.rs`, `main.rs`**
   - *AC:* Renders Option B full-lane box + 5 dark handle pills, Option X floating top rail for `< 116 px` boxes, Option A ghost bars + dashed pivot/mean line + floating numeric HUD pill during drag, `Alt` live glyph & mode switching, `Esc`/right-click cancel, marquee selection in both Volume and Velocity lanes, AccessKit labels on all 5 handle pills, and zero regression to `Shift+drag` Ramp, plain bar drag, or double-click volume bubble. All legacy files remain under `architecture.rs` LOC ratchets.
   - *Verify:* `cargo test -p dawsu-native volume_handles` + `cargo test -p dawsu-application --test architecture`.

5. **Task 5 — Strict `egui_kittest` user-journey suite (`apps/native/src/smoke_tests/volume_handles.rs`)**
   - *AC:* Drives real UI pointers/modifiers (never bypassing via `Application` mutators):
     - Marquee drag in Volume lane selects 2+ bars and reveals all 5 accessible handle pills.
     - Real pointer drags on **Tilt Left**, **Alt + Compress Left**, **Scale Vertically**, **Move Vertically**, **Tilt Right**, **Alt + Compress Right**, **Scale Around Absolute Center**, **Alt + Scale Around Relative Center** produce the exact expected directional volume changes, single `Ctrl+Z` undoes cleanly, and `Esc` mid-drag cancels with clean dirty flag.
     - Narrow selection (`< 116 px`) renders the floating exterior rail with all 5 handle pills non-overlapping inside viewport bounds.
     - Keysounds Velocity lane marquee selection + handle drag commits batch velocity update and `Ctrl+Z` undoes cleanly.
     - Cramped `1024x640` viewport keeps selection box and all 5 handle pills inside bounds with zero error banners.
   - *Verify:* `cargo test -p dawsu-native --bin dawsu-native smoke_tests::volume_handles -- --nocapture`.

6. **Task 6 — Independent `/ready-review` & full workspace verification gate**
   - *AC:* Fresh independent reviewer subagent audits diff + untracked files; `node tools/verify-handoff.mjs --auto` passes 100% (Clippy `-D warnings`, all workspace tests + architecture LOC ratchets, `dawsu-native` build).

---

## 5. Risks and Mitigations

- **Legacy LOC ratchets (`timeline.rs`, `roll.rs`, `main.rs`, `keysound_session.rs`):** Every heavy piece lives in new focused files (`volume_transform.rs`, `controller_transform.rs`, `volume_handles.rs`, `smoke_tests/volume_handles.rs`); edits to legacy files are capped at <= 15 lines each and checked by `tests/architecture.rs`.
- **Pointer-gesture collision in Volume lane:** Strict precedence order (active handle > active marquee > handle pill hit > `Shift` ramp > double-click bubble > bar hit within `BAR_REACH_PX` > empty-background marquee) guarantees existing bar dragging and `Shift+drag` ramps never break.
- **No-op clicks on handle pills dirtying the undo stack:** Both Hitsounds (`finish_volume_transform`) and Keysounds (`set_velocities` dispatch) compare post-drag values against pre-drag originals and call `cancel()` / skip sending if unchanged.
- **Narrow selections clipping off left/right edges of `volume_lane`:** The Option X 116 px rail clamps `rx0` into `[lane.left() + 4.0, (lane.right() - 120.0).max(lane.left() + 4.0)]`.
- **Single-timestamp selections (`t_min == t_max`):** `u_i = 0.5` prevents divide-by-zero; `NaN`/`Inf` drag inputs are rejected/sanitized.
- **Keysounds note index staleness:** If `roll.summary` refreshes mid-drag (e.g., map switches), active velocity handle drag cancels automatically (`track_id` / `note_count` mismatch guard).

---

## 6. Open Assumptions & `/plan-review` Mitigations Adopted

All 4 Critical (`C1–C4`), 5 Major (`M1–M5`), and 2 Minor (`m1–m2`) findings from independent `/plan-review` (`05d27a58-56e2-4bb4-bd16-07a3c4f13542`) are adopted directly into implementation:
- **C1:** `delta_v` uses unclamped screen-space `(start_y - current_y) / (lane.height() - 3.0).max(20.0) * range` so drags work past `lane.top()` / `lane.bottom()`.
- **C2:** `Escape` intercepted in `main.rs` and extracted `apps/native/src/keysound_keys.rs` BEFORE `self.app.key` whenever a handle/marquee/controller stroke is active (cancels without deselecting); mutating shortcuts suppressed while stroke open.
- **C3:** Extract `apps/native/src/keysound_keys.rs` (frees ~60 LOC in `main.rs`), place `impl Application` transform methods in `crates/dawsu-application/src/controller_transform.rs` (0 LOC added to `app_editing.rs`).
- **C4:** Populate `view.cache.volume_bars` before `timeline.rs:1060`, gate lines `1060–1117` via `volume_handles::owns_pointer`, suppress `volume_bubble` on handles, handle off-window release.
- **M1:** Snapshot `volume_scope` on Volume marquee `Down` and commit `select_box` on release.
- **M2:** Store stroke as `ControllerStroke::Transform`, expose `active_volume_transform_mean()`, compare `matches_original` on finish (no-op -> `cancel()`), call `refresh_recovery_edit()` + `bump_view_revision()`.
- **M3/M4:** Keysounds multi-select uses `Ctrl/Cmd`+click (`Shift` stays Ramp), `Ctrl+A` / multi-delete / `Escape` in `keysound_keys.rs`, clear/prune `selected_notes` & cancel `vel_handles` on track/map/revision change, `primary_released()` + `secondary_pressed()`, register `"set_velocities"` in `keysound_session.rs` `mutating` list + `O(N+U)` `editing::set_velocities`.
- **M5/m1:** Key 5 handle pill `egui::Id`s by fixed `HandleSlot` (mid-drag `Alt` toggle stays alive), 2-pass `paint_ghosts` + `show_overlay`, wheel locked during drag, Option X centers `rx0 + [14, 36, 58, 80, 102]`, guard `lane.height() >= 48.0`.

## 7. Cubase Pro 16 Drum Editor Operations (User Addendum — No Lengths, No `Ctrl/Cmd` Snap Toggle)
- **`Select` double-click-and-drag on `Down`** (`timeline.rs` double-click detection on `pressed_left` + `crates/dawsu-editor/src/tools.rs` / `paint.rs` + `app_editing.rs`): empty -> insert hit + `Stroke::Paint` repeat drag; existing hit -> delete hit + `Stroke::Wipe` multi-delete drag.
- **On-the-fly insert modifiers (`crates/dawsu-editor/src/paint.rs`, shrinking `tools.rs` below 899 LOC):**
  - Drag up/down -> volume/velocity on the fly (existing).
  - `Alt/Opt` + drag up/down -> move newly inserted hit(s) across lanes/rows ("pitch").
  - `Shift` + drag left/right -> adjust newly inserted hit(s) time position left/right (respecting current Snap; no `Ctrl/Cmd` snap toggle).
- **Toolbar `Insert Vol` / `Note Insert Velocity`** (`apps/native/src/tools.rs`): compact numeric `DragValue` (`5..=100%`) + preset dropdown (`▾`: `35% Ghost`, `70% Mid`, `85% Loud`, `100% Hard`) synced with `scene.insert_volume` / `app.set_insert_volume`.
