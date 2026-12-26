# Product

<!-- impeccable:product-schema 1 -->

## Platform

Pure-Rust desktop application built with `eframe`/`egui` (`0.37.0`, `wgpu`) over a Rust workspace (`crates/`, plus `apps/native` and `apps/ui-workbench`) and a native C++17 VST3 host sidecar (`native/vst3-host` on Windows). Windows (x64) is built, packaged (per-user setup installer and portable ZIP), and verified via automated Rust and headless UI checks plus manual copied-map checks; GitHub Actions also tests and packages Linux (`x64`, without third-party VST3 hosting). macOS builds are paused; the last ones are in 2.1. Checks on real Linux and macOS computers are open.

## Users

osu! mappers editing hitsounds across difficulties, authoring custom drum kits, and composing melodic keysounds aligned to gameplay objects (osu!standard primary; osu!mania difficulties can be imported as keysounds).

## Product Purpose

Edit, audition, share across difficulties, verify, and safely export osu! map audio in a familiar dark DAW-style arrangement while matching osu!lazer timing, slider, combo, and format semantics.

Shipped in `v2.5.0-beta.3` (and current `main`):

- **Hitsounds:** a timeline with one lane per sound, slider body and tick sounds, a volume lane, live recording from keys or MIDI, a sample editor (trim, pitch and stretch, 4-band EQ, compressor, two layers), the map preview and the read-only Mapset Overview.
- **Mapset work:** Shared Base across difficulties, reusable sound sets, Ranking Criteria and sample checks, and an Export window that shows the result of each difficulty before it writes.
- **Drums and keysounds:** a Drums view with drum maps, a piano roll with `.sf2`/`.sfz` and VST3 instruments (VST3 on Windows only), a Mixer with VST3 effects, and drum stem separation as a listening aid only: dawsu! never places hits automatically (osu! Ranking Criteria).

Every feature with its status is in [FEATURE-COVERAGE.md](FEATURE-COVERAGE.md); the overview for mappers is the [README](../README.md).

Still open:

- Third-party VST3 plugin hosting on macOS and Linux.
- Licensed starter sound packs and online map search.
- Physical macOS/Linux runtime & audio verification, plus formal human ear & feel listening checks.

## Stack

- **Workspace crates (`crates/`):** listed by layer in [code-tour.md](code-tour.md#the-crates-from-the-bottom-up). `dawsu-test-support` is for tests only and never shipped; `dawsu-test-helper` (the [GUI Test Helper](wiki/GUI-Test-Helper.md)) is in test and beta builds.
- **Desktop apps (`apps/` — 2 binaries) & sidecar:** `apps/native` (`dawsu-native`, pure-Rust `eframe`/`egui` `0.37.0`, `rfd`, `image`, O(1) `ViewStateToken` + direct `SceneSnapshot`), `apps/ui-workbench` (zero-audio visual fixture harness), and `native/vst3-host` (C++17 VST3 sidecar built against Steinberg VST 3 SDK).
- **Oracles:** `tools/lazer-oracle` pinning osu!lazer (`ppy.osu.Game` `2026.1026.0`, `.NET 10`) as the behavioural reference, and `tools/mv-oracle` for Mapset Verifier checks.

## Operating Context

Repository rules and architecture invariants live in [AGENTS.md](../AGENTS.md), the visual system in [DESIGN.md](DESIGN.md), capability coverage in [FEATURE-COVERAGE.md](FEATURE-COVERAGE.md), user guides in [docs/wiki/](wiki/), and optional machine-local paths in gitignored `AGENTS.local.md`. Validation uses copied maps or `tests/fixtures/` only and never modifies original mapsets, sample banks, or plug-in installations.

## Product Principles

- Real map data and working actions are the product.
- Preserve untouched map bytes and newer external edits.
- Keep the familiar arrangement and precise editing semantics, without automated hitsound placement.
- Report physical audio and manual proof separately from automated tests.

## Evidence on Hand

One-command verification gate (`node tools/verify-handoff.mjs`) runs `cargo fmt --all -- --check`, zero-warning Clippy (`cargo clippy --workspace --all-targets --locked -- -D warnings`), full workspace tests (`cargo test --workspace --locked`, including 51 headless `egui_kittest` smoke modules in `apps/native/src/smoke_tests/`), `dawsu-native` builds (default and `--no-default-features`), and Node tool tests, complemented by multi-platform CI (`checks.yml`, `release.yml`) and pinned `tools/lazer-oracle` fixtures. Real OS window, picker, audio output, third-party VST3/MIDI hardware, and physical macOS/Linux runtime checks remain tracked separately as manual checks and are not claimed by automated tests.
