# Handoff: dawsu! to a pure Rust app

Where it stands (2026-11-29): wave 0 is done and stopped for Yoge's go-ahead (ADR-007).
- W0-1: `apps/native` (dawsu-native, eframe 0.37) opens a map, draws its hitsound lanes and hits, seeks on click, plays with Space.
- W0-2: the view snapshot lives in `dawsu_application::view`; both apps read it.
- W0-3: dawsu!'s palette, fonts and the volume colours of hit diamonds.

Next: wave 1 (MAP.md), starting with W1-1, the timeline painter (bar ruler from the timing points, waveform, objects row, overview), then W1-2 transport and W1-3 lane headers (which ports the lane display names from `editor/lanes.js`).

Build and run (own target dir; never share it with another worktree):

    CARGO_TARGET_DIR=<worktree>/target cargo run -p dawsu-native -- "<path to a .osu>"

Screenshots of an egui window: capture the desktop region (`gdigrab -i desktop` with the window's
client rect), not `gdigrab -i title=...`, which can return stale frames for GPU-drawn windows.

Load the `rust-anything` skill for logic modules (it ports `ui/src/lib` code inside the wave that
needs it) and read MAP.md before claiming a unit.
