# Handoff: dawsu! Pure-Rust Workspace

**Status (2026-12-03, `v1.6.0-alpha.1`):** The pure-Rust desktop app (`apps/native`, package `dawsu-native`, `egui 0.37` / `eframe` / `winit` / `wgpu`) is the sole frontend in the workspace (`default-members = ["apps/native"]`). Active engineering execution follows [docs/MASTER_ROADMAP.md](../docs/MASTER_ROADMAP.md).

## Workspace layout (20 `Cargo.toml` members)

- `apps/native` (`dawsu-native`) — `egui 0.37` UI, timeline canvas, pointer FSMs, texture caches, native windowing.
- `apps/ui-workbench` (`dawsu-ui-workbench`) — zero-audio deterministic fixture workbench with viewport/DPI toggles and `F12` debug drawer.
- `crates/dawsu-foundation` — stdlib-only core primitives, atomic `safe_write`, `display_path`, MIDI, FFT, time types.
- `crates/dawsu-editor` — viewport/timeline abstractions and editing primitives decoupled from rendering.
- `crates/dawsu-editor-composer` — multi-lane timeline composition and MIDI/drum editing mechanics.
- `crates/dawsu-editor-nodal` — node-graph editor model and presentation state.
- `crates/dawsu-application` — thin orchestrator (session state, async jobs, `ViewStateToken`, command dispatch).
- `crates/dawsu-hitsounding` — domain rules, cross-diff hit matching, copy planning, volume envelopes, diagnostics.
- `crates/dawsu-keysounding` — piano roll domain, MIDI alignment, polyphony/overlap trimming, keysound export.
- `crates/dawsu-audio` — lock-free real-time DSP, sample-accurate scheduling, device streaming.
- `crates/dawsu-audio-instruments` — VST3 / SF2 / SFZ hosting, SHM audio (`native/vst3-host`), offline bouncing.
- `crates/dawsu-osu-format` — byte-faithful `.osu` AST parser/serializer (v3–v14 & v128) and `.osz` I/O.
- `crates/dawsu-stems` — local stem separation listening aid (`+ Stem` / `T` flip).
- `crates/dawsu-graph` / `crates/dawsu-graph-audio` — graph runtime and offline audio/detection recipes.
- `crates/dawsu-songs` / `crates/dawsu-media-pool` — Songs indexing and sample library metadata cache.
- `crates/dawsu-export` / `crates/dawsu-updater` — export packaging and SemVer self-updater.
- `crates/dawsu-test-support` — shared test fixtures and deterministic test helpers.

## Build and verification

```powershell
cargo test --workspace --locked
cargo check --workspace --no-default-features
cargo clippy --workspace --all-targets -- -D warnings
node --test tools/verify-handoff.test.mjs tools/mv-oracle/oracle.test.mjs
```

One-command handoff gate: `node tools/verify-handoff.mjs --auto`.
