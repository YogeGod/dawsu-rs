# Autonomous Execution Specification: dawsu-rs v1.6.0-alpha.2 to v2.0.0

## Mission & Scope Contract
Execute the finalized `dawsu-rs` roadmap in strict phase order from `v1.6.0-alpha.2` through `v2.0.0` on Windows (`x86_64-pc-windows-msvc`, Rust + `egui 0.37`) using **Opus 5.5 (`opus`) for every slice and subagent** (`medium` default effort; `high` on complex DSP/rendering slices; `low` on `crate-scout`). Execute **exactly one incomplete slice per fresh session** from `roadmap-tasks.json`. The UI app is `apps/native` (package `dawsu-native`).

- **Permanently Removed:** Drum Detection (`Detect drum hits`) and Node Graph (`Node graph…`, Simple Flow, Raw Blocks, onset-detection graphs) across all crates, UI, shortcuts, persistence, and docs (osu! RC prohibits generative/automated hitsound placement).
- **Retained (Read-Only):** `+ Stem` (`Separate drums (AI)...` + `T` Song/Drums toggle) strictly as a local-CPU listening and waveform reference aid. It must NEVER emit, suggest, or place hits.

## Non-Negotiable Guardrails
1. **ADR 0024 Crate Boundaries:** `dawsu-audio` and `dawsu-osu-format` must NEVER depend on the UI app `dawsu-native`.
2. **Real-Time Audio Determinism:** Single monotonic `AtomicU64` audio-device sample clock at 0 ms relative mix offset; zero allocations/locks/Bezier math on audio callbacks; exclusive single-diff audition.
3. **Beatmap Safety & Stable/Lazer Parity:** Opening a mapset never edits its files; backups/Shared Base/stems/logs stay in `%LOCALAPPDATA%\dawsu-rs`. Untouched `.osu` lines stay byte-identical on Save (4-part pre-write read-back check). Zero stacked timing points; preserve 5% SV slider/spinner mutes; emit explicit slider-end samplesets and custom-filename addition banks.
4. **osu! Ranking Criteria:** Active hitsounds WAV/OGG only (no MP3), >=25 ms, <=5 ms peak delay, <=48 kHz, exact 44-byte `blank.wav`, zero 0-byte/unused files. Skin/default fallbacks always route dry.
5. **Licensing & Feature Gates:** Keep 21 CC BY-NC default osu! sounds behind `bundle-osu-defaults`; `--no-default-features` must compile and pass tests at every phase gate.

## Mandatory Per-Slice Execution Protocol
1. Run `git status --short`, `git log --oneline -10`, read tail of `claude-progress.txt` and active slice in `roadmap-tasks.json`, and run targeted `cargo check`.
2. Delegate unfamiliar crate exploration to `crate-scout` (`opus`, `low`).
3. Implement ONLY the active slice; strip Windows `\\?\` paths; use plain US osu! mapper copy (`Color`/`Colors`; no pill/chip/popover/modal or "Right Zone").
4. Run all `verify_cmds`, targeted `cargo clippy --all-targets -- -D warnings`, and `cargo nextest run -p dawsu-native` for UI edits. Never weaken tests or run `cargo clean`.
5. Invoke `spec-auditor` (`opus`, `medium`) on your diff; fix blocking defects until `VERDICT: PASS`.
6. Flip ONLY `"passes": true` for the active slice in `roadmap-tasks.json` and append verified results to `claude-progress.txt`.
7. Commit atomically (`feat(<id>): ...` or `fix(<id>): ...`), verify clean `git status`, and stop.

## Phase Blueprint
- **Phase 0 (`P0-01`):** Audit live `HEAD`, align `.claude/rules/` globs and `roadmap-tasks.json` crate names, verify build/nextest config, and mark any already-proven slices `passes: true` with verbatim test evidence.
- **Phase 1 (`P1-01`–`P1-05`):** Remove Drum Detection & Node Graph (protect `+ Stem` as read-only); `FIX-01` 0 ms `AtomicU64` audio sync; `FIX-02` Keysounds VST3 playback + 1-2 ms retrigger gap + CC 123/64 flush; `FIX-10` owned Win32 VST3 windows (`GWLP_HWNDPARENT`); P0 alpha UI defects, `\\?\` stripping, Quick Start & copy fixes + Phase 1 workspace gate.
- **Phase 2 (`P2-01`–`P2-05`):** `FIX-03/06/07/08/09` (first-frame draw, drumstick cursor, diamond scaling/tints, bookmarks, centered transport); protruding bottom mode tabs + Playhead Behavior Cluster + workspace declutter; `FEAT-01` split-zone ruler & sample-accurate Cycle Region; `FEAT-02` multi-select lanes & relative/absolute Inspector math; `FIX-11` 144 FPS culling/decoupling + Phase 2 gate.
- **Phase 3 (`P3-01`–`P3-05`):** Consolidate multi-diff workflow & Export Review clarity; `FEAT-04` Mapset-as-Tracks Overview (read-only guard, SR color tiers, offscreen `TextureHandle` cache <=0.2 ms CPU); cross-diff diagnostics (`◇`/`▼`/`✓`) & `Import Master HS`; exclusive single-diff audition & clickable section regions; continuous volume automation, Group Editing (`G`), minimal green-line rasterizer + Phase 3 gate.
- **Phase 4 (`P4-01`–`P4-04`):** `FEAT-03` velocity-tiered VST3 drum rendering, canonical osu! slot auto-naming & Ghost Notes lane; single-index co-occurrence packer + conflict/storyboard fallback; `FEAT-05` Part A (Drag-Delay Pointer FSM, 3-stage DrumMap, `.drm` XML); `FEAT-05` Part B (non-destructive quantization, overlap/polyphony tools, pre-sampled CC lanes) + Phase 4 gate.
- **Phase 5 (`P5-01`–`P5-04`):** Built-in live RC & Mapset Verifier checks + Backup Trash; osu!stable & osu!lazer round-trip suite; headless `egui_kittest` 0.37 deterministic snapshot & AccessKit suite; v2.0.0 release polish, zero-remnant audit, release builds (default & `--no-default-features`) & docs sync.