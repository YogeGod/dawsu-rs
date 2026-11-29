# Handoff: dawsu! to a pure Rust app

Where it stands (2026-11-30): waves 0, 1 and 2 are done; stopped for Yoge's go-ahead (ADR-007).
- W0: dawsu-native opens a map and plays; the view snapshot is shared (`dawsu_application::view`); dawsu!'s theme.
- W1: bar ruler, song row and overview; transport and go-to-time; lane headers with mute and solo.
- W2: editing through the editor's own tools, snap and keymap; the Inspector; the menu bar and the Ctrl+K palette; the samples browser.

Next: wave 3, modes (MAP.md): W3-1 Drums view with the drum instrument slot and Drum Map Setup, W3-2 Keysounds (piano roll, tracks, typing, chord resolver), W3-3 the mixer and FX.
Draft PR: https://github.com/YogeGod/dawsu-rs/pull/171 (not for merging until the native app covers every feature).

Build and run (own target dir; never share it with another worktree):

    CARGO_TARGET_DIR=<worktree>/target cargo run -p dawsu-native -- "<path to a .osu>"

Screenshots of an egui window: capture the desktop region (`gdigrab -i desktop` with the window's
client rect), not `gdigrab -i title=...`, which can return stale frames for GPU-drawn windows.

Load the `rust-anything` skill for logic modules (it ports `ui/src/lib` code inside the wave that
needs it) and read MAP.md before claiming a unit.
