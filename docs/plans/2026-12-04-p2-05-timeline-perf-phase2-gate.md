# P2-05 — FIX-11: smooth timeline at 144 Hz, decoupled playhead/meters, Phase 2 gate (plan rev 2, 2026-12-04)

**Status:**
- Rev 2 folds in the `/plan-review` result: **changes requested**, 0 Critical, 8 Major, 12 Minor. Every Major was checked against the code. Fixes are marked **[R-Mn / R-mn]**.
- **Approved by the owner on 2026-12-04**, with decisions 6.1 and 6.2 settled; chain: S1–S5.
- **Base:** `p2-04-s6-drop-watch` @ `eacc359`. P2-05 slices stack on P2-04, which merges into `phase-2-ui` after its GUI check.
- **Review policy:** phase-batched; one catch-all `/ready-review` of `phase-2-ui` before the Phase 2 merge to `main`.

**Spec:** `docs/MASTER_ROADMAP.md:105` (`FIX-11`; removed in `a334afe`, read with `git show a334afe^:docs/MASTER_ROADMAP.md`) and harness plan § p1-11. Built: S1-S7 done, `roadmap-tasks.json` P2-05 `passes: true`:
- culling;
- a diamond mesh;
- a waveform level-of-detail (LOD) pyramid;
- text caching;
- lock-free telemetry;
- same-pixel-column collapse;
- a GPU memory audit.

Tests the spec names: `diamond_mesh_matches_shapes_at_three_zooms`, `same_column_hits_collapse`, `song_objects_culled_to_view`, and the `#[ignore]` benchmark `perf_timeline_15_lanes_5min`.

**Owner decisions (2026-12-04, logged in vault `DECISIONS.md`):**
- **Paint time:** measured before and after, but **not gated**.
- **Crowded pixel columns:** hits in one pixel column draw as **one diamond**.
- **Idle GPU memory:** measured **and reduced**.

## 1. Goal and non-goals
**Goal.** The timeline stays smooth on a 144 Hz display with a 15-lane, 5-minute map, in two ways:
- **Paint cost:** per-frame paint work scales with what is on screen, not with the whole map.
- **Repaint rate:** nothing repaints faster or slower than it should.

Idle GPU memory is measured and cut where it is safe. Phase 2 then closes with the full gate and the catch-all review.

**Non-goals:**
- **A hard FPS gate.** Excluded by owner decision.
- **Partial-region repaints.** egui repaints whole windows.
- **A persistent text cache, unless profiling shows a need [R-M1].** epaint already keeps any galley used in the previous frame (`epaint-0.37.0/src/text/galley_cache.rs:248-253`). An app cache could also outlive font-atlas resets and draw garbled text.
- **Telemetry.** It is already lock-free.
- **The Keysounds roll.** It is unaffected by the collapse rule.
- **A new Win32 dependency [R-M6].**

## 2. Current state (mapped on `eacc359`; PR #210 did part of FIX-11)

| Area | State | Evidence |
|---|---|---|
| Hit culling | `partition_point` per row, widened by the diamond radius | `timeline.rs:1426-1431, 1654-1655` |
| Diamond mesh | One Mesh built fresh every frame; strokes are `closed_line(vec)`; custom fills add 2 `rect_filled` | `timeline_paint.rs:38-82`; `timeline.rs:1650-1681` |
| Same-column collapse | **Missing** for hits | — |
| Text | Laid out each frame but **reused** by epaint when unchanged since last frame. Combo numbers: 5 layouts per head (outline and fill) | `galley_cache.rs:248-253`; `timeline.rs:1342-1349` |
| Waveform | Power-of-2 pyramid; edge merge is O(span) | `wave.rs:263-274` |
| Song row | **Not culled.** `gameplay_spans` are **not time-sorted** (sliders first, then spinners); `points` are sorted | `presentation.rs:24-31, 53, 65`; `timeline.rs:1298-1352` |
| Overview, volume, grid | Up to about 3,300 polygons per frame; volume bars not culled; `grid::marks` called 3× per frame | `timeline_ux.rs:466-500`; `timeline.rs:1016, 1222, 1277, 1825-1846`; `cycle_ruler.rs:41` |
| Repaint | `request_repaint_after(16ms)` while playing gives about 48 fps on 144 Hz (16 ms after each frame, rounded to the next vsync) [R-M4]; jobs, strokes and the osu! link also hold 16 ms; preview and spectrum call `request_repaint()` without a limit; live MIDI is polled on the UI thread | `debug_drawer.rs:72-99`; `preview.rs:479-480`; `spectrum.rs:120, 190`; `app_save_io.rs:1362-1384` |
| GPU setup | eframe defaults: `LOW_LATENCY` surface; `HighPerformance` adapter; `PRIMARY \| GL` backends; `MemoryHints::Performance` (128 MB / 64 MB blocks); `WGPU_BACKEND` / `WGPU_POWER_PREF` environment overrides honoured | `lib.rs:114`; `egui-wgpu setup.rs:206-277`; `wgpu-hal lib.rs:445-456` |
| Benchmark | None | — |

**Size limits.** `timeline.rs` is at about 1969 of a 2005 ceiling. `mixer.rs` and `start.rs` are over their baselines but under their ceilings. New code goes in new modules.

## 3. Design
```mermaid
flowchart TD
  TL["timeline.rs (smaller; baseline lowered)"] --> HP["hit_paint.rs: paint_row_hits<br/>cull → collapse by floor(ms/ms_per_px) → batch"]
  TL --> SR["song row: spans sorted once per token,<br/>cull widened by max_span_ms"]
  TL --> GR["grid marks once (lanes + song row)"]
  FF["finish_frame"] --> RP["repaint_policy(state) (pure)"]
  RUN["run_app"] --> GPU["gpu_memory::wgpu_options()<br/>from defaults: LOW_LATENCY kept,<br/>env overrides kept, MemoryUsage hints"]
  RUN --> F12["F12: wgpu allocator report"]
  BENCH["perf_timeline_15_lanes_5min (#[ignore])"] -.-> TL
```

### 3.1 Benchmark first (S1)
- **Benchmark** `perf_timeline_15_lanes_5min`, marked `#[ignore]`:
  - a synthetic 15-lane, 5-minute map at 3 zooms;
  - records the median `harness.step()` time and, **separately**, the `ctx.tessellate` time [R-m9];
  - records the shape and vertex counts.
- **Where the numbers go:** the PR and `claude-progress.txt`. They are not gated.
- **Shape-count guard.** A non-ignored test uses a **small** fixture and asserts an upper bound on shapes per frame. Each slice ratchets the bound down.

### 3.2 Hit painter (S2) [R-M7, R-m1, R-m2, R-m3]
- **Move.** Only the hit loop (`timeline.rs:1650-1681`), `DiamondBatch` and the volume-bar flush move out, into `hit_paint::paint_row_hits(painter, row, view, geometry, problem_times, batch, bars)`.
  - The header UI stays where it is.
  - This is a pure move commit on its own, and it lowers the `timeline.rs` baseline in `crates/dawsu-application/tests/architecture.rs:29`.
- **Collapse.**
  - **Bucket:** `floor(ms / ms_per_px)`, from absolute time, so groups stay put while the view scrolls. Consecutive hits in one row and bucket draw one diamond.
  - **Representative:** the loudest hit. Muted (`None`) counts as lowest; on a tie, the later hit wins.
  - **Drawing:** at the representative's x, with its colour and custom volume bar.
  - **Stroke:** white if any member is selected, else red if any member has a problem.
  - **Scope:** hitsound lanes only. Hit-testing is unchanged: a click picks the nearest real hit.
  - **Drum rows and folded families:** these already merge members, so hits at the same time there collapse at every zoom. That is accepted and tested.
- **Strokes** go into one anti-aliased mesh through `epaint::tessellator::Path::stroke_closed` with feathering 1/ppp, instead of a `closed_line(vec)` per hit.
  - Mesh reuse through `Arc::get_mut` is optional; it saves only one allocation.
  - Lane colours are parsed once per row.
- **Tests:**
  - `diamond_mesh_matches_shapes_at_three_zooms`
  - `same_column_hits_collapse`
  - `collapse_is_stable_while_scrolling`
  - `collapsed_column_uses_loudest_and_any_selected`
  - `cotimed_hits_in_merged_drum_row_draw_once`
  - `collapse_never_hides_a_lone_hit`

### 3.3 Culling (S3) [R-M2, R-m4, R-m5]
- **Song row.**
  - **Spans:** `Song` (`timeline.rs:764`) sorts `gameplay_spans` by start once per token and keeps `max_span_ms`. Visible spans fall in `[view_lo − max_span_ms, view_hi + reach]`, followed by the existing per-span overlap check.
  - **Points:** culled with `partition_point`, keeping `hi + 1` and absolute indices (the loop reads `points[at+1]` and `radii[at]`).
- **Volume lane.** Culled with `partition_point`, plus one bar on each side so the connecting lines stay. `bars` are built once per token, in the cache.
- **Grid.** `Spec::of` runs once per frame. `grid::marks(…, false)` is shared by the lanes and the song row; the ruler keeps its own `ruler=true` call.
- **Overview.** A cached anti-aliased mesh built with `Path::fill`, keyed by (token, columns, duration, band rectangle, ppp).
- **Tests:**
  - `song_objects_culled_to_view`, including a slider that starts left of the view and still crosses it, and a spinner listed before a slider;
  - `volume_bars_culled_to_view_keep_edge_lines`.

### 3.4 Text (S4) [R-M1]
- **Combo numbers:** lay out once with `layout_no_wrap`, then paint 5 times with `Painter::galley_with_override_text_color` (`egui-0.37.0/src/painter.rs:541`) for the outline offsets and the fill.
- **No persistent galley cache,** unless the S1/S3 profile shows text above 10% of the frame. If one is ever added, it is flushed when the font atlas fill drops or ppp changes.
- **Test:** `combo_digits_layout_once`.

### 3.5 Repaint policy and waveform edges (S5) [R-M3, R-M4, R-m6, R-m7, R-m11]
- **A pure `repaint_policy(state) -> Delay`,** called from `finish_frame`:

| State | Repaint |
|---|---|
| Playing, recording, or meters live, focused | next frame, with a floor of ≥ 4 ms since the last frame (vsync paces it; the floor covers vsync forced off or an occluded window) |
| Same, unfocused (for example osu! in front) | 16 ms |
| Open stroke | next frame, 4 ms floor |
| MIDI listener connected, background jobs, osu! link | 16 ms (unchanged: live MIDI is polled on the UI thread) |
| Spectrum open | 16 ms |
| Document open, otherwise idle | 1 s |
| No document | none |

- **Preview:** its `request_repaint()` (`preview.rs:480`) is removed, because the policy already covers playback.
- **Spectrum:** the `ColorImage` is built only when there is new data or no texture yet, so the 92 kB clone per frame (`spectrum.rs:190`) is gone.
- **Waveform:** `column_range` merges edges through the smaller levels, keeping the order left edge → mips → right edge so colours stay exact.
- **Tests:**
  - `repaint_policy` case by case;
  - kittest checks on `output().viewport_output[ROOT].repaint_delay`:
    - spectrum open while stopped: ≥ 16 ms;
    - document open and idle, no text field focused: 1 s;
  - `midi_connected_keeps_16ms`;
  - `column_range_cost_is_logarithmic`.

### 3.6 GPU memory (S6) [R-M5, R-M6, R-m8]
- **Measure outside the app, numbers recorded in the PR:**
  - `Get-Process dawsu-native` (`PrivateMemorySize64`, `WorkingSet64`);
  - `Get-Counter '\GPU Process Memory(pid_<PID>*)\Dedicated Usage','\GPU Process Memory(pid_<PID>*)\Shared Usage'`;
  - each on the idle start screen and in an idle editor with a 5-minute map, before and after.

  This separates GPU memory from CPU memory.
- **Measure inside the app:** F12 shows the wgpu allocator report, allocated and capacity bytes (`device.generate_allocator_report()`, `wgpu-30.0.2/src/api/device.rs:630`). The device comes from `cc.wgpu_render_state`. It is sampled at most once a second, only while F12 is open. No new dependency.
- **Reduce:** `gpu_memory::wgpu_options()` starts from `NativeOptions::default().wgpu_options`, which keeps the `LOW_LATENCY` surface. Then:
  - `backends = Backends::from_env().unwrap_or(<decision 6.2>)`;
  - `power_preference = PowerPreference::from_env().unwrap_or(<decision 6.1>)`;
  - the `device_descriptor` closure is wrapped so it keeps the base limits (8192 texture size, GL downlevel) and only sets `memory_hints: MemoryHints::MemoryUsage` (8 MB / 4 MB blocks instead of 128 MB / 64 MB);
  - the thumbnail cap drops to 64 **only if** no more than 64 are ever visible at once.
- **Failure path:** if `run_native` returns `Err`, an `rfd` dialog says the GPU could not start and suggests `WGPU_BACKEND=gl`.
- **Test:** `wgpu_options_keep_low_latency_env_override_and_memory_usage`.

### 3.7 Phase 2 gate (S7)
P2-04 and P2-05 are both on `phase-2-ui`. Then:
1. full gate plus `cargo check --workspace --no-default-features`;
2. **catch-all independent `/ready-review` of `origin/main...phase-2-ui`**, with a READY comment on the integration PR;
3. owner OK, then merge to `main`;
4. P2-05 set to `passes: true`.

## 4. Tasks
Each slice: a branch stacked on the previous one → TDD at the seams (pure paint, policy and options functions; kittest shape and repaint checks) → full gate → commit.

GUI checks: one after S2–S5, one after S6.

| Slice | Content | Time |
|---|---|---|
| S1 | Benchmark + small shape guard; baseline | ~1 h |
| S2 | Move `paint_row_hits`; collapse; anti-aliased strokes | ~3 h |
| S3 | Song row (sorted spans), volume, grid, overview mesh | ~2–3 h |
| S4 | Combo numbers laid out once | ~30 min |
| S5 | Repaint policy, spectrum, preview, waveform edges | ~2 h |
| S6 | GPU memory: measure, reduce, failure dialog | ~2–3 h |
| S7 | Phase 2 gate + catch-all review | ~1 h + review |

**Every slice verifies with:** `cargo nextest run -p dawsu-native`, `cargo clippy --workspace --all-targets -- -D warnings`, `node tools/verify-handoff.mjs --auto`. S1 and S6 record before/after numbers.

### Manual GUI checklist
1. **Visual match:** fit the whole song, then zoom in all the way. **Expected:** hits look the same as before; at far zoom-out, crowded hits show as single diamonds.
2. **Playback:** play 30 s on a 144 Hz display. **Expected:** smooth, no stutter.
3. **Spectrum:** open it. **Expected:** it still animates.
4. **Memory:** press F12. **Expected:** the allocator numbers show, and idle memory is lower than the recorded baseline.
5. **Selection:** select hits at far zoom-out. **Expected:** collapsed diamonds show the outline.
6. **Unfocused playback:** play while unfocused, with osu! in front. **Expected:** dawsu runs at about 60 fps and osu! does not stutter.
7. **MIDI:** while stopped, with a MIDI pad connected, hit the pad. **Expected:** the sound plays immediately.
8. **Delete through a collapsed diamond:** at far zoom-out, click a collapsed diamond and press Delete. **Expected:** the remaining hits still draw.
9. **GL fallback:** start with `WGPU_BACKEND=gl`. **Expected:** the app still starts.

## 5. Risks and mitigations
| Risk | Mitigation |
|---|---|
| Collapse hides a hit the mapper needs | Hit-testing unchanged (nearest real hit); outline if any member is selected; GUI step 8 |
| Song objects vanish at the view edge | Spans sorted, cull widened by `max_span_ms`; edge test |
| Vsync forced off, or occluded window, causes an uncapped loop | 4 ms floor; 16 ms when unfocused |
| Live MIDI audition lag | MIDI connected keeps 16 ms |
| wgpu change adds latency, or breaks on old drivers | Start from the defaults (`LOW_LATENCY` kept), environment overrides kept, failure dialog names `WGPU_BACKEND=gl`; unit test on the builder |
| Jagged strokes or overview from raw meshes | `Path` tessellation with feathering |
| Benchmark noise | Median timings, not gated; the shape guard is the deterministic check |

## 6. Decisions (owner, 2026-12-04) and assumptions
**Settled:** 6.1 keep `HighPerformance`; 6.2 drop the GL fallback by default (`PRIMARY`); 6.3 one PR `phase-2-ui → main` after S7.

1. **GPU adapter.** Recommended: keep `HighPerformance` (smooth playback first); memory is cut through the hints and caches. Alternative: `LowPower`, which uses the integrated GPU on laptops: less memory and power, possibly lower FPS.
2. **GL fallback backend.** Recommended: drop it by default (`PRIMARY` = DX12/Vulkan). `WGPU_BACKEND=gl` still works as an override, and the failure dialog names it. Alternative: keep `PRIMARY | GL`.
3. **Phase 2 merge.** Recommended: one PR `phase-2-ui → main` after S7's catch-all review, which you merge.

**Assumptions:**
- The 440 MB figure is process private memory; S6 splits it into CPU and GPU parts.
- A 144 Hz display is available for the GUI check.
- Whether DX12 reports `Occluded` for a covered window is not verified; the 4 ms floor covers either case.
