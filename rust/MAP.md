# MAP: dawsu! Pure-Rust Migration Log (Completed)

> **Status (2026-12-03):** Migration completed and shipped in `v1.6.0-alpha.1` (`apps/native` sole frontend). For the active plan see `now.md` in the design vault; for how the code fits together today see [docs/code-tour.md](../docs/code-tour.md).

Goal (historical): `apps/native` (egui) replaces the legacy frontend. Decisions: [DECISIONS.md](DECISIONS.md) (ADR-001 to ADR-007).

The units W0-1 to W5-2, which comments in the code still name, with their test results: this file at commit edda3c21.
The test matrix is `rust/TESTS.md` at that commit. The pictures (`rust/screens/`) are in the commit before `daabcdb3`.

## Wave 5: parity and cutover

| Unit | What | State |
| --- | --- | --- |
| W5-3 | Cutover (Yoge decides), then delete `apps/tauri/ui` and the Tauri shell | done 2026-12-01: moved `crash.rs`, `updater.rs`, `icons/` (`icon.png`, `icon.ico`), fonts (`Inter-Variable.ttf`, `RobotoMono-Regular.ttf`, plus OFL license files), and `tokens.css` into `apps/native/`; deleted `apps/tauri/` (Tauri shell + Svelte UI); updated root `Cargo.toml` (`default-members = ["apps/native"]`), `Cargo.lock` (−2,566 lines, all Tauri/WebView2/wry/webkit crates removed), `crates/dawsu-application/tests/architecture.rs` (Layer 7 UI → `apps/native`), `installer/dawsu.iss`, `tools/package-release.ps1` (native is now the default target), and `tools/bump-version.ps1`. Visual parity pass Looks 12–15 completed (Start screen chrome/cards, shared `chrome::modal_frame` + Palette + Quick Start, docked timeline Mixer with 84 px strips & live stereo/phase Master card, Keysounds ribbon/track list/sticky gold Generate footer, selected-lane highlighting + red problem-hit rings + `Map preview` grip + header `map_chip`/transport anti-overlap fix; see [LOOK.md](LOOK.md)). Verified: full workspace `cargo test --workspace --locked` green, `cargo clippy --workspace --all-targets --locked -- -D warnings` 0 warnings. |

## Logic modules through rust-anything

W0-3's `volume_colour` was the first: its 101 recorded cases come from running the JS original with Node, the same proof `rust-anything record` gives, at function size (the tool's units are whole directories).

`rust-anything` treats `ui/src/lib` as one 6.6k-line unit marked "keep". Its pure logic is ported
inside the wave that first needs it, with recorded cases from the JS where a function has no DOM
dependency (ADR-006).

## Out of scope

- The C++ VST3 host (ADR-004).
- `tools/everyday-check`: it tested the Tauri app and retired with it. `tools/mv-oracle` stays live: `crates/dawsu-application/tests/it/mv_cases.rs` feeds it.
