# Sample Editor Redesign: VST3 FX Inserts, Channel Strip, Parametric EQ, Fades Tab, Bottom Waveform & Mixer `"e"` Button

**Date:** 2026-12-17
**Target release:** v2.2.0 beta (final feature before v2.2.0 screenshot/docs refresh)
**Status:** Approved & finalized after `/plan-review` (all C1–C3, M1–M4, m1–m2 mitigations folded in)

---

## 1. Goal and Non-Goals

### Goal
Upgrade `dawsu-native`'s floating Sample Editor into a Cubase-inspired channel-settings workflow and connect it directly to the Mixer:
1. **Left VST3 FX Inserts rack** inside the Sample Editor: load up to 8 independent VST3 effect plugins asynchronously, open their native editor GUIs, adjust wet/dry mix, bypass, reorder, remove, audition the processed sample, and **bake/export the VST3 FX chain** into all bounce targets (`Bounce & Replace lane`, `Bounce to new lane`, `Save WAV copy`).
2. **Channel Strip tab**: reorganize built-in tone/dynamics processors (Pitch & Stretch, Env Shaper / Transient Punch, Compressor with transfer curve + GR meter, Output & Limiter) into Cubase-style vertical colored module strips.
3. **Interactive Parametric EQ tab**: replace the basic 3-band EQ with a pure-Rust 4-band Parametric EQ (`1 LO`, `2 LMF`, `3 HMF`, `4 HI`) + independent `PRE` High-Pass / Low-Pass cut filters (12 / 24 dB/oct), rendered as an interactive frequency-response canvas with draggable band handles and per-band filter type, Gain, Freq, and Q controls.
4. **Dedicated Fades & Trim tab**: give Trim/Cleanup and Fades their own focused tab alongside `Channel Strip`, `Equalizer`, and `Layer B`.
5. **Bottom Waveform analyser**: move the waveform display from the top of the Sample Editor to the bottom (above the health/metrics strip and bounce bar) so it remains visible across all tabs.
6. **Mixer `"e"` button**: add an `"e"` (Edit Sample) button on every lane channel strip in the Mixer window that opens the Sample Editor directly for that lane.

### Non-Goals
- No syncing or auto-mutating of live Mixer FX inserts when editing/bouncing in the Sample Editor (Sample Editor inserts are independent per-edit inserts, avoiding double-processing on `Bounce & Replace lane`).
- No third-party EQ crate or C++ changes to `native/vst3-host/host.cpp` (reuses existing Protocol v4 `DVH4` `ShmChannel` audio-in/out FX hosting and extends `dawsu-sample-editor`'s pure-Rust RBJ biquad engine).
- No persistence of Sample Editor VST3 chains into `.osu` files or project files (Sample Editor sessions remain ephemeral non-destructive edit sessions until bounced).
- No real-time audio-thread routing of Sample Editor VST3 inserts during main timeline playback (auditioning plays the offline-rendered `edited_clip` through `audio.listen_from`, preserving the 60 Hz UI and RT audio guarantees).
- `Undo`/`Redo` track `SampleEditRecipe` only (not ephemeral VST3 rack mutations).

---

## 2. Current State

| Area | Files & Lines | Current Behaviour |
|---|---|---|
| Pure-Rust Sample Editor DSP | [`crates/dawsu-sample-editor/src/recipe.rs`](../../crates/dawsu-sample-editor/src/recipe.rs#L94-L141), [`cleanup.rs`](../../crates/dawsu-sample-editor/src/cleanup.rs#L56-L200), [`eq.rs`](../../crates/dawsu-sample-editor/src/eq.rs#L1-L125), [`dynamics.rs`](../../crates/dawsu-sample-editor/src/dynamics.rs#L1-L125) | Monolithic `render_sample_with_layer` running Trim -> Reverse -> Pitch/Stretch -> Layer B -> DC Remove -> HP/LP + fixed 3-band EQ -> Transient Shaper -> Compressor -> Fades -> Gain/Normalize -> Safety Limiter. |
| Sample Editor session state | [`crates/dawsu-application/src/sample_editor.rs`](../../crates/dawsu-application/src/sample_editor.rs#L44-L121), [`L548-L747`](../../crates/dawsu-application/src/sample_editor.rs#L548-L747) | Background `dawsu-sample-editor` render thread, coalesced rerenders, undo/redo, A/B toggle, audition via `audio.listen_from`, and synchronous `render_and_encode_current` for bounces. Already ~747 non-test LOC (hard cap is 800 in `crates/dawsu-application/tests/architecture.rs`). |
| Sample Editor UI | [`apps/native/src/sample_editor/mod.rs`](../../apps/native/src/sample_editor/mod.rs#L20-L137), [`L387-L458`](../../apps/native/src/sample_editor/mod.rs#L387-L458), [`controls.rs`](../../apps/native/src/sample_editor/controls.rs#L11-L121), [`tone_dynamics.rs`](../../apps/native/src/sample_editor/tone_dynamics.rs#L9-L186) | Waveform at top; 4 tabs (`Cleanup`, `Pitch & Tone`, `Dynamics`, `Layer B`); flat slider groups; no VST3 inserts; 3 `egui_kittest` unit tests in `mod.rs` assume default tab is `Cleanup`. |
| VST3 Effect Hosting | [`crates/dawsu-application/src/vst3.rs`](../../crates/dawsu-application/src/vst3.rs#L23-L58), [`async_jobs.rs`](../../crates/dawsu-application/src/async_jobs.rs#L294-L329), [`mixer_fx.rs`](../../crates/dawsu-application/src/mixer_fx.rs#L469-L650), [`crates/dawsu-audio-instruments/src/shm.rs`](../../crates/dawsu-audio-instruments/src/shm.rs#L53-L190) | Non-blocking `mixer_fx::spawn_effect_session` + `vst3.insert_loaded_session`, `take_shm`, `open_editor`, `close_editor`, `unload_plugin`. `ShmChannel::process_audio_block` supports stereo audio-in -> audio-out (`SHM_FLAG_HAS_AUDIO_IN`), `set_timeout_override_ms`, and `take_restart_flags`. |
| Mixer channel strips | [`apps/native/src/mixer.rs`](../../apps/native/src/mixer.rs#L224-L233), [`L414-L463`](../../apps/native/src/mixer.rs#L414-L463), [`apps/native/src/mixer/controls.rs`](../../apps/native/src/mixer/controls.rs#L213-L268) | Each lane strip has `M`, `S`, and `FX` buttons plus fader/meter/select plate, with no button to open the Sample Editor. |

---

## 3. Design

### Architecture & Signal Flow

```mermaid
flowchart LR
    subgraph UI["apps/native (60 Hz egui thread — strictly non-blocking)"]
        MX["Mixer Lane Strip\n[e] button"] -->|open_sample_editor_for_lane| APP
        SE_IN["Left: VST3 Inserts Rack\n(Add async, On/Off, GUI, Mix, Order, Refresh)"] --> APP
        SE_TAB["Center Tabs:\nChannel Strip | Equalizer | Fades & Trim | Layer B"] --> APP
        SE_WF["Bottom: Waveform + Metrics + Bounce Bar"] --> APP
    end

    subgraph APP["dawsu-application"]
        SES["sample_editor.rs (<=780 non-test LOC)\n(recipe, undo/redo, preview & bounce poll)"]
        SEV["sample_editor_vst.rs\n(async sidecar spawn, Vst3Manager lifecycle,\nSampleFxProcessor, offline chain + cancel flag)"]
        SES --- SEV
    end

    subgraph DSP["dawsu-sample-editor (pure Rust)"]
        PRE["render_pre_fx()\nTrim -> Reverse -> Pitch/Stretch -> Layer B\n-> DC -> Pre HP/LP + 4-Band Parametric EQ\n-> Transient -> Compressor -> Fades"]
        POST["finalize_post_fx()\nGain -> Normalize -> Safety Limiter\n-> Sanitize -> Metrics"]
    end

    subgraph VST["dawsu_vst3_host.exe (isolated sidecar per slot)"]
        SHM["ShmChannel offline chain (background thread)\nSilence settle/flush -> Latency comp\n-> up to +4s tail (-60 dB trim) -> Wet/Dry\n-> Abort slot on 1st timeout"]
    end

    SES -->|background thread + cancel flag| PRE
    PRE --> SHM
    SHM --> POST
    POST -->|RenderOutcome / BounceOutcome| SES
    SES -->|edited_clip| SE_WF
```

### Key Design Decisions (Settled with Owner & Hardened by `/plan-review`)

1. **Signal Chain Order (`render_pre_fx` -> VST3 Inserts -> `finalize_post_fx`)**:
   - **`render_pre_fx`**: `Sanitize -> Trim/Zero-cross -> Reverse -> Pitch/Stretch -> Layer B -> DC Remove -> Pre HP/LP (12/24 dB/oct) -> 4-Band Parametric EQ -> Transient Shaper -> Compressor -> Fade-In / Fade-Out`.
     - Keeping Fades at the **end** of `render_pre_fx` guarantees exact `0.0` endpoints after IIR EQ/Compressor, preserves bit-identical output with `render_sample_with_layer` when no VST3 FX are active, and still shapes the dry hit cleanly before VST3 reverb/delay tails.
   - **VST3 Inserts stage** (in `crates/dawsu-application/src/sample_editor_vst.rs`, skipped when zero non-bypassed live slots):
     - Upmixes mono to stereo so stereo VST3 effects preserve stereo width/tails.
     - Per active slot in order (checking `cancel_flag: Arc<AtomicBool>` between slots and blocks):
       1. **Silence settle/flush pass**: feed at least 2x512 zero-input frames (1024 frames, ~21 ms) so `handler.pending` flushes and parameter smoothers settle, continuing up to a hard cap of `2.0 s` until 2 consecutive blocks are below `-80 dBFS` (draining any residual reverb/delay tail from the previous render).
       2. Read `latency = (processor.latency_samples() as usize).min(sample_rate as usize * 2)` (2.0 s cap).
       3. Process `input_frames + latency` frames unconditionally in 512-frame blocks (`SHM_FLAG_HAS_AUDIO_IN`, `timeout_override_ms = Some(500)`, passing `ShmProcessContext` with `CTX_FLAG_PLAYING | CTX_FLAG_TEMPO_VALID | CTX_FLAG_TIME_SIG_VALID`, `tempo: 120.0`, and monotonically advancing `project_time_samples`), then feed zero-input tail blocks up to `MAX_TAIL_SECS = 4.0` s (stopping early after `0.25 s` of audio `< -60 dBFS`).
       4. **Abort-on-first-timeout/error**: on the first `!ok` from `process_audio_block`, immediately stop processing that slot (preventing `in_flight_seq` silent-block looping), record a per-slot error, and pass through that slot's dry input so subsequent slots and dry audio are preserved.
       5. Discard the first `latency` wet frames when aligning with dry audio, apply per-slot `wet_dry`, trim trailing silence below `-60 dBFS` with a 3 ms raised-cosine tail micro-fade (when tail was trimmed), and sanitize `NaN`/`Inf` -> `0.0`.
   - **`finalize_post_fx`**: sanitizes `recipe` internally -> `Gain dB -> Peak / TruePeak Normalize -> Safety True-Peak Limiter (-0.3 dBTP) -> Final NaN/Inf sanitize -> SampleMetrics`.

2. **Strictly Non-Blocking 60 Hz VST3 Lifecycle & Async Bounce**:
   - **Async plugin spawn (`sample_editor_add_vst3`)**: Spawns `dawsu_vst3_host.exe` on a background thread at `prepared_sample_rate = source_clip.sample_rate.min(MAX_OUTPUT_SAMPLE_RATE)` via `mixer_fx::spawn_effect_session`, tagged with `sample_editor.generation`. On `poll_sample_editor()`, attaches the loaded session via `vst3.insert_loaded_session` + `take_shm` (or calls `session.quit()` and discards if `generation` changed or the editor closed). Exposes `vst3_loading: bool` on `SampleEditorSnapshot`.
   - **No UI-thread `get_plugin_state` polling**: Trigger a fresh background re-render on:
     - Explicit `Refresh` button in the Inserts header;
     - Closing a plugin's native editor window (`sample_editor_toggle_vst3_editor` -> hide);
     - Lock-free `take_restart_flags() != 0` observed via `try_lock()` only when `!is_rendering() && !is_bouncing()`;
     - Clicking `Play` while any VST3 editor is open: split public `sample_editor_play_from(norm_pos)` (when `!ab_original && has_open_vst3_editor()`, sets `play_when_ready` and calls `schedule_sample_editor_render()`) from internal `play_sample_editor_clip_now(norm_pos)` (called by `poll_sample_editor()` when `play_when_ready` fires, avoiding an infinite re-render loop).
   - **Async bounce when VST3 slots are active**:
     - Add UI entry point `sample_editor_start_bounce(&mut self, target: SampleBounceTarget, allow_silent: bool) -> Result<(), String>` (`ReplaceLane | NewLane | SaveWav(PathBuf)`), keeping sync `sample_editor_bounce_*` for 0-VST3 callers/tests.
     - Move `pending_silent_bounce: Option<SampleBounceTarget>` into `SampleEditorState` / `SampleEditorSnapshot`.
     - Reject concurrent bounces while `bounce_rx.is_some()`; capture `doc_generation` (for both `ReplaceLane` and `NewLane`), `map_path`, and `expected_lane` at bounce start and re-validate `!is_busy() && !is_stroke_open()`, `doc_generation`, and lane lookup on commit in `poll_sample_editor()`.
     - Update `SampleEditorState::has_active_work()` (`has_active_background_jobs()`) to include `vst3_spawn_rx.is_some() || bounce_rx.is_some()`, include `is_bouncing()` in `Application::is_busy()`, and repaint `sample_editor/mod.rs` on `is_playing || rendering || vst3_loading || bouncing`.
     - When `schedule_sample_editor_render()` sets `pending_rerender = true`, signal `render_cancel.store(true, Ordering::Release)` and return a silent `RenderOutcome::Cancelled` variant (no error banner).
   - **Cached sidecar availability**: Cache `vst3_sidecar_available: bool` on `SampleEditorState` at `open_sample_editor_with_clip()` time (no 60 Hz `Path::is_file()` stat), and share `available_effects_from(&self.vst3)` with `mixer_fx.rs`.
   - **Clean teardown**: `close_sample_editor()` and `open_sample_editor_with_clip()` cancel any in-flight render/bounce and unload all Sample Editor VST3 sessions (`vst3.unload_plugin`).

3. **4-Band Parametric EQ + Independent `PRE` HP/LP Filters**:
   - `SampleEditRecipe` fields (with `#[serde(default)]` backwards compatibility):
     - `pre_hp_enabled: bool` (default `false`), `pre_hp_freq_hz: f32` (default `80.0`, `20.0..=2_000.0`), `pre_hp_slope: FilterSlope` (default `Slope12`)
     - `pre_lp_enabled: bool` (default `false`), `pre_lp_freq_hz: f32` (default `16_000.0`, `500.0..=20_000.0`), `pre_lp_slope: FilterSlope` (default `Slope12`)
     - `eq_enabled: bool` (default `true` — bypasses `eq_bands` only; `pre_hp_*` / `pre_lp_*` remain independent like Cubase's `PRE` section)
     - `eq_bands: [EqBand; 4]`, all default `enabled: true, gain_db: 0.0, q: 0.707`:
       - `1 LO`: `LowShelf`, `100.0 Hz`
       - `2 LMF`: `Peak`, `500.0 Hz`
       - `3 HMF`: `Peak`, `2_500.0 Hz`
       - `4 HI`: `HighShelf`, `8_000.0 Hz`
     - `EqBandKind`: `Peak | LowShelf | HighShelf | HighPass | LowPass | Notch`.
     - Sanitized bounds: `freq_hz: 20.0..=20_000.0`, `gain_db: -24.0..=24.0`, `q: 0.1..=16.0`.
   - **Numerical stability**: Use RBJ's Q-formulation `alpha = sin(w0) / (2.0 * q)` for all 6 kinds (unconditionally finite/NaN-free across the entire Q/gain domain), guard `hi = (sr * 0.45).max(20.0)` in `BiquadCoeffs`, and clamp `mag_sq.max(1e-12)` in `evaluate_eq_response_db` so `Notch` never produces `-inf`. `Slope24` cascades two 2nd-order Butterworth stages (Linkwitz-Riley 24 dB/oct, `-6 dB` at `fc`).
   - **Exact curve parity & bypass**: `evaluate_eq_response_db(recipe, sample_rate, freqs_hz)` evaluates the exact same `BiquadCoeffs` chain. Exact zero-op bypass when `!eq_enabled`, band disabled, or Peak/LowShelf/HighShelf with `|gain_db| <= 0.05`.

4. **`is_dirty`, `A/B`, and `Reset` Semantics**:
   - `is_dirty = !recipe.is_default() || layer_b_clip.is_some() || !vst3_slots.is_empty()` so `A/B: Original / Edited` works for VST3-only edits.
   - `sample_editor_reset()` cancels pending `vst3_spawn_rx`/render, unloads all Sample Editor VST3 slots, clears Layer B and `pending_silent_bounce`, resets `recipe` (pushing undo if non-default), bumps `revision`, and schedules a re-render even when `recipe` was already default.

5. **Sample Editor Window Layout**:
   - Default `[980.0, 660.0]`, min `[780.0, 540.0]`.
   - **Top bar**: Target label, `Play`/`Stop`, `Loop`, `A/B: Original/Edited`, `Undo`, `Redo`, `Reset`.
   - **Middle split**:
     - **Left sidebar (~215 px)**: **Inserts** rack (up to 8 VST3 slots, filterable `+ Add VST3 FX` menu reusing `crate::list_filter`, per-slot power toggle, name, `e` open-editor button, wet/dry drag, up/down reorder, `x` remove, `Refresh` button, loading spinner / sidecar-unavailable notice).
     - **Center tabs**: `Channel Strip` (default) | `Equalizer` | `Fades & Trim` | `Layer B`:
       - **Channel Strip**: 4 Cubase-style vertical colored module cards: *Pitch & Stretch* (teal), *Env Shaper* (green), *Compressor* (blue, with mini transfer curve + GR meter), *Output & Limiter* (red/orange).
       - **Equalizer**: Interactive log-frequency canvas (20 Hz..20 kHz, -24..+24 dB) with gridlines, composite response curve, filled area, 4 draggable numbered handles (`1`..`4`) + mouse-wheel Q adjustment; below: `PRE` HP/LP strip + 4 band cards + `Flat` reset.
       - **Fades & Trim**: Two cards (*Trim & Cleanup* and *Fades*).
       - **Layer B**: Existing `layer_ui::show`.
   - **Bottom section**: **Waveform Analyser** (with `-`/`100%`/`+` zoom controls on its header bar), **Health & Metrics strip**, error/silent-confirm banners, and **Bounce bar** (disabled while `snap.bouncing`).

6. **Mixer `"e"` Button**:
   - Add `Application::sample_editor_target_lane(&self) -> Option<&SampleIdentity>` for O(1) cyan highlight without cloning `SampleEditorSnapshot` at 60 Hz.
   - Add `StripAsk::EditSample` in `apps/native/src/mixer.rs`; on click call `app.open_sample_editor_for_lane(row.scene_row)` and report any error via `app.set_error(Some(err))`.
   - Lane strips only (never Song/Hitsounds/Master), rendered even if `fx` is `None`, with cyan highlight matching `sample_editor_target_lane()` across `row.members` via `app.document()`:
     - Normal (`!compact`): split Row 2 into `FX` + 4 px gap + `e` (~27 px).
     - Shallow (`shallow`, `size.x ≈ 120`): 4 buttons (`M`, `S`, `FX`, `e`) on the button row.
     - Narrow compact (`compact && !shallow`, `size.x ≈ 80`): keep `M`/`S`/`FX` on the top row and place a 20 px `e` button on the right edge of `plate` (shrinking `strip-select` rect so hit targets never overlap, retaining >= 24 pt vertical hit target).

---

## 4. Tasks

### Task 1: Pure-Rust 4-Band Parametric EQ + Pre HP/LP & Split Pre/Post-FX Pipeline (`dawsu-sample-editor`)
- **Files**: `crates/dawsu-sample-editor/src/recipe.rs`, `eq.rs`, `cleanup.rs`, `lib.rs`.
- **Acceptance Criteria**:
  - All 6 band filter kinds + 12/24 dB/oct `PRE` HP/LP attenuate/boost expected sine frequencies and match `evaluate_eq_response_db` within ±0.5 dB.
  - Extreme Q/gain (`q = 0.1` / `16.0`, `gain_db = ±24.0`, `freq_hz = 20` / `20_000`) remain finite (zero `NaN`/`Inf`).
  - Default recipe is an exact zero-op bypass for EQ.
  - `render_pre_fx` -> `finalize_post_fx` is bit-identical to `render_sample_with_layer`, and EQ + Compressor + Fades keeps exact `0.0` first/last samples.
- **Verification**: `cargo test -p dawsu-sample-editor --locked`

### Task 2: Sample Editor VST3 FX Insert Hosting & Async Offline Bounce (`dawsu-application`)
- **Files**: Create `crates/dawsu-application/src/sample_editor_vst.rs`; minimally update `crates/dawsu-application/src/lib.rs`, `sample_editor.rs` (keeping `sample_editor.rs` <= 780 non-test LOC), and `mixer_fx.rs` (shared `available_effects_from` helper).
- **Acceptance Criteria**:
  - Trait seam `SampleFxProcessor` allows full deterministic unit tests without a real VST3 binary.
  - Unit tests verify: async add/load + stale-spawn discard on close/reopen; silence settle/flush draining prior reverb bleed before frame 0; latency alignment; tail capture up to 4 s + `-60 dB` trim; abort-on-first-timeout falling back to dry input + per-slot error; cancellation stopping mid-chain; `is_dirty` + `Reset` with VST3 slots; async bounce (`ReplaceLane`, `NewLane`, `SaveWav`) including FX output; `sample_editor_target_lane()`.
  - `crates/dawsu-application/tests/architecture.rs` passes.
- **Verification**: `cargo test -p dawsu-application sample_editor --locked && cargo test -p dawsu-application --test architecture --locked`

### Task 3: Redesigned Sample Editor UI (`apps/native/src/sample_editor/`)
- **Files**: Create `inserts.rs`, `channel_strip.rs`, `eq_ui.rs`, `fades_trim.rs`; update `mod.rs` (including its 3 existing `egui_kittest` tests); remove superseded `tone_dynamics.rs` and `controls.rs`.
- **Acceptance Criteria**:
  - Left VST3 Inserts rack, 4 center tabs (`Channel Strip`, `Equalizer`, `Fades & Trim`, `Layer B`), and bottom Waveform analyser render cleanly without clipping.
  - Dragging EQ handles updates freq/gain with single coalesced undo; scroll wheel on hovered handle adjusts Q; `PRE` HP/LP and band controls update the curve immediately.
  - Keyboard shortcuts (`Space`, `Ctrl+Z`, `Ctrl+Shift+Z`, `Escape`) work; every file <= 600 non-test LOC.
  - Existing smoke tests (`sample_editor_d1.rs`, `sample_editor_d2_d3.rs`, `mod.rs` tests) updated and passing, plus new `egui_kittest` tests for Channel Strip, Equalizer, Fades & Trim, Inserts rack, and bottom Waveform.
- **Verification**: `cargo test -p dawsu-native --lib --locked sample_editor`

### Task 4: Mixer `"e"` Button (`apps/native/src/mixer/`)
- **Files**: `apps/native/src/mixer.rs`, `apps/native/src/mixer/controls.rs`, `apps/native/src/smoke_tests/mixer_volume_fx_menu.rs`.
- **Acceptance Criteria**:
  - Every lane strip shows `"e"` in normal, shallow, and narrow-compact layouts without overlapping `FX` or `Select lane`; clicking `"e"` opens the Sample Editor for that lane and highlights `"e"` in cyan.
  - Song, Hitsounds, and Master strips do not show `"e"`.
  - Errors route to `app.set_error(Some(err))`.
- **Verification**: `cargo test -p dawsu-native --lib --locked mixer`

### Task 5: Full Verification Gate & Pre-Merge Review
- Run `node tools/verify-handoff.mjs --auto` (Clippy `-D warnings`, `cargo test --workspace --locked`, `cargo build -p dawsu-native --locked`).
- Run `/ready-review` in a fresh reviewer subagent on the final diff.
- Manual live checklist on a copied map in built `dawsu-native` with at least two real VST3 effects (an EQ/compressor and a reverb/delay with latency).

---

## 5. Risks and Mitigations

| Risk | Mitigation |
|---|---|
| Slow/crashing VST3 plugin blocks UI or render thread | Async off-thread spawn + background render/bounce with `timeout_override_ms = Some(500)`, abort-on-first-timeout per slot falling back to dry audio, and per-render `Arc<AtomicBool>` cancel flag. |
| Stale reverb/delay tail bleeds into frame 0 on re-render | Silence flush/settle pass (min 1024 frames, up to 2 s until 2 consecutive blocks `< -80 dBFS`) before frame 0. |
| Plugin knob changes in native GUI not reflected on Play/Bounce | Auto re-render on `Refresh`, editor close, `take_restart_flags() != 0`, and clicking `Play` while any editor is open; bounce always runs fresh through the live chain. |
| Sample-rate mismatch triggering `WM_RECONFIG_AUDIO` silence | Spawn Sample Editor VST3 sidecars at `source_clip.sample_rate.min(MAX_OUTPUT_SAMPLE_RATE)`. |
| Orphaned sidecars on close/reopen/fast-cancel | Tag async spawns with `generation`, discard + `session.quit()` if stale, and unload all slots in `close_sample_editor()` / `open_sample_editor_with_clip()`. |
| 800-LOC architecture gate failure | Put all VST3 hosting in `sample_editor_vst.rs` and split UI into 4 focused submodules under `apps/native/src/sample_editor/`. |

---

## 6. Open Assumptions

- Third-party VST3 plugins vary in how accurately they report `getLatencySamples()` and how quickly internal delay lines drain; live manual testing with real VST3 effects in built `dawsu-native` remains required before v2.2.0 release.
- `dawsu_vst3_host.exe` may be absent in headless/CI environments; the Inserts rack gracefully shows a sidecar-unavailable notice while all built-in DSP/EQ/Channel Strip/Fades features work identically.
- Document switching while Sample Editor is open retains current behavior (allowing standalone/cross-map editing while blocking `ReplaceLane` via `doc_generation`); `close_sample_editor()` + `ProcessTransport::drop` guarantee teardown.
