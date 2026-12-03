

---

# **dawsu-rs Polish Manifesto & Master Engineering Roadmap (Claude Code + Gemini 4 Neon Edition)**

**Target Codebase:** `dawsu-rs` (Native Rust + `egui 0.37` / `eframe` / `winit` / `wgpu` workspace, Rust Edition 2024, MSRV `1.100.0`)  
**Baseline Release:** `v1.6.0-alpha.1` → **Targets:** `v1.6.0-alpha.2` → `v1.6.0-beta.1` → `v1.6.0-beta.2` → `v1.7.0`  
**Orchestration Stack:** Claude Code (primary local editor, test runner, git/worktree & `egui_mcp` driver) + **`gemini-api` CLI pinned to `-m gemini-4-neon`** (1M-token cross-crate audits, multimodal UI screenshot critiques, adversarial diff reviews).

---

## **1. Product Manifesto & Non-Negotiable Engineering Invariants**

### **Core Product Thesis**
`dawsu!` already leads every osu! hitsounding tool on producer depth (live VST3/Kontakt 7 hosting, Mixer + Master Limiter, Ogg Vorbis drumkit bouncing, unified Song + objects timeline). osu! hitsounders decide whether to trust a tool in their **first five minutes** on four non-negotiables:

1. **0 ms Audio-Visual Sync & 60/144 FPS Responsiveness:** At OD 9–10, the 300 hit window is ±20 to ±26 ms (±13.3 ms on DT), and Ranking Criteria cap hitsound peak delay at 5 ms. Seek drift or canvas lag destroys trust immediately.
2. **One Unmistakable Multi-Diff Workflow (Killing the 18K Mania Hack):** Store the single source of truth outside the `.osu` spread, with itemized per-diff match/miss explanations, A/B auditioning, and minimal green-line compilation.
3. **Ranking Criteria & Skin-Fallback Safety:** Competitive players routinely toggle *"Ignore beatmap hitsounds"*, BNs face 90-day evaluations, and osu!'s **2026 Ranking Criteria AI policy** forbids generative/automated tooling for ranked hit objects, timing, and hitsounds.
4. **Stable ↔ Lazer Round-Trip Reliability:** With `osu!lazer` at 50%–60% concurrent share yet still breaking hitsounding workflows (resetting Soft green lines to Normal, ephemeral `Edit externally` folders), rock-solid Stable + Lazer parity is `dawsu!`'s strongest competitive wedge.

### **Architecture & Workspace Ground Truth (All 19 `Cargo.toml` Members)**
* **Frontend is 100% Native Rust + `egui 0.37` in `apps/native` (Cargo package `dawsu-native`, `default-members = ["apps/native"]`).** Zero Svelte, Tauri, HTML, or CSS exists. There is **no** `crates/dawsu-ui` crate today.
* **Modular Crate Boundaries (ADR 0024):**
  * `apps/native` — Immediate-mode `egui 0.37` presentation (`dawsu-native`), canvas renderers, pointer FSMs, texture caches, native windowing.
  * `crates/dawsu-foundation` — Shared core primitives, types, and low-level workspace utilities.
  * `crates/dawsu-editor` — Core editor state, viewport/timeline abstractions, and editing primitives decoupled from rendering.
  * `crates/dawsu-editor-composer` — Multi-lane/timeline composition and Cubase-grade MIDI/drum editing mechanics.
  * `crates/dawsu-editor-nodal` — Node-graph editor model and presentation state for audio/detection pipelines.
  * `crates/dawsu-application` — Project orchestration, undo/redo transactions, active diff selection, pre-apply snapshots, bookmarks, save/export coordination.
  * `crates/dawsu-hitsounding` — Domain rules, cross-diff hit matching, copy planning, volume envelopes, conflict resolution, Ranking Criteria diagnostics.
  * `crates/dawsu-keysounding` — Piano roll domain, MIDI alignment, polyphony/overlap trimming, keysound export.
  * `crates/dawsu-audio` — Lock-free real-time DSP, sample-accurate scheduling, single-diff auditioning, device streaming.
  * `crates/dawsu-audio-instruments` — VST3 / SF2 / SFZ hosting, SHM audio (`native/vst3-host`), MIDI event scheduling, offline drum bouncing.
  * `crates/dawsu-osu-format` — Byte-faithful `.osu` AST parser/serializer (v3–v14 & v128), minimal green-line rasterization.
  * `crates/dawsu-stems` — Local stem separation listening aid (`+ Stem` / `T` flip).
  * `crates/dawsu-graph` / `crates/dawsu-graph-audio` — Graph runtime and unified offline audio/detection recipes.
  * `crates/dawsu-songs` / `crates/dawsu-media-pool` / `crates/dawsu-export` / `crates/dawsu-updater` — Songs indexing, sample library, export packaging, SemVer self-updates.
  * `crates/dawsu-test-support` — Shared test fixtures, harnesses, and deterministic testing helpers.

### **Ten Non-Negotiable Engineering Invariants**
1. **Zero Mutexes on the Audio Thread:** Communicate playhead frame (`AtomicU64`) and peak meters (`AtomicU32` bit-cast `f32`) lock-free. Never lock an audio `Mutex` inside `App::update()`.
2. **Single Monotonic Sample Clock:** Lock song playback and hitsound/VST3 triggers strictly to the audio callback sample counter—never `Instant::now()`. Subtract hardware output latency strictly for visual playhead rendering.
3. **Byte-Identical Untouched `.osu` Lines:** Never reformat, reorder, or corrupt untouched lines, breaks, comments, line endings, or BOMs.
4. **5% Slider-End & Spinner-End Mute Immunity:** Bulk volume edits, group automation, and multi-diff copies must preserve intentional 5% silent slider/spinner ends unless explicitly overridden.
5. **Skin-Fallback & Canonical Naming Safety:** Keep default skin sounds dry and untouched; target custom mapset samples for FX prints; map canonical VST3 bounces to legal osu! sample slots (`drum-hitnormal`, `soft-hitclap`, `normal-hitclap`).
6. **2026 Ranking Criteria AI-Policy Boundary:** Frame `dawsu-stems` (`+ Stem`, `T` flip) strictly as an RC-safe human listening aid. Quarantine all automated onset-to-hitsound detection inside one place (`dawsu-graph-audio` / `dawsu-editor-nodal`) behind an explicit unranked/reference warning.
7. **Paranoid Non-Destructive Safety:** Auto-backup `.osu` files outside the mapset directory before every write, keep full undo history, run pre-commit read-back checks, and never delete samples without dry-run auditioning + Backup Trash.
8. **Zero Idle CPU Spin:** Call `ctx.request_repaint()` only while playing, dragging, animating meters, or immediately after async loads/mode switches.
9. **Plain osu! Vocabulary in UI & Docs:** Use concrete osu! mapper language (lanes, diffs, green lines, samplesets, buttons, panels, tabs). Avoid corporate SaaS filler and frontend jargon ("pill", "chip", "popover", "modal").
10. **Green Main & Tested Boundaries:** Every PR/slice passes `cargo test --workspace`, `cargo check --workspace --no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, and the JS oracle tests.

---

## **2. `egui 0.37` Dependency Pin & Visual Token Standard**

Stay pinned to **`egui 0.37`** until companion crates migrate to `egui 0.38.0` (revisit `0.38` later for `egui::EmbeddedView`).

* **Approved `egui 0.37` Production Crates (exact `Cargo.toml` spelling):**
  * `egui_taffy` `0.16.0` (Flexbox/Grid for Start filters, centered transport, Mixer footer; set `max_passes = NonZeroUsize::new(2)` and explicit `TextWrapMode::Truncate` / `Extend`)
  * `egui_table` `0.11.0` (virtualized resizable tables for Media browser Folder/Pack column, Drum Map Editor, and Bounce VST3 modal)
  * `egui_dnd` `0.18.0` (drag-and-drop lane/section/FX reordering)
  * `egui-snarl` `0.13.0` (typed node graph backing `dawsu-editor-nodal`)
  * `egui-notify` `0.24.0` (thread-safe toasts for background stem/bounce workers)
  * `rfd` `0.17.2` — switch synchronous `FileDialog` calls to **`rfd::AsyncFileDialog`** so playhead keeps redrawing
  * *Optional as needed:* `egui_tiles` `0.18.0` (N-way Cubase multi-zone splits) or `egui_dock` `0.22.0`; `shadcn-egui` `0.8.0` (`oetiker/shadcn-egui`, not `egui-shadcn`); `egui_knob` `0.6.4` (`egui ^0.37`); `egui-pop-phosphor` (standalone Phosphor fork for `egui 0.37`); `egui_colors` `0.14.0`; `egui-file-dialog` `0.16.0` (disable Windows canonicalization); `egui_component` (use GitHub `dev` branch only if wanting `0.4.0` on `egui 0.37`).
* **Dev / Visual Verification Crates:** `eframe` `inspection` feature + `egui_mcp` `0.3.0` (`cargo install egui_mcp` → register `claude mcp add egui egui-mcp`), `egui_kittest` `0.37` (`wgpu`, `snapshot`, `eframe`; guard Windows 11 WARP runs with a static `Mutex` or `--test-threads=1` for `emilk/egui#8918`) + `kitdiff`, and `egui-probe` `0.14.0`.
* **Visual Craft & HiDPI Tokens (`theme.rs`):**
  * Text ladder: `#ececef` titles → `#d4d4d8` body → `#a1a1aa`–`#b0b0ba` secondary filenames/hints → `#7c7c86` placeholders only.
  * Borders: `#2b2b30`/`#32323a` on deep surfaces (`#08080a`–`#151517`), `#3f3f48` on elevated headers/buttons/active lanes (`#26262a`–`#303036`).
  * Badge/button ink: `#09090b` near-black ink on bright fills (`#5ac8fa`, `#efc16a`, `#34c759`, Easy–Expert SR pills); `#ffffff` on dark `6.5★+` Master (`#1A1A1A`).
  * Fractional HiDPI crispness: snap custom `Painter` lines via `round_to_pixel_center(ppp)`, use `egui::StrokeKind::Inside`, use `1.0 / ppp` for true 1-physical-pixel gridlines, and enforce a CI unit test banning raw `Color32::from_rgb` outside `theme.rs`.

---

## **3. Optimal Execution Order & Release Roadmap**

| Phase | Target Milestone | Focus & Strategic Purpose | Parallelizable Workstreams |
| :--- | :--- | :--- | :--- |
| **Phase 0** | Pre-Flight Gate | Green CI on `main`, Windows `rust-lld`, path/updater/license hygiene, doc sync, `apps/ui-workbench` + `egui_mcp` + `egui_kittest` + `gemini-api` skill | HYG tasks & UI-INFRA independent |
| **Phase 1** | `v1.6.0-alpha.2` (Part A) | **Clear Trust-Killers:** 0 ms audio sync, 60/144 FPS `egui` pass, Keysounds VST3 playback + `dawsu-audio-instruments` tests, initial draw fix, VST3 window Z-order, mixer clipping | Track A: Audio/VST3 (`FIX-01`, `FIX-02`, `FIX-10`, `FIX-12`); Track B: Renderer (`FIX-11`, `FIX-03`) |
| **Phase 2** | `v1.6.0-alpha.2` (Part B) | **Timeline Feel & First-5-Minutes UX:** `#205` fixes, Split-Zone Cycle Region, workspace declutter, protruding bottom mode tabs, contrast/HiDPI tokens, Start/Prefs/Tour | Track A: Timeline (`FIX-04..09`, `FEAT-01`); Track B: Shell/Visual Polish (`UX-01..03`) |
| **Phase 3** | `v1.6.0-beta.1` | **Workflow Consolidation, 2026 RC Safety & Lazer Wedge:** Unify 4 multi-diff entry points, gate AI detection per 2026 RC, live RC/MV checks + conflict auto-fix, cleanup/backup timeline, Stable ↔ Lazer parity | Track A: Multi-diff & Copy Review (`WF-01`, `RC-02`); Track B: RC & AI Gate (`WF-02`, `RC-01`); Track C: Lazer (`LAZER-01`) |
| **Phase 4** | `v1.6.0-beta.2` | **Power Differentiators:** Multi-lane editing, Velocity-Tiered VST3 Drum Bounce + Co-Occurrence Packer, Cubase MIDI/Drum FSM + `.drm` + non-destructive quantize + CC lanes, Sample Kits & Live Take Recording | Track A: Multi-Lane & Kits (`FEAT-02`, `PRO-01`); Track B: Drum Bounce (`FEAT-03`); Track C: Cubase Core (`FEAT-05`) |
| **Phase 5** | `v1.7.0-rc.1` | **Flagship Showcase:** Mapset-as-Tracks Overview & Continuous Difficulty Volume Automation (Dual-Zone Project Window + Lower Zone) | Built on Phase 1 LOD/textures, Phase 2 tabs/playhead cluster, Phase 3 unified multi-diff engine |
| **Phase 6** | `v1.7.0` / Post-1.7 | **Producer Depth & Ecosystem:** ADR 0050 multi-out VST3 returns & FX sends, Magnetic MIDI Alignment, Pitch Vision, macOS/Linux builds, Client Link, ASIO | Independent modules post-1.7 |

---

## **4. Phase 0 — Pre-Flight Hygiene, UI Workbench & Green `main`**

* **`HYG-01` — Unblock Failing CI on `main`:** Fix all failures across `cargo test --workspace`, `cargo check --workspace --no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, and `node --test tools/verify-handoff.test.mjs tools/mv-oracle/oracle.test.mjs`.
* **`HYG-02` — Fast Windows Linker Only (Dev Opt-Level Already Done):** Root `Cargo.toml` already sets `[profile.dev] opt-level = 1` and `[profile.dev.package."*"] opt-level = 3`—**do not downgrade it**. Add `.cargo/config.toml` with `[target.x86_64-pc-windows-msvc] rustflags = ["-C", "linker=rust-lld"]` for faster incremental linking.
* **`HYG-03` — Strip Windows `\\?\` Path Leaks:** Audit `rg -n "canonicalize" crates/ apps/` and route all user-facing display strings through a `display_path()` helper stripping `\\?\` and `\\?\UNC\`.
* **`HYG-04` — Fix SemVer Prerelease Ordering & Updater:** Fix `crates/dawsu-updater/src/release.rs`, `tools/bump-version.ps1`, `tools/semver-pe.ps1`, and `installer/dawsu.iss` so `alpha.1 < alpha.2 < beta.1 < rc.1 < release`; add unit tests.
* **`HYG-05` — Licensing, Notices & Security Audit:** Run `cargo audit` / `cargo deny`; verify `THIRD-PARTY-NOTICES.md` covers all new crates, Steinberg VST3 SDK (`native/vst3-host/`), and CC BY-NC 4.0 isolation (`assets/osu-defaults-cc-by-nc/`).
* **`HYG-06` — Reconcile Repo Docs & Prune Stale Branches:** Deduplicate root docs vs. `docs/wiki/`, update `rust/MAP.md`, `rust/LOOK.md`, `rust/TESTS.md`, and `rust/HANDOFF.md` to match the real 19 crates (removing `dawsu-ui`, `dawsu-graph-stems`, `Dawsu.`, `tauri`, `svelte`), archive finished `docs/plans/`, and prune merged branches.
* **`UI-INFRA-01` — UI Workbench, `egui_mcp`, & Visual Snapshot Harness:**
  * Extract/expose pure view entrypoints from `apps/native` (building on `crates/dawsu-editor`) so a lightweight **`apps/ui-workbench`** binary renders deterministic mock fixtures (6-diff mapset, 0-track Keysounds, 20-strip Mixer, long titles) with 1280×720 / 1600×900 / 1920×1080 and 1.0x–2.0x DPI toggles, zero audio/VST3 startup overhead.
  * Enable `eframe/inspection` (`EGUI_INSPECTION=1`, loopback `127.0.0.1:5719`), install `egui_mcp`, wire an `F12` debug drawer (`DebugOptions`, live `theme.ron` + `EguiProbe` token editor), and add `egui_kittest 0.37` with a static `Mutex` guard for Windows WARP stability (`emilk/egui#8918`).

---

## **5. Phase 1 — Core Audio, Sync, Playback & Canvas Responsiveness (`v1.6.0-alpha.2` Part A)**

* **`FIX-01` — 0 ms Audio Sync & Playback Latency Parity (`dawsu-audio`, `apps/native`):** Drive song, hitsounds, and VST3 triggers strictly from a single monotonic `AtomicU64` callback sample counter; keep 0 ms relative mix offset; compensate hardware latency visually only; match osu!'s MP3 encoder-delay/priming stripping.
* **`FIX-11` — Playback & `egui` Rendering Responsiveness Pass (`apps/native`, `dawsu-audio`):** *(Note: deps are already `opt-level = 3`, so lag is strictly algorithmic.)* Implement `partition_point` viewport culling, reused `egui::Mesh` diamond batching, power-of-2 waveform LOD mipmaps, cached `Arc<Galley>` text, and lock-free `AtomicU64`/`AtomicU32` telemetry. Audit idle ~440 MB wgpu private memory.
* **`FIX-02` — Keysounds VST3 Playback, Same-Pitch Safety & Instruments Tests (`dawsu-audio-instruments`, `dawsu-application/keysound_session.rs`, `dawsu-audio`):** Fix VST3 `IEventList` scheduling and mixer summing; enforce 1–2 ms Note-Off before Note-On gap on consecutive same-pitch notes; flush `CC 123` + `CC 64 = 0` on stop/seek/loop; add deterministic integration tests + `tests/architecture.rs` to `crates/dawsu-audio-instruments` (using `dawsu-test-support`).
* **`FIX-03` — Hitsound Mode Initial Object Draw (`apps/native`, `dawsu-editor`, `dawsu-application`):** Rebuild lane buffers on mode switch / frame 1 dirty flag; guard zero-width initial `Rect`s; call `ctx.request_repaint()` on transitions and async loads.
* **`FIX-10` — Floating VST3 Window Focus (`apps/native`, `native/vst3-host/host.cpp`, `dawsu-audio-instruments`):** Parent VST3 editor windows via `GWLP_HWNDPARENT` instead of `WS_EX_TOPMOST`; handle `WindowFocused(false)` / `WM_ACTIVATEAPP` so alt-tabbing to osu! cleanly lowers plugin windows; add opt-in *"Keep plugin windows always on top"* preference (default `false`).
* **`FIX-12` — Mixer Master Clipping & Inspector Mode Isolation (`dawsu-audio`, `apps/native`):** Fix Master Limiter ceiling/headroom so default song + hitsounds never clip red; replace shared Inspector fields with a strict per-mode enum (`Hitsounds | Drums | Keysounds`) so 0-track Keysounds never leaks stale cards.

---

## **6. Phase 2 — Timeline Ergonomics, Feel & First-5-Minutes UX (`v1.6.0-alpha.2` Part B)**

* **`FIX-04` — Playhead Snapping & 3-State `FollowMode` FSM (`apps/native`, `dawsu-editor`):** Snap lower-ruler clicks/drags unless `Ctrl/Cmd` held; enforce `Off | Active(PageScroll | StationaryCursor) | Suspended` (amber indicator on timeline click during playback; `Off` never writes `scroll_ms`).
* **`FIX-05` — Horizontal Scroll, Wheel Gating & Zoom-Out Cap (`apps/native`, `dawsu-editor`):** Viewport-proportional `Shift + Wheel` and trackpad `delta.x` panning (~15%–20% width per detent) + middle-mouse drag pan; consume wheel over `timeline_rect` before child widgets; cap zoom-out at song end.
* **`FIX-06` — Drumstick Cursor Replacement (`apps/native`):** Use `winit::window::CustomCursor` with tip hotspot (or `CursorIcon::None` + `Order::Tooltip` sprite fallback), removing the double arrow+drumstick bug.
* **`FIX-07` — Zoomed-In Diamond Scaling & Fast-Roll Readability (`apps/native`):** Clamp `base_r = (row_height * 0.34).clamp(5.5, 11.0)`; compress `rx` on dense 1/8–1/16 rolls (`>= 3.0 pt`) while preserving `ry = base_r` and a minimum `10×10 pt` hitbox.
* **`FIX-08` — Bookmarks Display & Navigation (`dawsu-application/bookmarks.rs`, `apps/native`):** Render `[Editor] Bookmarks:` via `partition_point` as clickable ruler pins + subtle vertical gridlines + Next/Prev shortcuts.
* **`FIX-09` — Transport Bar Mathematical Centering (`apps/native`):** 3-anchor `egui_taffy` or `UiBuilder::max_rect` bar locking Transport strictly to `bar_rect.center().x` with truncated left map chip.
* **`FEAT-01` — Split-Zone Ruler & Cycle Region (`apps/native`, `dawsu-editor`, `dawsu-audio`, `dawsu-audio-instruments`):** Upper ruler band for Cycle locators (`P` to selection, inverted skip-range, click-to-toggle); lower band for snapped playhead + vertical drag zoom; sample-accurate audio callback wrap with `CC 123` flush.
* **`UX-01` — Workspace Declutter, Contextual Inspector & Protruding Bottom Mode Tabs (`apps/native`):** Default Right Zone closed (`>=75%` width, `>=9–10` lanes at 1080p); collapse Selection/Batch Volume when empty; toggleable Mixer analyzer; fold zoom into ruler/diff strip; move Hitsounds/Drums/Keysounds to protruding upward console tabs; place unified Playhead Behavior Cluster in freed top bar.
* **`UX-02` — Start Screen, Preferences & Onboarding Polish (`apps/native`, `dawsu-songs`, `docs/screenshots/`):** Fix Start screen filter overlap (`egui_taffy`) & deduplicate Recents; merge duplicated Folders prefs; clarify global vs. per-map Song offset (ms); fix Quick Start tour copy/highlights; switch to `rfd::AsyncFileDialog`; refresh `docs/screenshots/*.png`.
* **`UX-03` — Contrast, Elevation Borders, HiDPI Snapping & Tables (`apps/native`):** Apply Section 2 text/border/badge-ink tokens in `theme.rs`, add CI raw-`Color32` ban test, snap custom `Painter` lines with `round_to_pixel_center(ppp)`, add Folder/Pack column to Media via `egui_table`, add Drum Map headers & Pattern Stamp units, unify US/UK spelling, and lock screens in `egui_kittest` (1280×720, 1600×900; 100%/125%/150% DPI).

---

## **7. Phase 3 — Workflow Consolidation, 2026 RC Compliance & Stable ↔ Lazer Parity (`v1.6.0-beta.1`)**

* **`WF-01` — Unify the 4 Multi-Diff Entry Points (`dawsu-hitsounding/copy.rs`, `dawsu-export`, `dawsu-application/export.rs`, `base_layer.rs`, `apps/native`):**
  * One pure projection pipeline (`Master/Base State -> Per-Diff Planner -> Diff Preview & A/B Audition -> Minimal Green-Line Writer`) backing both `Export...` and secondary `Copy...` with identical option labels.
  * Copy Review Transparency (Slices A–C): exact match distance & miss reasons (`missed outside tolerance`, `missing sample`, `suppressed by override`), unmatched-first list with jump-to-timestamp & A/B downbeat loop, honest warning when 0 matched (never green *"Read-back check passed"* alongside `0 matched`), explicit slider-part editing with 5% mute immunity and explicit slider-end samplesets, and mathematically minimal green-line compilation (zero barcoding).
* **`WF-02` — 2026 RC AI-Policy Compliance & Detection Consolidation (`dawsu-application/drum_detect.rs`, `drum_classify.rs`, `dawsu-stems`, `dawsu-graph-audio`, `dawsu-editor-nodal`, `apps/native`):**
  * Keep `dawsu-stems` (`+ Stem` / `T` flip) prominent as an RC-safe human listening aid.
  * Retire duplicated `drum_detect.rs` / `drum_classify.rs` into **Node Graph → Simple Flow** (`dawsu-graph-audio` + `dawsu-editor-nodal`).
  * Gate automated hit placement behind an explicit unranked/reference Ranking Criteria warning and require manual confirmation.
* **`RC-01` — Live Inline RC Guardrails & 1-Click Conflict Resolver (`dawsu-hitsounding`, `apps/native`, `tools/mv-oracle`):** Live checks for >5 ms peak delay, <25 ms duration, banned MP3 hitsounds, stereo imbalance, 0-byte / non-44-byte `blank.wav`, active hits ≤10%–20% (excluding 5% slider/spinner ends), long unhitsounded stretches, leftover `[Hitsounds]` diff, `.osz` upload size budget (5 MB + 10 MB/min; 10 MB drumkit gauge), mania chord duplicates, taiko finisher snap bans, single-index conflict `F8` jump + 1-click Auto-Fix, and *"Verify with MV"* (`POST localhost:5005/beatmap/runChecks`).
* **`RC-02` — Unused Files Dry-Run Cleanup, Backup Timeline & Panic Recovery (`dawsu-application/app_save_io.rs`, `apps/native`):** Dry-run auditioning + Backup Trash for unused `.wav`/`.ogg` (respecting slider reverses/custom indices); pre-apply snapshots + pinned Original restore point; external `recovery/` crash-restore banner on Start Screen.
* **`LAZER-01` — Stable ↔ Lazer Round-Trip & Ephemeral Folder Resilience (`dawsu-osu-format`, `dawsu-application/osu_link.rs`, `osu_watch.rs`, `tools/lazer-oracle`):** Bump `tools/lazer-oracle` `osu.Game` NuGet packages to latest late-2026 release; guarantee Soft/Drum green lines and custom-filename addition banks round-trip identically in stable and lazer; keep sample references resilient when `osu!lazer` closes `Edit externally` temp folders.

---

## **8. Phase 4 — Differentiating Power Workflows (`v1.6.0-beta.2`)**

* **`FEAT-02` — Multi-Select Lanes, Multi-Lane Editing & Drag-and-Drop Ergonomics (`apps/native`, `dawsu-editor`, `dawsu-editor-composer`, `dawsu-application`):** Multi-lane selection (`Click`/`Ctrl`/`Shift`) with unified undo; cross-lane marquee/range selection preserving selection on tool switch; Cubase Info Line relative-delta vs. `Ctrl/Cmd` absolute edits; sample-set folder headers (`egui_dnd`); drag `.wav`/`.ogg` from Media/OS + live folder watcher.
* **`FEAT-03` — Velocity-Tiered VST3 Drum Rendering & Canonical osu! Auto-Naming (`dawsu-audio-instruments`, `dawsu-application/bounce_plan.rs`, `dawsu-hitsounding`, `apps/native`):** Default canonical routing (`drum-hitnormal[2,3]` kicks; `normal-hitclap` snares ≥95; `soft-hitclap[2,3]` snares 50–94; isolated Ghost Notes lane `<50`); humanized velocity clustering (±6 tolerance, 3–4 max layers); baked loudness + trim sliders in `egui_table 0.11.0`; single-index co-occurrence packer with conflict/SB fallback; commit-on-release Ghost Notes drag migration.
* **`FEAT-05` — Cubase-Grade MIDI & Drum Editor Core (`apps/native`, `dawsu-editor`, `dawsu-editor-composer`, `dawsu-keysounding`):** Pointer FSM with `>5.0 pt` drag delay; Drumstick & Piano-Roll modifiers; Show Note Length toggle; 128-entry 3-stage `DrumMap` + `.drm` XML import/export (per-project Mute/Solo); non-destructive Quantize (`raw` + `quantized` ticks, Reset/Freeze/Soft/Swing/Safe/Catch); explicit Overlap & Polyphony tools (Trim Same-Pitch, Force Monophonic, Restrict Polyphony N, Delete Doubles); zero-duration CC lanes (Step/Ramp/Bezier, forced Step on CC 64, 9-handle Controller Event Editor, Auto Select Controllers with Extended Note Context).
* **`PRO-01` — Linked Sample Kits (`.dawsuset`), Shortcut Presets & Live Take Recording (`dawsu-media-pool`, `dawsu-application`, `apps/native`):** Reusable genre kits via `.dawsuset`; searchable Key Commands (`dawsu!` + `osu!stable` presets, `.dawsukeys`, auto-generated `F1` reference); keyboard/MIDI pad live play + 1-bar count-in take recording with preview-quantize.

---

## **9. Phase 5 — Flagship Showcase (`v1.7.0-rc.1`) & Phase 6 (Post-1.7)**

* **`FEAT-04` — Mapset-as-Tracks Overview & Difficulty Automation (`apps/native`, `dawsu-editor`, `dawsu-application`, `dawsu-hitsounding`, `dawsu-audio`, `dawsu-osu-format`):**
  * Dual-zone Project Window (Upper read-only Overview + Lower active Diff Editor) with `Link Overview & Editor` and `Keep Editor Contents` pin toggles.
  * Pinned Master Track (LOD waveform, red lines, bookmarks, kiai, missing-hit `▼` markers) + SR-sorted child tracks (official osu! SR palette with `#09090b` dark ink on Easy–Expert, `#ffffff` on `6.5★+`).
  * Per-diff `2048×24` RGBA `egui::TextureHandle` velocity-heat diamond strips updated via `set_partial` on dirty flag (<0.2 ms/frame target).
  * Continuous Volume Automation (`Vol`) + Group Editing (`G`, Absolute/Relative) compiled into minimal green lines with 5% mute immunity; cross-diff diagnostics (`◇` orphans, red missing markers, `✓` clean) + non-destructive `Import Master HS` reconciliation; exclusive single-diff audition FSM (`Soloed > MasterExclusive > HighestStarRating`).
* **Phase 6 (Post-1.7) & Opportunistic Monolith Watchlist:** Multi-out VST3 returns & FX sends (ADR 0050), Magnetic MIDI Alignment, Pitch Vision, macOS/Linux builds, Client Link, ASIO. Split monoliths **only when touched in Phases 1–5**: `app_save_io.rs` (148 KB, `RC-02`), `keysound_session.rs` (148 KB, `FIX-02`), `dawsu-audio/src/lib.rs` (147 KB, `FIX-01`/`FEAT-04`), `export.rs` (134 KB, `WF-01`), `drum_detect.rs`+`drum_classify.rs` (103 KB, retire in `WF-02`), `base_layer.rs` (90 KB), `copy.rs` (63 KB), `async_jobs.rs` (62 KB), `dawsu-editor-composer/src/lib.rs` (57 KB), `native/vst3-host/host.cpp` (48 KB).

---

## **10. Claude Code + `gemini-api` (`gemini-4-neon`) Execution Protocol**

### **One-Time Environment Setup (Windows PowerShell)**
```powershell
# 1. Install the stateless Gemini API CLI binary (distinct from interactive @google/gemini-cli)
iwr -useb https://raw.githubusercontent.com/google-gemini/gemini-api-cli/main/scripts/install.ps1 | iex

# 2. Install the official gemini-api-cli skill so Claude Code knows exact flags & schemas
npx skills add google-gemini/gemini-skills --skill gemini-api-cli

# 3. Configure key & verify offline without burning tokens
$env:GEMINI_API_KEY = "YOUR_API_KEY"
gemini-api whoami
gemini-api generate "ping" -m gemini-4-neon --dry-run
```


*(Always pass `-m gemini-4-neon` explicitly—even though `gemini-api` recently switched its default to `gemini-4-neon`, older installed builds default `generate`/`analyze` to `gemini-3.8-flash` or `gemini-4-hydrogen`.)*

### **Model Routing Matrix (Claude Code vs. Gemini 4 Neon)**

| Responsibility | Owner | Why |
| :--- | :--- | :--- |
| File edits, git worktrees, `cargo test`/`clippy`, oracle scripts, `egui_mcp` clicks | **Claude Code** | Local shell/tool execution, spec discipline, deterministic verification. |
| **Whole-monolith & cross-crate reading** (e.g., `app_save_io.rs` + `export.rs` + `base_layer.rs` + `copy.rs` together) | **`gemini-api` (`-m gemini-4-neon`)** | 1M-token unified context window keeps Claude Code's context clean and cuts token bloat. |
| **Visual UI & Snapshot Critique** (`egui_kittest` PNGs, `egui_mcp` screenshots, HiDPI renders) | **`gemini-api analyze -m gemini-4-neon -i`** | Native multimodal vision analysis catches clipping, contrast, alignment, and label collisions directly from PNGs. |
| **Adversarial Architecture / Diff Review** (`.osu` serialization, lock-free `dawsu-audio`, VST3 SHM IPC) | **`gemini-api generate -m gemini-4-neon --stdin`** | Independent second-opinion audit before committing high-risk invariant boundaries. |
| **Long-Running External Research** (e.g., osu!lazer upstream `.osu` v128 diffs, VST3 Win32 focus edge cases) | **`gemini-api agent run --background`** | Runs asynchronously via interaction ID while Claude Code continues local coding. |

### **Standard `gemini-api` Shell Templates for Claude Code**

1. **Cross-Crate Monolith Pre-Read (Before Refactoring `WF-01` / `FIX-01` / `FIX-02`):**
```bash
cat crates/dawsu-hitsounding/src/copy.rs \
    crates/dawsu-application/src/base_layer.rs \
    crates/dawsu-application/src/export.rs \
  | gemini-api generate -m gemini-4-neon --stdin \
    --body '{"store": false}' \
    "Map every duplicate option, mismatched label, and shared data structure across these three files for WF-01 consolidation. Cite exact file paths, struct/fn names, and 1-based line numbers."
```


2. **Visual Polish & Contrast Gate on `egui_kittest` / `egui_mcp` Screenshots (`UX-01`..`UX-03`):**
```bash
gemini-api analyze -m gemini-4-neon \
  -i tests/snapshots/mixer_1280x720.png \
  --stream=false -o json \
  --body '{"store": false}' \
  "Audit this dawsu-rs egui screenshot for: (1) right-edge or text clipping, (2) low-contrast labels below #a1a1aa on dark surfaces, (3) blurry 1px borders, (4) wasted vertical chrome. Return concrete widget-level defects only."
```


3. **Adversarial Pre-Commit Diff Audit (Mandatory on `dawsu-audio`, `dawsu-audio-instruments`, `dawsu-osu-format`, `native/vst3-host`):**
```bash
git diff origin/main...HEAD \
  | gemini-api generate -m gemini-4-neon --stdin \
    --stream=false -o json \
    --body '{
      "store": false,
      "response_format": {
        "type": "text",
        "mime_type": "application/json",
        "schema": {
          "type": "object",
          "properties": {
            "verdict": { "type": "string", "enum": ["pass", "block"] },
            "findings": {
              "type": "array",
              "items": {
                "type": "object",
                "properties": {
                  "severity": { "type": "string", "enum": ["critical", "major", "minor"] },
                  "file": { "type": "string" },
                  "line": { "type": "integer" },
                  "invariant_broken": { "type": "string" },
                  "fix": { "type": "string" }
                },
                "required": ["severity", "file", "line", "fix"]
              }
            }
          },
          "required": ["verdict", "findings"]
        }
      }
    }' \
    "Review this Rust/C++ diff strictly against dawsu-rs invariants: zero audio-thread Mutexes, monotonic AtomicU64 sample clock, byte-identical untouched .osu lines, 5% slider-end mute immunity, and SHM bounds safety."
```


### **Per-Slice Execution Loop (Drop into `CLAUDE.md`)**
1. **One Task ID Per Branch/Worktree:** Execute strictly in phase order (`Phase 0 → 1 → 2 → 3 → 4 → 5`). Never mix unrelated refactors into a bugfix PR.
2. **Ground Before Editing:** Read `rust/MAP.md`, `rust/HANDOFF.md`, and target files. For monoliths >50 KB or multi-crate features, run a `gemini-api -m gemini-4-neon` pre-read first and **locally verify every file path and 1-based line number Neon cites** before editing.
3. **Chain Multi-Step Audits Cleanly:** When iterating with Neon on a large file set, pass `--previous-interaction-id <ID>` instead of re-piping the entire codebase. Check typed exit codes (`0` ok, `1` API/runtime error, `2` bad flags/conflict in `--body`, `3` auth failure).
4. **Always Verify Locally:** Add/update deterministic unit/integration/snapshot tests, then run the full mandatory gate before marking any task done:
```bash
cargo test --workspace
cargo check --workspace --no-default-features
cargo clippy --workspace --all-targets -- -D warnings
node --test tools/verify-handoff.test.mjs tools/mv-oracle/oracle.test.mjs
```
5. **Adversarial Review & Repo Truth:** Run the `gemini-api -m gemini-4-neon` diff audit on any change touching `.osu` serialization, audio DSP, VST3 SHM, or multi-diff writes (and screenshot `analyze` on UI PRs). After each milestone (`alpha.2`, `beta.1`, `beta.2`, `rc.1`), refresh `rust/MAP.md`, `rust/HANDOFF.md`, and `CHANGELOG.md`.
6. **Hard Stop Escalation:** If a task alters `.osu` serialization semantics, breaks a `lazer-oracle` golden test, or relaxes any of the 10 Engineering Invariants, stop and surface the exact trade-off before committing.