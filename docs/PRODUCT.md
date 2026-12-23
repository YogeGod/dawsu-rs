# Product

<!-- impeccable:product-schema 1 -->

## Platform

Pure-Rust desktop application built with `eframe`/`egui` (`0.37.0`, `wgpu`) over an 18-crate Rust workspace (`crates/`, plus `apps/native` and `apps/ui-workbench`) and a native C++17 VST3 host sidecar (`native/vst3-host` on Windows). Windows (x64) is built, packaged (per-user setup installer and portable ZIP), and verified via automated Rust and headless UI checks plus manual copied-map checks; GitHub Actions CI and release workflows also build and package macOS (`arm64`/`x64` `.app`) and Linux (`x64`) release bundles (without third-party VST3 hosting), with physical macOS/Linux runtime verification open.

## Users

osu! mappers editing hitsounds across difficulties, authoring custom drum kits, and composing melodic keysounds aligned to gameplay objects (osu!standard primary; osu!mania difficulties can be imported as keysounds).

## Product Purpose

Edit, audition, share across difficulties, verify, and safely export osu! map audio in a familiar dark DAW-style arrangement while matching osu!lazer timing, slider, combo, and format semantics.

Shipped in `v2.4.0-beta.1` (and current `main`):

- **Hitsound timeline & overview:** 3-path mapset intake, built-in practice mapset, OS drag-and-drop (`.osu`, `.osz`, mapset folders, audio files), fast `osu!.db`-cached Songs browser, seven editing tools, **Default hitsounding mode** (strictly within osu!'s 12 built-in skin sounds, zero custom mixes, auto Volume Line + Default osu! kit sync), **direct slider body / whistle / tick editing** (zoomed tick dots, right-click popover, Inspector mirror), **Volume Controller `Per-note | Line` toggle** (snapping to unsnapped objects too), multi-lane drag-to-reorder, colorable & smoothly moveable sample-set folders, multi-file selection across Media Browser/Add lane/Place sound set/pickers, Palette C mode tabs + clickable Home logo, playhead hit lighting, type-to-filter dropdowns, `Focus` and `Studio` workspace toolbar presets, grouped menus and Drum VST3 `Kit ▾` menu, live tap recording (`A–;` when armed, Musical Typing `Alt+K`, hardware MIDI), **0 ms osu! BASS-matched MP3/Ogg audio sync** (+ live `cpal` latency tracking), pitch-preserving playback speed (`25%`–`150%`), **Skin sounds only** auditioning, `Ctrl+G` jump and modding timestamp copy (`00:42:123 (1,2) -`), **What plays here?** resolved playback summary, 1-click **Mute empty slider ends**, docked/detached **Map preview** (smooth rounded sliders + playback-only preview skin hitsounds), and read-only **Mapset Overview** (`F2`).
- **Built-in Sample Editor (`dawsu-sample-editor`, Phases 1–3):** Non-destructive sample editing from lane right-click, Inspector, or Media Browser — Trim/Crop, zero-crossing snap, remove leading silence, reverse, DC-offset removal, Fade-In/Out, Peak & `-0.3 dBTP` True-Peak normalize, safety limiter, Pitch & Time Stretch (`-24..+24` st + cents, `0.25x..4.0x`), 12 dB/oct HP/LP filters, 3-band EQ, Transient Punch shaper, single-band Compressor with live GR meter, **Layer B** two-sample layering (`-100..+100 ms` offset, polarity invert `Ø`, independent M/S, aligned waveform overlay), RC health badges, and Undo-backed bounce/replace/save.
- **Shared Base & Sound Sets:** Shared Base Layer across difficulties with async scan caching, live `Matched / Empty / Orphaned` counts, Sets-merged markers, Reference Guide, non-destructive per-difficulty lane rules, green-line-only volume curves, and reusable `.dawsuset` sound-set library and placement workflows.
- **Export window & `.osz` output:** One row per difficulty with its hit counts, a small timeline of those hits, `Listen` auditioning, line-by-line `.osu` diff, default-sound copy prompts, default-skin fallback skip & compatible per-role custom-index packing (`#262`), safe re-saving over existing `+6 ms` restoring green lines (`#132`), `StackLeniency: 0` on generated HS diffs, Bancho `.osz` upload-size budget bar, Ranking Criteria sample checks and auto-fix, 4-part pre-write read-back verification, safe stale-mix cleanup, and `File › Export .osz…`.
- **Drums, Mixer FX & Stems:** **Drums** view with 11 built-in drum map presets, `.drm`/`.nka`/`.dawsudrum` import, live VST3 drum instrument hosting (Windows) with interactive **Rebuild from instrument** (including Cradle/GGD state parsing), two-pane VST3 Sample Editor with velocity-tier kit bounce, bottom **Volume / Mixer** panel with live meters and per-strip VST3 insert effects (weighted-DAG PDC, A/B bank, single-window swap + pin), and optional on-demand local CPU HT-Demucs drum stem separation (listening aid only — dawsu! never places hits automatically, respecting osu! Ranking Criteria).
- **Keysounds, osu! Link & Reliability:** Inline **Keysounds** Piano Roll with Cubase Key Editor tools (`2` Scissor split, `3` Pencil draw, sustained held typing notes, growing Tap Recording bars, 1024 px ribbon instrument well with `Alt+K` 1-octave scale piano, Shared Base bar, **Export to Hitsounds**), pure-Rust `.sf2`/`.sfz` sampler + VST3 (Windows) + live MIDI recording + sustain pedal (CC64) + chord checks, osu!stable and osu!lazer client link + live reload (`SelectedLanes` sync, `#146`) + reload-after-Save, crash recovery/autosave/logging, and SHA-256 verified GitHub Releases auto-updates.

Still open:

- Wiring the existing cross-difficulty integrity engine (`dawsu-hitsounding::integrity`) into Mapset Overview health badges and Import Master HS.
- Live pre-modding Ranking Criteria diagnostics and a Mapset Verifier loopback trigger in the Difficulty panel.
- Third-party VST3 plugin hosting on macOS and Linux.
- Licensed starter sound packs and online map search.
- Physical macOS/Linux runtime & audio verification, plus formal human ear & feel listening checks.

## Stack

- **Workspace crates (`crates/` — 19 crates):**
  - *Foundation & osu! adapters:* `dawsu-foundation` (stdlib only, zero third-party deps), `dawsu-osu-format`, `dawsu-songs`.
  - *Domain:* `dawsu-hitsounding`, `dawsu-keysounding`.
  - *Engines:* `dawsu-audio` (`cpal`, `symphonia`, `signalsmith-stretch`), `dawsu-export` (`vorbis_rs`), `dawsu-audio-instruments` (`midir`, `.sf2`/`.sfz`, Protocol v4 VST3 host client), `dawsu-stems` (optional on-demand local CPU `ort` ONNX stems), `dawsu-media-pool`, `dawsu-sound-sets`, `dawsu-sample-analysis`, `dawsu-sample-editor`, `dawsu-updater` (`reqwest`, `sha2`).
  - *Editing & orchestration:* `dawsu-editor`, `dawsu-editor-composer`, `dawsu-application` (thin orchestrator owning session state, async jobs, `ViewStateToken`, and command dispatch), plus `dawsu-test-support` and `dawsu-test-helper` (the [GUI Test Helper](wiki/GUI-Test-Helper.md): test builds only, never in a release).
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

One-command verification gate (`node tools/verify-handoff.mjs --auto`) runs `cargo fmt --all -- --check`, zero-warning Clippy (`cargo clippy --workspace --all-targets --locked -- -D warnings`), full workspace tests (`cargo test --workspace --locked`, including 51 headless `egui_kittest` smoke modules in `apps/native/src/smoke_tests/`), `dawsu-native` builds (default and `--no-default-features`), and Node tool tests, complemented by multi-platform CI (`checks.yml`, `release.yml`) and pinned `tools/lazer-oracle` fixtures. Real OS window, picker, audio output, third-party VST3/MIDI hardware, and physical macOS/Linux runtime checks remain tracked separately as manual checks and are not claimed by automated tests.
