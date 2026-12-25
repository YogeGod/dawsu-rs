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

The phases in detail and the execution protocol: this file at commit edda3c21. What was taken, rejected or queued: [idea-mining-ledger.md](idea-mining-ledger.md) (SRC-2026-12-05-C1).
