# **dawsu-rs Polish Manifesto & Master Engineering Roadmap (Claude Code Edition)**

> **Status (2026-12-05): historical input, not the live plan.** Release targets are superseded by v2.0.0 ([docs/plans/2026-12-04-v2-scope.md](../plans/2026-12-04-v2-scope.md)). Drum Detection and Node Graph (WF-02, `dawsu-graph*`) are permanently removed (osu! RC). Phases 0-2 are mostly built. The live plan is `now.md` and `backlog.md` in the design vault.

**Target Codebase:** dawsu-rs (Native Rust \+ egui / eframe / winit desktop workspace)  
**Baseline Release:** v1.6.0-alpha.1 \-\> Target Polished Releases: v1.6.0-alpha.2 \-\> v1.6.0-beta.1 \-\> v1.6.0-beta.2 \-\> v1.7.0  
**Date:** December 3, 2026  
Synthesized From: osu\! Community & Hitsounding Deep Research (Dec 2026), dawsu-rs Codebase Audit (Dec 3, 2026), Alpha UI/UX Critique & Onboarding Walkthrough, Native Rust \+ egui Bugfix & Feature Spec (FIX-01..11, FEAT-01..05), Cubase Pro 16 MIDI/Drum Editor Invariants, Velocity-Tiered VST3 Drum Bounce Spec, Mapset-as-Tracks Overview & Difficulty Automation Engineering Spec, and dawsu-feature-workbench Slices A-O.

# **1\. Product Manifesto & Non-Negotiable Engineering Invariants**

## **The Core Product Thesis**

dawsu\! already surpasses every osu\! hitsounding tool on producer depth—live VST3 instrument/FX hosting (e.g., Kontakt 7), Mixer \+ Master Limiter, fast Ogg Vorbis drumkit bouncing, and a unified Song \+ objects timeline are already running in alpha. However, osu\! hitsounders decide whether to trust a tool within their **first five minutes**, based on four non-negotiables:

1. **0 ms Audio-Visual Sync & 60/144 FPS Responsiveness:** At OD 9-10, a player's perfect 300 hit window is \+/-20 to \+/-26 ms (+/-13.3 ms with Double Time), and osu\! Ranking Criteria cap hitsound peak delay at 5 ms. Any playback drift, seek desync, or canvas lag breaks trust instantly.  
2. **One Unmistakable Multi-Diff Workflow (Killing the 18K Mania Hack):** Mappers leave osu\!'s native editor because multi-diff hitsounding across a spread is tedious and error-prone. dawsu\! must act as a single source of truth stored outside the .osu spread, with transparent per-diff coverage, A/B auditioning, and minimal green-line compilation.  
3. **Ranking Criteria & Skin-Fallback Safety:** Competitive players routinely toggle "Ignore beatmap hitsounds," BNs face 90-day evaluations with removal risk, and osu\!'s 2026 Ranking Criteria explicitly prohibit generative/automated tooling for hit objects, timing, and hitsounds. Every default and export path must protect rankability and skin-fallback sanity.  
4. **Stable \<-\> Lazer Round-Trip Reliability:** With osu\!lazer at 50%-60% concurrent player share yet still breaking hitsounding workflows (resetting Soft green lines to Normal on export, destructive sample bugs, ephemeral external-edit folders breaking Mapping Tools), clean Stable \+ Lazer parity is dawsu\!'s highest-leverage competitive wedge.

## **Architecture & Stack Ground Truth**

* **Frontend is 100% Native Rust \+ egui (eframe / winit) in apps/native.** Zero Svelte, Tauri, HTML, or CSS exists in the active app. Where older design specs refer to `dawsu-ui`, map that responsibility to `apps/native`.  
* **Modular Crate Boundaries (ADR 0024):**  
  * `apps/native` — Immediate-mode egui presentation, canvas renderers, pointer FSMs, texture caches, native windowing.  
  * `crates/dawsu-application` — Project orchestration, undo/redo transactions, active diff selection, pre-apply snapshots, bookmarks, save/export coordination.  
  * `crates/dawsu-hitsounding` — Domain rules, cross-diff hit matching, copy planning, volume envelopes, conflict resolution, Ranking Criteria diagnostics.  
  * `crates/dawsu-keysounding` — Piano roll domain, MIDI alignment, polyphony/overlap trimming, keysound export.  
  * `crates/dawsu-audio` — Lock-free real-time DSP, sample-accurate scheduling, single-diff auditioning, device streaming.  
  * `crates/dawsu-audio-instruments` — VST3 / SF2 / SFZ hosting, SHM audio, MIDI event scheduling, offline drum bouncing.  
  * `crates/dawsu-osu-format` — Byte-faithful .osu AST parser/serializer (v3-v14 & v128), minimal green-line rasterization.  
  * `crates/dawsu-graph` / `crates/dawsu-graph-audio` / `crates/dawsu-graph-stems` — Stem separation listening aid and unified offline detection recipes.  
  * `crates/dawsu-songs` / `crates/dawsu-media-pool` / `crates/dawsu-export` / `crates/dawsu-updater` — Songs indexing, sample library, export packaging, SemVer self-updates.

## **Ten Non-Negotiable Engineering Invariants (Never Violate)**

1. **Zero Mutexes on the Audio Thread:** Real-time playback communicates playhead frame (`AtomicU64`) and peak meters (`AtomicU32` bit-cast f32) lock-free. Never lock an audio `Mutex` inside `App::update()`.  
2. **Single Monotonic Sample Clock:** Song playback and hitsound/VST3 triggers lock strictly to the audio device callback sample counter—never `Instant::now()`. Hardware buffer latency is compensated for visual playhead display only.  
3. **Byte-Identical Untouched .osu Lines:** Saving or exporting must never reformat, reorder, or corrupt untouched lines, breaks, comments, line endings, or BOMs.  
4. **5% Slider-End & Spinner-End Mute Immunity:** Bulk volume edits, group automation, and multi-diff copies must never accidentally overwrite or delete intentional 5% silent slider/spinner ends unless explicitly requested.  
5. **Skin-Fallback & Canonical Naming Safety:** Default skin sounds stay dry and untouched; processed FX prints strictly target custom mapset samples; canonical VST3 drum exports map to legal osu\! sample slots (`drum-hitnormal`, `soft-hitclap`, `normal-hitclap`).  
6. **2026 Ranking Criteria AI-Policy Boundary:** Stem separation (`+ Stem`, `T` flip) is framed and spotlighted as a 100% RC-safe human listening aid. Any automated onset-to-hitsound detection MUST live in one consolidated place behind an explicit unranked/reference warning.  
7. **Paranoid Non-Destructive Safety:** Auto-backup modified .osu files outside the mapset directory before every write, maintain full undo history, run pre-commit read-back verification, and never delete sample files without dry-run auditioning \+ Backup Trash.  
8. **Zero Idle CPU Spin:** Call `ctx.request_repaint()` only while playing, dragging, animating meters, or immediately after async loads/mode switches.  
9. **Plain osu\! Vocabulary in UI & Docs:** Use concrete osu\! mapper language (lanes, diffs, green lines, samplesets, buttons, panels, tabs). Avoid corporate marketing hype and frontend design-system jargon ("pill", "chip", "popover", "modal").  
10. **Green Main & Tested Boundaries:** Every PR/slice must pass `cargo test --workspace`, `cargo check --workspace --no-default-features`, and `cargo clippy --workspace --all-targets -- -D warnings`.

# **2\. Optimal Execution Order & Release Roadmap**

Do **not** build big new features (especially Mapset-as-Tracks Overview or deep mixer buses) until the core engine, responsiveness, UX clutter, and workflow consolidation are rock-solid. Every phase below unlocks the next with minimum rework and maximum user-trust ROI.

| Phase | Target Milestone | Focus & Strategic Purpose | Parallelizable Workstreams |
| :---- | :---- | :---- | :---- |
| **Phase 0** | Pre-Flight Gate | Green CI on main, dev opt-level, path/updater/license hygiene, doc sync | All HYG tasks independent |
| **Phase 1** | v1.6.0-alpha.2 (Part A) | **Clear Trust-Killers:** 0 ms audio sync, 60/144 fps egui pass, Keysounds VST3 playback \+ tests, initial draw fix, VST3 window Z-order, mixer clipping | Track A: Audio/VST3 (FIX-01, FIX-02, FIX-10, FIX-12); Track B: egui Renderer (FIX-11, FIX-03) |
| **Phase 2** | v1.6.0-alpha.2 (Part B) | **Timeline Feel & First-5-Minutes UX:** Remaining \#205 fixes, Split-Zone Cycle Region, workspace declutter, protruding bottom mode tabs, Start Screen/Preferences/Tour fixes | Track A: Timeline Interaction (FIX-04..09, FEAT-01); Track B: Shell/UX Polish (UX-01, UX-02) |
| **Phase 3** | v1.6.0-beta.1 | **Workflow Consolidation, 2026 RC Safety & Lazer Wedge:** Unify 4 multi-diff entry points, gate AI detection per 2026 RC, live RC/MV validator \+ conflict auto-fix, cleanup/backup timeline, Stable \<-\> Lazer parity | Track A: Multi-diff & Copy Review (WF-01, RC-02); Track B: RC Guardrails & AI Gate (WF-02, RC-01); Track C: Lazer Oracle & Round-Trip (LAZER-01) |
| **Phase 4** | v1.6.0-beta.2 | **Power Differentiators:** Multi-lane editing, Velocity-Tiered VST3 Drum Bounce \+ Co-Occurrence Index Packer, Cubase-grade MIDI/Drum FSM \+ .drm \+ non-destructive quantize \+ CC lanes, Sample Kits & Live Take Recording | Track A: Multi-Lane & Kits (FEAT-02, PRO-01); Track B: VST3 Drum Bounce (FEAT-03); Track C: Cubase MIDI/Drum Core (FEAT-05) |
| **Phase 5** | v1.7.0-rc.1 | **Flagship Showcase:** Mapset-as-Tracks Overview & Continuous Difficulty Volume Automation System (Dual-Zone Project Window \+ Lower Zone) | Built cleanly on top of Phase 1 LOD/textures, Phase 2 protruding tabs/playhead cluster, Phase 3 unified multi-diff model |
| **Phase 6** | v1.7.0 / Post-1.7 | **Producer Depth & Ecosystem:** ADR 0050 multi-out VST3 returns & FX sends, Magnetic MIDI Alignment, Pitch Vision, macOS/Linux builds, Client Link live reload, ASIO | Independent modules after 1.7 stabilization |

# **3\. Phase 0 — Pre-Flight Hygiene, Green `main` & Repo Truth**

Complete Phase 0 before starting any feature branch so Claude Code always operates against a clean, fast, accurate baseline.

## **HYG-01 — Unblock Failing CI on `main` (Commit `754e6a2`)**

* **Scope:** Full workspace build, feature flags, clippy, and oracle scripts.  
* **Actions:**  
  1. Run and fix all failures across:  
     * `cargo test --workspace`  
     * `cargo check --workspace --no-default-features` (verifies clean compilation without `bundle-osu-defaults`)  
     * `cargo clippy --workspace --all-targets -- -D warnings`  
     * `node --test tools/verify-handoff.test.mjs tools/mv-oracle/oracle.test.mjs`  
* **Acceptance:** Zero warnings, 100% green CI on `main`.

## **HYG-02 — Fast Dev-Profile Dependencies**

* **Scope:** Root `Cargo.toml`.  
* **Actions:** Add `[profile.dev.package."*"] opt-level = 2` (and `opt-level = 3` for `egui`, `epaint`, `eframe`, `wgpu`, audio DSP/decoding crates) so debug builds run near-release framerates during interactive testing.  
* **Acceptance:** Local `cargo run` launches and scrolls smoothly without false-positive debug lag.

## **HYG-03 — Eliminate Exposed Windows `\\?\` Path Leaks**

* **Scope:** `crates/`, `apps/native/`.  
* **Actions:** Run `rg -n "canonicalize" crates/ apps/` and route all user-facing display strings (Start Screen Recent list, Preferences \-\> This map, Preferences \-\> Folders, dialogs) through a `display_path()` helper that strips `\\?\` / `\\?\UNC\` prefixes (e.g., via `dunce::simplified` or a small pure-Rust helper).  
* **Acceptance:** Zero `\\?\` prefixes appear anywhere in UI labels, tooltips, or preferences inputs.

## **HYG-04 — Fix SemVer Prerelease Ordering & Updater Sanity**

* **Scope:** `crates/dawsu-updater/src/release.rs`, `tools/bump-version.ps1`, `tools/semver-pe.ps1`, `installer/dawsu.iss`.  
* **Problem:** Alpha testing showed `v1.5.0-alpha.1` reporting `You are up to date (latest: v1.4.0-alpha.1)`.  
* **Actions:** Verify GitHub Releases prerelease parsing, SemVer comparison (handling `alpha.1` \< `alpha.2` \< `beta.1` \< `rc.1` \< release), and Windows PE version mapping. Add unit tests covering prerelease upgrade and downgrade cases.  
* **Acceptance:** Updater accurately identifies newer prereleases and never displays an older tag as "latest."

## **HYG-05 — Licensing, Notices & Security Audit**

* **Scope:** `THIRD-PARTY-NOTICES.md`, `assets/osu-defaults-cc-by-nc/`, `native/vst3-host/`.  
* **Actions:** Run `cargo audit` and `cargo deny check licenses advisories bans` (if installed). Verify `THIRD-PARTY-NOTICES.md` includes every crate added since `fff5c18`, explicitly covers Steinberg VST3 SDK license terms for `native/vst3-host`, and confirms osu\! default samples remain cleanly isolated under CC BY-NC 4.0.  
* **Acceptance:** Clean GPL-3.0 \+ CC BY-NC \+ Steinberg VST3 compliance check.

## **HYG-06 — Reconcile Repo Docs & Clean Stale Branches**

* **Scope:** `docs/`, `docs/wiki/`, `docs/plans/`, `rust/MAP.md`, `rust/LOOK.md`, `rust/TESTS.md`, `rust/HANDOFF.md`.  
* **Actions:**  
  1. Remove duplicate root docs (`docs/FAQ.md`, stub `docs/FIRST-PROJECT.md`, `docs/DESIGN.md`) or strictly redirect to `docs/wiki/` as single source of truth.  
  2. Update `rust/MAP.md`, `rust/LOOK.md`, `rust/TESTS.md`, and `rust/HANDOFF.md` to reflect `dawsu-songs`, `dawsu-media-pool`, async hitsound-only export, and `apps/native` (replace stale `dawsu-ui`, `Dawsu.`, `tauri`, `svelte` references).  
  3. Archive completed plan docs in `docs/plans/` (`2026-11-30-native-editor-thread.md`, `2026-12-02-cubase-volume-smart-controls.md`) so agents do not re-implement finished work.  
  4. Audit and prune merged remote branches (`git branch -r --merged origin/main`).  
* **Acceptance:** `rg -n "tauri|svelte|Dawsu\.|dawsu-ui" docs/ rust/ tools/ crates/ apps/` returns only intentional historical changelog entries.

# **4\. Phase 1 — Core Audio, Sync, Playback & Canvas Responsiveness (`v1.6.0-alpha.2` Part A)**

These six defects are instant trust-killers. Fix them before touching UI polish or new features.

## **FIX-01 — 0 ms Audio Sync & Playback Latency Parity**

* **Target Crates:** `crates/dawsu-audio`, `apps/native`.  
* **Spec:**  
  * Drive song playback, hitsound one-shots, and VST3 instrument triggers strictly from a single monotonic `AtomicU64` sample frame counter incremented inside the audio output callback—never `Instant::now()`.  
  * Keep song audio and hitsound mixing at exact 0 ms relative offset in the audio buffer.  
  * Subtract hardware audio output latency strictly for visual playhead rendering (never shifting sample triggers relative to the song).  
  * Match osu\!'s exact MP3 encoder-delay / priming stripping so beatmap red lines and hit circles align to 0 ms across both osu\!stable and osu\!lazer without manual per-map offset hacks.  
* **Acceptance:** Seeking, looping, and playing a 5-minute MP3/OGG map shows 0 ms audible drift between song transients and snapped hitsounds, matching osu\! playback within \<1 ms.

## **FIX-11 — Playback & egui Rendering Responsiveness Pass**

* **Target Crates:** `apps/native`, `crates/dawsu-audio`.  
* **Why It Lags:** Immediate-mode `epaint` tessellates every `Shape` on the CPU every frame; emitting thousands of `Shape::ConvexPolygon` / `Shape::LineSegment` / `painter.text()` calls or locking an audio `Mutex` in `App::update()` tanks FPS.  
* **Spec:**  
  * **Binary-Search Viewport Culling:** Store lane hits sorted by timestamp; iterate strictly over `hits[start_idx..end_idx]` using `partition_point`.  
  * **Batched `egui::Mesh` Rendering:** Push visible hit diamonds/note quads (4 vertices, 2 triangles per hit) into a reused `egui::Mesh` instead of allocating thousands of individual `Shape` items.  
  * **Waveform LOD Mipmaps:** Precompute min/max peak buckets at powers of 2 (64, 256, 1024, 4096 samples/bin) on song load. Draw only the LOD level matching `samples_per_pixel`, capped to `<= timeline_rect.width() * 2` bars/vertices (or bake visible tiles to an `egui::TextureHandle`).  
  * **Cache `Arc<Galley>` Text:** Stop calling `painter.text()` inside hot render loops for lane titles, beat numbers, and drum labels; cache laid-out `Arc<Galley>` objects and invalidate only on font/text change.  
  * **Lock-Free Telemetry:** Read playhead (`AtomicU64`) and mixer peak levels (`AtomicU32` bit-cast f32) atomically in `App::update()`.  
* **Acceptance:** Sustained 60-144 FPS playback, zooming, and scrolling on a 5-minute, 15+ lane dense map with zero frame drops and \~0% CPU when paused/idle.

## **FIX-02 — Keysounds VST3 Playback, Same-Pitch Retrigger Safety & Instruments Test Suite**

* **Target Crates:** `crates/dawsu-audio-instruments`, `crates/dawsu-application` (`keysound_session.rs`), `crates/dawsu-audio`.  
* **Spec:**  
  * Trace and fix keysound track MIDI scheduling into the VST3 `IEventList` and ensure the plugin's stereo output sums cleanly into the active mixer graph.  
  * Enforce a minimal **Note Length Adjustment** gap (1-2 ms) whenever consecutive notes share `(channel, pitch)` so Note-Off strictly precedes Note-On (preventing silent dropped notes in VST3 instruments).  
  * Flush `CC 123` (All Notes Off) and `CC 64 = 0` (Sustain Off) on transport stop, seek, and loop wrap.  
  * **Hardening Requirement:** Add integration tests and `tests/architecture.rs` to `crates/dawsu-audio-instruments` (currently 207 KB of VST3/SF2/SFZ/SHM code with zero integration tests). Cover MIDI event ordering, same-pitch gap insertion, CC 123/64 panic flushes, and SHM ring-buffer bounds.  
* **Acceptance:** Loading a VST3 instrument in Keysounds mode plays back reliably during transport playback, auditioning, and rapid same-pitch repeats; `cargo test -p dawsu-audio-instruments` runs deterministic integration tests.

## **FIX-03 — Hitsound Mode Initial Object Draw**

* **Target Crates:** `apps/native`, `crates/dawsu-application`.  
* **Spec:**  
  * Rebuild/derive hitsound lane buffers immediately inside the mode-switch handler (and lazily on frame 1 whenever `hitsound_cache_dirty` is set).  
  * Guard timeline viewport math against zero-width initial `Rect`s (`rect.width() <= 1.0`), initializing `view_start_ms..view_end_ms` deterministically from beatmap duration on the first valid layout pass.  
  * Call `ctx.request_repaint()` immediately on mode transitions and async map load completion.  
* **Acceptance:** Opening a map or switching into Hitsounds mode renders all lanes, waveform, and hit diamonds on frame 1 with zero blank-canvas stalls.

## **FIX-10 — Floating VST3 Window Focus Management**

* **Target Crates:** `apps/native`, `native/vst3-host/host.cpp`, `crates/dawsu-audio-instruments`.  
* **Spec:**  
  * Parent native VST3 plugin editor windows to the main `eframe`/`winit` window (`GWLP_HWNDPARENT` on Win32; child window on macOS) instead of global `WS_EX_TOPMOST`.  
  * Handle `egui::Event::WindowFocused(false)` / Win32 `WM_ACTIVATEAPP` so alt-tabbing to osu\! (or any other app) cleanly lowers all floating VST3 windows—without hiding them when focus moves between the main dawsu\! window and a VST3 child HWND.  
  * Expose an opt-in **Keep plugin windows always on top** toggle in Preferences (default `false`).  
* **Acceptance:** Alt-tabbing from dawsu\! to osu\! to playtest brings osu\! cleanly in front of Kontakt 7 and all open VST3 editor windows.

## **FIX-12 — Mixer Master Output Clipping & Keysounds Inspector State Leak**

* **Target Crates:** `crates/dawsu-audio`, `apps/native`.  
* **Spec:**  
  * Audit Master Limiter ceiling and Mixer output strip headroom so playing song \+ stacked hitsounds does not clip the Master output by default (matching the Master Limiter target ceiling).  
  * Isolate Inspector panel state per workspace mode (`Hitsounds`, `Drums`, `Keysounds`) so switching out of Keysounds never leaks stale instrument/track controls or selection readouts into Hitsounds mode.  
* **Acceptance:** Master strip stays cleanly limited without red clipping at default volumes; switching modes transitions Inspector state cleanly with zero leaked widgets.

# **5\. Phase 2 — Timeline Ergonomics, Feel & First-5-Minutes UX (`v1.6.0-alpha.2` Part B)**

Finish every remaining Issue \#205 feel fix and eliminate the first-launch visual crowding flagged in the UI critique.

## **FIX-04 — Playhead Snapping & 3-State Follow-Playhead FSM**

* **Target Crate:** `apps/native`.  
* **Spec:**  
  * **Playhead Snapping:** Clicking or dragging in the lower ruler snaps `playhead_ms` to the active beat-snap divisor whenever `snap_enabled && !ui.input(|i| i.modifiers.command)`.  
  * **3-State `FollowMode` Enum:**  
    * `Off` — Playback tick **never** writes to `viewport.scroll_ms`, even when the playhead exits `[view_start_ms, view_end_ms]` (eliminates snap-back bug).  
    * `Active(PageScroll | StationaryCursor)` — Scrolls viewport during playback.  
    * `Suspended` — Entered automatically on any pointer press inside `timeline_rect` while playing (`ui.input(|i| i.pointer.any_pressed()) && timeline_rect.contains(pos)`). Tint Follow button amber to indicate suspended state; return to `Active` on transport stop or manual re-click.  
* **Acceptance:** Turning Follow off never yanks the viewport; clicking to edit during playback suspends follow cleanly without fighting the mouse.

## **FIX-05 — Horizontal Scroll Distance, Wheel Gating & Zoom-Out Cap**

* **Target Crate:** `apps/native`.  
* **Spec:**  
  * Map `Shift + vertical wheel` and native trackpad horizontal scroll (`delta.x`) to horizontal panning, respecting an **Invert horizontal scroll** setting.  
  * Scale pan distance proportionally to the visible time window: `delta_ms = -(effective_delta_px / timeline_rect.width()) * visible_ms * scroll_gain`, tuned so one notched wheel detent pans \~15%-20% of viewport width at any zoom level.  
  * Support middle-mouse drag panning (`PointerButton::Middle`) with `CursorIcon::Grabbing`.  
  * Gate/consume wheel input over `timeline_rect` before child widgets so scrolling never accidentally mutates hovered `DragValue`s or sliders.  
  * Cap horizontal zoom-out at song end so the timeline cannot zoom endlessly into empty space.  
* **Acceptance:** Horizontal scrolling feels brisk and uniform at both whole-song zoom and 1/16 roll zoom; zoom-out stops cleanly at song bounds.

## **FIX-06 — Drumstick Cursor Replacement**

* **Target Crate:** `apps/native`.  
* **Spec:** Eliminate the double arrow+drumstick visual bug. Implement **Option A (Preferred):** build a `winit::window::CustomCursor` from an RGBA drumstick sprite at startup with hotspot pinned to the stick tip (scaled for `pixels_per_point`) and activate via `window.set_cursor(...)` while hovering `timeline_rect` in Drumstick/Draw mode. If platform constraints require fallback (**Option B**), set `ctx.set_cursor_icon(egui::CursorIcon::None)` and paint the sprite on `LayerId::new(Order::Tooltip, Id::new("drumstick_cursor"))` with tip at `hover_pos`. Remove any secondary badge overlay.  
* **Acceptance:** Exactly one crisp drumstick pointer appears over the timeline with pixel-accurate tip alignment.

## **FIX-07 — Zoomed-In Diamond Scaling & Fast-Roll Readability**

* **Target Crate:** `apps/native`.  
* **Spec:**  
  * Decouple diamond size from beat width: `base_r = (row_height * 0.34).clamp(5.5, 11.0)` in logical points.  
  * On dense 1/8 and 1/16 rolls where same-lane neighbor spacing `neighbor_dx < base_r * 2.0 + 2.0`, compress horizontal half-width `rx = (neighbor_dx * 0.42).max(3.0)` while keeping vertical `ry = base_r` and crisp stroke contrast.  
  * Maintain a minimum `10.0 x 10.0` pt `Rect::from_center_size` pointer hitbox, breaking ties by closest X distance.  
* **Acceptance:** Dense 240 BPM 1/16 streams remain visually distinct and effortless to click at every zoom level.

## **FIX-08 — Bookmarks Display & Navigation**

* **Target Crates:** `crates/dawsu-application` (`bookmarks.rs` already exists), `apps/native`.  
* **Spec:**  
  * Verify `[Editor] Bookmarks:` parses into sorted `Vec<i64>` (ms) and round-trips cleanly on save.  
  * Binary-search visible bookmarks (`partition_point`), render pin/flag markers inside `ruler_rect`, and draw subtle full-height vertical guide lines behind hit diamonds in `timeline_rect`.  
  * Wire clickable ruler pins, Next/Previous Bookmark shortcuts, and sync with the Bookmarks panel.  
* **Acceptance:** Every bookmark in a loaded `.osu` file appears at its exact millisecond timestamp on the ruler and grid and stays synced after save.

## **FIX-09 — Transport Bar Mathematical Centering**

* **Target Crate:** `apps/native`.  
* **Spec:** Replace flat `ui.horizontal(...)` in `TopBottomPanel::top` with a 3-anchor layout using `ui.allocate_new_ui(UiBuilder::new().max_rect(...))`:  
  * **Center cell:** Locked strictly to `bar_rect.center().x` (transport controls, timecode, BPM/meter).  
  * **Left cell:** `bar_rect.min` to `center_rect.left() - 8.0` with `.truncate()` on map/diff labels.  
  * **Right cell:** `Layout::right_to_left(Align::Center)` from `center_rect.right() + 8.0` to `bar_rect.max`.  
* **Acceptance:** Transport controls stay mathematically centered regardless of mapset title length or window width.

## **FEAT-01 — Split-Zone Ruler & Cycle Region (Looping)**

* **Target Crates:** `apps/native`, `crates/dawsu-audio`, `crates/dawsu-audio-instruments`.  
* **Spec:**  
  * Split `ruler_rect` vertically into two `Sense::click_and_drag()` bands:  
    * **Upper band (Cycle / Locators):** Drag creates `[loop_start_ms, loop_end_ms]` (snapped unless Ctrl/Cmd held); Ctrl/Cmd-click sets Left Locator; Alt/Opt-click sets Right Locator; dragging interior slides the loop; clicking the bar toggles `cycle_enabled`; `P` sets locators to current selection; inverted locators (Right \< Left) skip the range during Cycle playback.  
    * **Lower band (Playhead & Zoom):** Click/drag locates playhead (snapped); vertical drag zooms horizontally (`Zoom while Locating in Ruler`).  
  * Paint shaded active/inactive cycle bar in the upper ruler and subtle translucent cycle bounds across `timeline_rect`.  
  * Perform sample-accurate wrap inside the audio callback (`loop_end_frame -> loop_start_frame`) with VST3 Note-Off (`CC 123` / active notes) flushing across the wrap.  
* **Acceptance:** Looping a 1-bar chorus fill wraps seamlessly with zero audio glitch, zero stuck VST3 notes, and intuitive Cubase-style ruler ergonomics.

## **UX-01 — Workspace Declutter, Contextual Inspector & Protruding Bottom Mode Tabs**

* **Target Crate:** `apps/native`.  
* **Problem:** Default 1080p launch stacks 9 horizontal bars around the lanes, leaving only \~50%-55% width and 6 lanes of height for actual hitsounding.  
* **Spec:**  
  1. **Default Panels on First Launch:** Default **Right Zone closed** (opens automatically when clicking Media/History/Bookmarks/Difficulty toggles) so the timeline owns \>75% of screen width immediately.  
  2. **Contextual Left Inspector:** Collapse **Selection** details and **Batch Volume & Scale** when `selection.is_empty()`, reclaiming \~200 px of vertical dead space; expand automatically when \>=1 hit is selected. Give **Map Preview** generous height (or allow docking it in the Right Zone).  
  3. **Toggleable Mixer Pitch/Spectrum Analyzer:** Make the pitch/spectrum analyzer collapsible/off by default in Hitsounds mode so lane faders and Master FX have room to breathe.  
  4. **Fold Stacked Bars & Protruding Bottom Mode Tabs:**  
     * Fold Zoom controls into the Diff/Base bar (or right edge of the ruler).  
     * Relocate the 3 workspace mode buttons (**Hitsounds**, **Drums**, **Keysounds**) from the top toolbar to **protruding upward console tabs** anchored on the bottom dock (`Rounding { nw: 6.0, ne: 6.0, sw: 0.0, se: 0.0 }`, active tab matching the bottom panel fill with no bottom border and clear icons).  
     * Use the freed top-toolbar space next to Transport for a unified **Playhead Behavior Cluster**: 3-State Follow toggle (Off / Follow / amber Suspended), Scroll Mode dropdown (Continuous / Page Scroll), Return on Stop toggle, and Playhead Snapping Divisor (`J`).  
* **Acceptance:** At 1920x1032 default launch, \>=75% width and \>=9-10 lanes are immediately visible; zero dead panels compete for attention.

## **UX-02 — Start Screen, Preferences & Onboarding Polish**

* **Target Crates:** `apps/native`, `crates/dawsu-songs`, `docs/screenshots/`.  
* **Spec:**  
  * Fix Start Screen Songs filter collisions and deduplicate Recent mapset entries.  
  * Consolidate duplicated **Songs folder** and **Hitsound library** settings (currently duplicated across Preferences \-\> General and Preferences \-\> Folders with conflicting button labels) into one canonical **Folders** tab.  
  * Clarify **Song offset (ms)** scoping between App \-\> Audio output (global) and This map (per-map), explicitly showing the effective combined/overridden offset in milliseconds.  
  * Fix the **Quick Start tour** so every highlight points to the real current panel, tab, and button name (zero broken callouts).  
  * Refresh all 6 `docs/screenshots/*.png` once Phase 2 lands so README/wiki match the real build.  
* **Acceptance:** A brand-new mapper can complete the Quick Start tour from Start Screen \-\> First Save \-\> Export with zero broken pointers or duplicated settings.

# **6\. Phase 3 — Workflow Consolidation, 2026 RC Compliance & Stable \<-\> Lazer Parity (`v1.6.0-beta.1`)**

This phase turns `dawsu-rs` from an impressive alpha into the **most trustworthy ranked-mapping hitsound tool in osu\!**.

## **WF-01 — Consolidate the 4 Multi-Diff Entry Points into ONE Unmistakable Flow**

* **Target Crates:** `crates/dawsu-hitsounding` (`copy.rs`), `crates/dawsu-application` (`export.rs`, `base_layer.rs`), `apps/native`.  
* **Problem:** Currently, multi-diff hitsounding is split across 4 competing surfaces (`Difficulty -> Generate/New/Copy/Merge`, `Timeline -> Base/Capture/Base Studio`, and top-right `Export...`) with mismatched toggle labels (`Timing tolerance (ms)` vs `Match within`, `Keep target hits at 5%` vs `Mute un-hit slider ends`) and a confusing Export screen showing a red `0 matched / 1767 unmatched` bar right next to a green `Read-back check passed`.  
* **Spec:**  
  1. **Single Canonical Mental Model:** Author hitsounds in one master source (stored in dawsu\!'s project/base state outside the `.osu` spread so a `[Hitsounds]` diff is never accidentally uploaded to BSS, while still supporting importing/editing legacy `[Hitsounds]` diffs cleanly) \-\> inspect per-diff overrides/coverage \-\> push to playable diffs via **Export...**. Fold standalone `Copy...` into the unified Export/Apply flow (or keep as a clearly secondary menu utility sharing identical terminology and engine options).  
  2. **Copy Review Transparency (Workbench Slices A-C):**  
     * **Slice A (Explain Outcome):** Expose exact match distance, outcome, winning source moment, and reason (`matched`, `missed outside tolerance`, `missing sample`, `suppressed by override`) directly from `dawsu-hitsounding::copy`.  
     * **Slice B (Review in Context):** List questionable/unmatched rows first (e.g., "Why did the chorus clap disappear on Easy?"), allow keyboard jump to the exact timestamp, and loop source vs. planned target over the same downbeat with a clear label showing which diff is sounding.  
     * **Slice C (Write Transparency & Honest Status):** Never show a green "Read-back check passed" badge when 0 objects matched—replace with a clear warning explaining why no moments matched (e.g., exporting a playable diff into an empty `[Hitsounds]` diff or mismatched target selection). Show one exact write summary listing every `.osu` and `.wav`/`.ogg` write from planner through confirmation and recovery.  
  3. **Explicit Slider-Part Model & 5% Mute Immunity:** Distinguish slider head, body/slide, ticks, reverses, and tail cleanly; support `Overwrite only defined` vs `Replace all`; preserve 5% muted slider/spinner ends by default across all copies and volume transforms; write explicit slider-end samplesets rather than ambiguous `Auto`.  
  4. **Automatic Minimal Green-Line Compilation:** Compile per-hit volumes and ramps into the mathematically fewest inherited timing points on save/export, never stacking two timing points on the same millisecond timestamp (zero barcoding, eliminating separate Map Cleaner passes).  
* **Acceptance:** Copying a 5-diff spread shows exact per-diff match/miss explanations, lets the user A/B loop Easy vs Master before writing, preserves every 5% slider-end mute, and writes zero redundant green lines.

## **WF-02 — 2026 Ranking Criteria AI-Policy Compliance & Drum Detection Consolidation**

* **Target Crates:** `crates/dawsu-application` (`drum_detect.rs`, `drum_classify.rs`), `crates/dawsu-graph-audio`, `crates/dawsu-graph-stems`, `apps/native`.  
* **Context:** osu\!'s 2026 Ranking Criteria explicitly prohibit generative or automated tooling for hit objects, timing, and hitsounds—everything ranked must come from direct human input. If BNs or NAT view dawsu\! as an "auto-hitsounder," ranked mappers will avoid the tool.  
* **Spec:**  
  1. **Spotlight `+ Stem` (`T` flip) as a Pure Human Listening Aid:** Keep local drum-stem isolation front-and-center in the `Song · objects` row, explicitly framed as an audition aid so human mappers can hear buried percussion clearly before placing hits by hand (100% RC-safe).  
  2. **Consolidate Dual Drum-Detection Pipelines:** Retire the duplicated `Detect drum hits` UI/pipeline (`drum_detect.rs` / `drum_classify.rs`) into the cleaner, more transparent **Node Graph \-\> Simple Flow** (`dawsu-graph-audio`), deleting dead duplication once parity is confirmed.  
  3. **Quarantine Automated Hit Placement:** Display a clear, prominent rankability notice inside the Node Graph / auto-detection panel: *"Unranked / Practice / Reference only — osu\! Ranking Criteria require ranked hitsounds to be placed by direct human input without automated generation."* Never auto-apply detected hits without explicit user confirmation.  
* **Acceptance:** Only one consolidated drum-detection screen exists, clearly marked for unranked/reference use, while `+ Stem` remains one click away as an RC-safe listening aid.

## **RC-01 — Live Inline Ranking Criteria Guardrails & 1-Click Conflict Resolver**

* **Target Crates:** `crates/dawsu-hitsounding`, `apps/native`, `tools/mv-oracle`.  
* **Spec:**  
  1. **Live Pre-Modding Diagnostics Panel / Badge:** Run fast background checks in `dawsu-hitsounding` while editing—catching Mapset Verifier issues *before* BN modding:  
     * Sample peak delay \> 5 ms, sample duration \< 25 ms, banned MP3 hitsounds, stereo channel imbalance.  
     * 0-byte files, non-44-byte silence files (verify standard 44-byte `blank.wav`), unused `.wav`/`.ogg` samples.  
     * Active gameplay objects \<= 20% volume (flag \<= 10% severe / \<= 20% warning while excluding intentional 5% slider/spinner ends).  
     * Long unhitsounded stretches, leftover `[Hitsounds]` diff in the mapset folder, `.osz` upload size budget gauge (5 MB \+ 10 MB/min, with conservative 10 MB drumkit target).  
     * Mode-aware checks: osu\!mania duplicate hitsounds within the same chord; osu\!taiko finisher beat-snap limits per difficulty (Kantan 1/2, Futsuu 1/3, Muzukashii 1/4+, Oni 1/6+).  
  2. **1-Click Conflict Resolver & "Red Line of Doom" Warnings:** Flag mixed sample sets/indices on a single hitobject (e.g., Normal Clap \+ Soft Whistle on one timestamp), wire `F8` to jump directly to the next conflict, and provide 1-click Auto-Fix (such as moving colliding additions to a Storyboard sample or resolving via index packing).  
  3. **"Verify with MV" Integration:** Add a one-click action to trigger a running local Mapset Verifier instance via `POST localhost:5005/beatmap/runChecks` (with graceful offline hint if MV isn't running).  
* **Acceptance:** Intentional test fixtures containing \>5 ms delayed samples, 15% volume circles, MP3 hitsounds, single-index conflicts, and leftover `[Hitsounds]` diffs are flagged live with jump-to-timestamp and Auto-Fix where applicable.

## **RC-02 — Unused Files Dry-Run Cleanup, Backup Snapshot Timeline & Panic Recovery**

* **Target Crates:** `crates/dawsu-application` (`app_save_io.rs`), `apps/native`.  
* **Spec:**  
  * **Unused Samples Review (Dry Run):** List unreferenced `.wav`/`.ogg` files (correctly respecting slider reverses/custom indices so active `sliderslide` files are never falsely flagged), allow clicking to audition each file, and move selected files to **Backup Trash** (never permanently deleting without confirmation).  
  * **Backup & Revert Timeline:** Auto-snapshot before every Export/Apply, keep a pinned **Initial Mapset Import (Original)** restore point, and snapshot current state automatically before any restore.  
  * **Panic Recovery:** Write crash/autosave recovery state to a `recovery/` directory *outside* the osu\! mapset folder and surface a one-click restore banner on the Start Screen after any unexpected exit.  
* **Acceptance:** Every destructive operation is 100% reversible in one click; mapset folders never accumulate orphaned backup/recovery junk.

## **LAZER-01 — Rock-Solid osu\!lazer `Edit externally` & Stable \<-\> Lazer Round-Trip Parity**

* **Target Crates:** `crates/dawsu-osu-format`, `crates/dawsu-application` (`osu_link.rs`, `osu_watch.rs`), `tools/lazer-oracle`.  
* **Spec:**  
  1. **Update `tools/lazer-oracle`:** Bump `osu.Game` NuGet packages from `2026.1026.0` to the latest late-2026 release (`2026.12xx`), regenerate oracle snapshots, and verify zero regressions across all synthetic & owner test cases (v3, v7, v14, v128, BOM, CRLF/LF, taiko, catch, mania, sliders).  
  2. **Round-Trip Fidelity:** Guarantee exported `.osu` files preserve `Soft` and `Drum` green lines cleanly across both osu\!stable and osu\!lazer (never regressing to `Normal`), explicitly emit addition banks when objects carry custom filenames (avoiding lazer's `normal`\-bank custom-filename trap), and never rely on Windows memory reading to function.  
  3. **Ephemeral External-Edit Folder Resilience:** Detect osu\!lazer's temporary `Edit externally` directories gracefully—store sample references relative to the active mapset/library rather than absolute temp paths that break when lazer closes the edit session, and remind/sync cleanly on Save.  
* **Acceptance:** A beatmap opened via osu\!lazer `Edit externally`, hitsounded in dawsu\!, saved back into lazer, and exported to stable plays with 100% identical samplesets, custom indices, and volumes in both clients.

# **7\. Phase 4 — Differentiating Power Workflows (`v1.6.0-beta.2`)**

Once `beta.1` is fast, clean, RC-safe, and trusted, ship the deep DAW differentiators that make mappers never go back to Mapping Tools.

## **FEAT-02 — Multi-Select Lanes, Multi-Lane Editing & Drag-and-Drop Sample Ergonomics**

* **Target Crates:** `apps/native`, `crates/dawsu-editor-composer`, `crates/dawsu-application`.  
* **Spec:**  
  * **Multi-Lane Selection:** Click \= single; Ctrl/Cmd-click \= toggle; Shift-click \= contiguous range. Mute, Solo, Volume, Pan, Sampleset/Addition change, Delete, and drag-reorder act on all selected lanes as one undoable command.  
  * **Cross-Lane Hit Editing:** Marquee (Object Selection) and Range Selection span multiple lanes while preserving relative offsets (`Ctrl/Cmd` locks horizontal/vertical axis). Switching from Range Selection to Object Selection **preserves all encompassed hits selected**.  
  * **Cubase Info Line Math:** When multiple hits are selected, highlight the first hit's values in accent color. Standard edits apply a **relative delta** across all selected hits; holding `Ctrl/Cmd` on commit applies the exact **absolute value** to all selected hits.  
  * **Lane & Folder Polish:** Sample-set folder headers (`Normal`, `Soft`, `Drum`) with mixed-state M/S indicators and drag reordering; drag custom `.wav`/`.ogg` files straight from the Media drawer or OS file explorer onto the timeline; live folder watcher so samples dropped into the mapset folder appear automatically.  
* **Acceptance:** Selecting 4 drum lanes and dragging, muting, or relative-scaling volumes across a 4-bar fill executes smoothly as one undoable action.

## **FEAT-03 — Velocity-Tiered VST3 Drum Rendering & Canonical osu\! Auto-Naming**

* **Target Crates:** `crates/dawsu-audio-instruments`, `crates/dawsu-application` (`bounce_plan.rs`), `crates/dawsu-hitsounding`, `apps/native`.  
* **Problem:** Replaces messy `-v67.ogg` custom storyboard filenames with clean, skin-fallback-safe, BN-rankable osu\! sample slots.  
* **Default Routing Table (User-Overridable in Drum Map / Bounce Modal):**

| Kit Piece / Condition | Default osu\! Sample Slot | Velocity Tier & Index Behavior |
| :---- | :---- | :---- |
| **Kick** (primary / loudest tier) | `drum-hitnormal` | Lower velocity clusters \-\> `drum-hitnormal2`, `drum-hitnormal3`, ... |
| **Snare (vel \>= 95\)** | `normal-hitclap` | Accented/hard snares stay isolated at index 1 (zero soft index inflation) |
| **Snare (50 \<= vel \<= 94\)** | `soft-hitclap` | Lower velocity clusters \-\> `soft-hitclap2`, `soft-hitclap3`, ... |
| **Snare (vel \< 50\)** | **Ghost Notes lane** (auto-routed) | Isolated lane with its own slot/index for trivial batch-mute or lowdiff exclusion |
| **Other pieces** (Hats, Toms, Cymbals, Perc) | Configurable defaults | Sequential index incrementing per velocity cluster |

* **Four Mandatory Technical Edge Cases:**  
  1. **Humanized Velocity Clustering:** Cluster velocities per piece via configurable tolerance (default \+/-6) and/or max layers cap (default 3-4) so humanized MIDI (118, 120, 121, 117\) does not explode the 10 MB `.osz` budget.  
  2. **Baked Loudness \+ Trim:** Preserve rendered loudness relative to the primary tier so osu\! triggers tiers at uniform volume without green-line jitter; expose per-tier audition \+ gain trim sliders in the Bounce modal (`egui_extras::TableBuilder`).  
  3. **osu\! Single-Index Co-Occurrence Packer:** Because `.osu` `hitSample` carries only one index shared across `hitnormal` and additions, build a co-occurrence matrix of simultaneous `(normal_sample, addition_sample)` timestamps and assign indices (1, 2, 3...) so frequently paired kick+snare tiers share an index. Fall back to storyboard samples (or flag a 1-click Auto-Fix conflict) strictly for unavoidable residual collisions.  
  4. **Ghost Notes Lane UX:** Route snares \< 50 to Ghost Notes on MIDI import, recording, and bounce. During live vertical velocity drags across 50, paint an inline `-> Ghost Notes` badge and commit the lane migration strictly on `pointer.any_released()` (never teleporting notes out from under the cursor mid-drag), with a per-note pin option.  
* **Acceptance:** Bouncing a humanized Kontakt 7 drum track emits clean `drum-hitnormal[2,3]`, `normal-hitclap`, `soft-hitclap[2,3]`, and Ghost Notes lanes, stays under the 10 MB `.osz` gauge, resolves paired kick+snare indices cleanly, and plays back identically after closing the VST3 host.

## **FEAT-05 — Cubase-Grade MIDI & Drum Editor Core Mechanics**

* **Target Crates:** `apps/native`, `crates/dawsu-keysounding`, `crates/dawsu-editor-composer`.  
* **Spec:**  
  1. **Pointer FSM & Drag Delay:** Explicit interaction FSM tracking `(press_pos, press_time)` requiring `> 5.0 pt` travel (or `drag_delay_ms`) before promoting a click to a drag so selecting hits never micro-shifts them.  
     * **Drumstick Mode:** Click empty \= insert; click hit \= delete; drag right \= snapped grid repeat paint/erase; vertical drag while holding \= velocity/volume; `Alt/Opt` in Object Selection temporarily invokes Drumstick/Draw.  
     * **Keysound Piano-Roll Mode:** Horizontal drag on insert \= length; `Alt/Opt + up/down` \= pitch; `Shift + left/right` \= time; `Ctrl/Cmd` \= temporary Snap bypass / axis lock.  
     * **Show Note Length Toggle:** Switches drum diamonds into duration boxes for gated/sustained VST3 hits.  
  2. **3-Stage Drum Map & `.drm` Interop:** 128-entry `DrumMap` (`input_note -> canonical_lane_id -> output_note`, plus display name, `per_lane_snap`, `default_osu_slot`, lane order) with Cubase `.drm` XML import/export and **Create Drum Map from Instrument**. Keep lane Mute/Solo strictly per-project/track (avoiding Cubase's shared-map mute hazard).  
  3. **Non-Destructive Quantization:** Store `(raw_tick, raw_len)` alongside `(quantized_tick, quantized_len)`. Support `Reset Quantize` (invalidated on manual drag), `Freeze Quantize`, iterative `Soft Quantize`, straight-grid `Swing`, `Safe Range`, and `Catch Range`.  
  4. **Self-Explanatory Overlap & Polyphony Tools:** Ditch Cubase's confusing mono/poly wording in favor of **Trim Same-Pitch Overlaps**, **Force Monophonic (Trim All Overlaps)**, **Restrict Polyphony (N voices)** (pairs directly with osu\!'s 8-voice cutoff), and **Delete Doubles**.  
  5. **Zero-Duration CC Lanes (Keysound Mode):** Store `(tick, value, Step | Ramp | Bezier, tension)`, force Step recording on Sustain (CC 64\) / Bank Select / Channel Mode CCs, pre-sample Ramp/Bezier curves off the audio thread, paint the 9-handle **Controller Event Editor** bounding box via `egui::Painter`, and implement **Auto Select Controllers with Extended Note Context** so trailing sustain-off (CC 64\) events move with phrases.  
* **Acceptance:** Clicking notes never drifts timestamps; `.drm` files import cleanly into named drum lanes; non-destructive quantize resets cleanly; moving a sustained piano phrase carries its CC 64 release automatically.

## **PRO-01 — Linked Sample Kits (`.dawsuset`), Shortcut Presets & Live Take Recording**

* **Target Crates:** `crates/dawsu-media-pool`, `crates/dawsu-application`, `apps/native`.  
* **Spec:**  
  * **Linked Sound Sets & Reusable Genre Kits:** Save/load named sample kits with canonical slot mappings (e.g., "J-Rock Kit", "Tech DnB Kit") and keep placed sound sets linked via `.dawsuset`.  
  * **Shortcut Presets & Auto-Generated `F1` Reference:** Searchable Key Commands editor (`All / Assigned / Customized / Unassigned`), built-in **dawsu\!** and **osu\!stable** presets, `.dawsukeys` import/export, and auto-generated `F1` mouse \+ keyboard reference.  
  * **Live Play & Take Recording (3.1.4 Parity):** Trigger lanes live from computer keyboard or MIDI pads (key-mapping strip below lanes) with 1-bar count-in recording that captures a temporary take you can replay, preview-quantize, accept, or discard.  
* **Acceptance:** A mapper can swap an entire mapset's sample palette by loading a saved `.dawsuset` kit, or tap a 4-bar fill live on pads, preview-quantize it, and commit in one click.

# **8\. Phase 5 — Headline Flagship: Mapset-as-Tracks Overview & Difficulty Automation (`v1.7.0-rc.1`)**

Build this flagship feature *only after* Phases 1-4 are locked so it inherits 0 ms sync, LOD waveforms, texture caching, protruding bottom tabs, and the unified multi-diff engine cleanly.

## **FEAT-04 — Mapset-as-Tracks Overview (Project Window \+ Lower Zone Diff Editor)**

* **Target Crates:** `apps/native` (rendering/UI), `crates/dawsu-application` (state/undo/snapshots), `crates/dawsu-hitsounding` (diagnostics/reconciliation), `crates/dawsu-audio` (exclusive single-diff playback), `crates/dawsu-osu-format` (quantized green-line rasterization).  
* **Core Dual-Zone Layout:**  
  * **Upper Zone (Mapset-as-Tracks Overview):** Collapsible, resizable panel showing every difficulty in the mapset aligned on one shared timeline.  
    * **Pinned Master Track:** Framed with amber/gold left-border branding, subtle gold-tinted fill, and crown badge. Hosts global LOD song waveform, red lines, BPM/meter markers, bookmarks, kiai intervals, and downward red arrows (`▼`) wherever master hitsounds are missing in child diffs.  
    * **Child Difficulty Tracks:** Sorted beneath Master in descending Star Rating (SR) order, styled with official osu\! SR colors: Easy (`0.00-1.99*` `#4290FB`/`#4FC0FF`), Normal (`2.00-2.69*` `#4FFD70`/`#58E268`), Hard (`2.70-3.99*` `#F6C15C`/`#FFA53D`), Insane (`4.00-5.29*` `#E84D74`/`#EB5388`), Expert (`5.30-6.49*` `#7943F2`/`#8B57F8`), Master+ (`6.50*+` `#1A1A1A` with violet rim).  
    * **Compact Track Headers:** SR badge, difficulty name \+ mapper subtitle, Solo Listen (`S`), `Import Master HS` trigger, Automation fold toggle (`Vol`), and Diagnostic Health badge (`✓` clean or amber discrepancy count).  
    * **Strict Read-Only Interaction Guard:** Direct hitobject placement is prohibited on the Overview. Clicking a track or bookmark/kiai-sliced section region opens that diff and scrolls the Lower Zone editor to that section; double-clicking sets the Cycle Region to that section.  
    * **Velocity Heat Diamonds (Offscreen Texture Cache):** Rasterize each diff's miniaturized hit diamonds into a per-diff `2048 x 24` RGBA `egui::TextureHandle` colored by volume heat (Quiet 20-40%: `#38BDF8` Cyan; Nominal 50-70%: `#FBBF24` Amber; Accented 80-100%: `#EF4444` Red). Invalidate strictly on that diff's dirty flag so drawing 8 diffs costs only 8 textured quad calls (\<0.2 ms/frame).  
  * **Lower Zone (Active Diff Editor):** Full multi-lane hitsound, drum, or keysound editor.  
    * Support **Link Overview & Editor** toggle (syncs playhead \+ horizontal zoom; auto-disables on independent Lower Zone loop) and **Keep Editor Contents** pin toggle (lets you solo/inspect other diffs in the Upper Zone without replacing the Lower Zone diff).  
* **Continuous Volume Automation & Group Editing (`G`):**  
  * Unfolding `Vol` on any diff track reveals a continuous volume envelope (0%-100%, linear or adjustable Bezier curve tension).  
  * **Group Editing Toggle (`G`):** Edits propagate across all diffs in either **Absolute Mode** (clamps identical curve) or **Relative Mode** (proportional dB deltas preserving Easy vs Expert dynamic offsets).  
  * **Export Rasterization:** `dawsu-osu-format` evaluates curves at beat/onset intervals and prunes plateaus/steady runs into minimal inherited green lines while preserving 5% slider-end mutes.  
* **Cross-Difficulty Integrity Diagnostics & Reconciliation:**  
  * Background analyzer in `dawsu-hitsounding` marks **Orphaned Hits** (yellow hollow diamonds `◇`), **Missing Hits** (faint vertical red grid lines \+ downward Master arrows `▼`), and **Clean Status** (`✓`).  
  * Clicking `Import Master HS` opens a non-destructive reconciliation preview (*Copy Missing Hits*, *Prune Orphaned Sounds*, *Apply Global Blend*) with automatic pre-apply snapshot.  
* **Exclusive Single-Diff Audition Policy (Audio State Machine):**  
  1. Never sum multiple diffs simultaneously.  
  2. `Soloed(DifficultyId)` overrides all when a track's `S` toggle is engaged.  
  3. Otherwise `MasterExclusive` if a dedicated Master/Hitsounds diff exists.  
  4. Otherwise `HighestStarRating` (falling back to highest object count while SR computes asynchronously).  
* **Reference Core Types:**

```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DifficultyId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditionTarget {
    MasterExclusive,
    Soloed(DifficultyId),
    HighestStarRating,
}

pub struct MapsetOverviewState {
    pub master_diff_id: Option<DifficultyId>,
    pub child_tracks: Vec<DiffTrackSummary>,
    pub group_editing_enabled: bool,
    pub group_edit_mode: GroupEditMode, // Absolute | Relative
    pub audition_target: AuditionTarget,
    pub link_views: bool,
    pub keep_editor_contents: bool,
    pub dirty_diff_cache: HashMap<DifficultyId, bool>,
}
```

* **Acceptance:** Opening a 6-diff mapset renders all diffs aligned under the Master LOD waveform at 144 FPS (\<0.2 ms overview draw cost), enforces exclusive single-diff audio playback, syncs Group Volume Automation cleanly into minimal `.osu` green lines, and reconciles missing hits non-destructively.

# **9\. Phase 6 — Producer Studio Depth, Cross-Platform & Monolith Watchlist (Post-1.7)**

Defer these items until Phases 0-5 are complete and battle-tested by real osu\! mappers:

* **Producer Mixer & VST3 Routing (ADR 0050):** Multi-output VST3 drum returns (isolating kick, snare, overheads), group buses, pre/post-fader FX sends, level-matched dry/wet A/B auditioning, and explicit processed sample rendering (strictly limited to custom mapset samples so skin defaults stay dry).  
* **Advanced Keysounding & MIDI:** Magnetic MIDI Alignment side panel, full `.dawsuks` parity, osu\!mania storyboard-overflow copier (`Magic Copy` parity), Pitch Vision Heatmap, nested stem splitting, Smart Kit builder.  
* **Cross-Platform & Ecosystem:** Native macOS & Linux release builds (closing the platform gap against Mapping Tools 2.x and MapWizard), `osu! Client Link` live-reloading external osu\! saves without wiping unsaved HS edits, extra color themes, Windows ASIO output (pending Steinberg license), osu\! beatmap search.  
* **Opportunistic Monolith Decomposition Watchlist:** Do **not** perform a big-bang rewrite. Instead, split these oversized files cleanly *only when a Phase 1-5 task touches them*:  
  * `crates/dawsu-application/src/app_save_io.rs` (148.1 KB) \-\> split backup/snapshot/recovery during `RC-02`.  
  * `crates/dawsu-application/src/keysound_session.rs` (147.5 KB) \-\> split MIDI scheduling & VST3 glue during `FIX-02`.  
  * `crates/dawsu-audio/src/lib.rs` (146.6 KB) \-\> extract clock/transport & audition policy during `FIX-01` / `FEAT-04`.  
  * `crates/dawsu-application/src/export.rs` (133.9 KB) \-\> push pure export planning into `dawsu-export` during `WF-01`.  
  * `crates/dawsu-application/src/drum_detect.rs` \+ `drum_classify.rs` (103.4 KB) \-\> retire/merge into `dawsu-graph-audio` during `WF-02`.  
  * `crates/dawsu-application/src/base_layer.rs` (89.5 KB), `crates/dawsu-hitsounding/src/copy.rs` (62.5 KB), `crates/dawsu-application/src/async_jobs.rs` (61.8 KB), `crates/dawsu-editor-composer/src/lib.rs` (56.6 KB), `native/vst3-host/host.cpp` (48.1 KB).

# **10\. Claude Code Execution Protocol**

Hand this document to Claude Code and enforce the following workflow loop for every single slice:

1. **One Task ID Per Branch/Worktree:** Pick the next unblocked Task ID strictly in Phase order (`Phase 0 -> 1 -> 2 -> 3 -> 4 -> 5`). Never mix unrelated features or unrequested refactors into a bugfix PR.  
2. **Read Before Editing:** Inspect `rust/MAP.md`, `rust/HANDOFF.md`, and the exact target crate files before writing code. Respect ADR 0024 crate boundaries (`apps/native` never embeds domain rules; `dawsu-audio` never locks mutexes in callbacks).  
3. **Write/Update Tests Alongside Every Fix:** Every `FIX-*`, `RC-*`, `WF-*`, and `FEAT-*` task must add or update deterministic unit/integration tests proving the bug cannot regress.  
4. **Mandatory Verification Gate Before Marking Done:**

```
cargo test --workspace
cargo check --workspace --no-default-features
cargo clippy --workspace --all-targets -- -D warnings
node --test tools/verify-handoff.test.mjs tools/mv-oracle/oracle.test.mjs
```

5. **Keep Repo Truth Fresh:** After completing each milestone (`alpha.2`, `beta.1`, `beta.2`, `rc.1`), update `rust/MAP.md`, `rust/HANDOFF.md`, `CHANGELOG.md`, and mark completed plan docs archived before moving to the next phase.  
6. **Hard Stop Escalation:** If a change would alter `.osu` serialization semantics, break a `lazer-oracle` golden test, or relax any of the 10 Non-Negotiable Invariants, stop and surface the exact trade-off before committing.

