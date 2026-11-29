# Handoff: dawsu! to a pure Rust app

Where it stands (2026-11-29): the plan is settled ([DECISIONS.md](DECISIONS.md), ADR-001 to
ADR-007) and wave 0 has started. W0-1 is done: `apps/native` (dawsu-native, eframe 0.37) opens a
map, draws its hitsound lanes and hits, seeks on click and plays with Space. See [MAP.md](MAP.md)
for every unit and its state.

Next unit: W0-2, the shared view model (`crates/dawsu-view`), so the native app gets the same lane
grouping, names and scene data as the Tauri app. Then W0-3 (theme), then stop for Yoge's go-ahead
(ADR-007: after each wave).

Build and run (own target dir; never share it with another worktree):

    CARGO_TARGET_DIR=<worktree>/target cargo run -p dawsu-native -- "<path to a .osu>"

Screenshots of an egui window: capture the desktop region (`gdigrab -i desktop` with the window's
client rect), not `gdigrab -i title=...`, which can return stale frames for GPU-drawn windows.

Load the `rust-anything` skill for logic modules (it ports `ui/src/lib` code inside the wave that
needs it) and read MAP.md before claiming a unit.
