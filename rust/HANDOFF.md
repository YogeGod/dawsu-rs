# Handoff: dawsu! to a pure Rust app

Where it stands (2026-11-29): waves 0 and 1 are done; stopped for Yoge's go-ahead (ADR-007).
- W0: dawsu-native opens a map and plays; the view snapshot is shared (`dawsu_application::view`); dawsu!'s theme.
- W1-1: bar ruler, song row (waveform, objects), overview strip.
- W1-2: transport bar and go-to-time readout.
- W1-3: lane headers in sample-set folders, lane names as the Tauri app gives them, mute and solo.

Next: wave 2, editing (MAP.md): W2-1 tools (select, draw, erase, snap), W2-2 the Inspector, W2-3 menus and the command palette, W2-4 the browser panel.

Build and run (own target dir; never share it with another worktree):

    CARGO_TARGET_DIR=<worktree>/target cargo run -p dawsu-native -- "<path to a .osu>"

Screenshots of an egui window: capture the desktop region (`gdigrab -i desktop` with the window's
client rect), not `gdigrab -i title=...`, which can return stale frames for GPU-drawn windows.

Load the `rust-anything` skill for logic modules (it ports `ui/src/lib` code inside the wave that
needs it) and read MAP.md before claiming a unit.
