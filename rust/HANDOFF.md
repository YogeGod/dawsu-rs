# Handoff: dawsu! to a pure Rust app

Where it stands (2026-12-01): waves 0 to 4, W5-1, W5-2, and full `origin/main` parity (PRs #172/#173/#174 + timeline/Mixer/Start/Shared Base/scale polish) are done (`0.2.0-alpha.1`, 130/130 tests, 0 clippy warnings, live 1600×900 screenshot `screens/w5-2-parity-polish.png`, `package-release.ps1 -Native` verified); stopped for Yoge's go-ahead on W5-3 (cutover and deleting `apps/tauri/ui` + Tauri shell).
- W0: dawsu-native opens a map and plays; the view snapshot is shared (`dawsu_application::view`); dawsu!'s theme.
- W1: bar ruler, song row and overview; transport and go-to-time; lane headers with mute and solo.
- W2: editing through the editor's own tools, snap and keymap; the Inspector; the menu bar and the Ctrl+K palette; the samples browser.

- W3-1: the Drums view from the backend's `drum_view` (native keeps a `DrumView` as the Tauri app does), the drum instrument slot with its Edit icon, Drum Map Setup and the Drum Map Editor.

- W3-2: Keysounds mode, the piano roll on the timeline (`roll.rs`) through the backend's `keysounds_action` JSON (`keysounds.rs` holds the summary model and the ported helpers; recorded cases in `apps/native/src/cases/keysounds.json`).

- W3-3: the Mixer tab (`mixer.rs`): buses, lane strips, master, faders and meters, a strip's VST3 inserts.

- W4-1: the editor's questions as dialogs (`prompts.rs`) and the Export window (`export.rs`).

- W4-2: the drum hit detection window (`drum_detect.rs`) and Separate drums (AI) (`stems.rs`); menu rows the native app answers itself are listed in `menus::WINDOWS`.

- W4-3: the node graph window (`graph_window.rs`) over the ported `node-graph.js` helpers (`node_graph.rs`).

- W4-4: the bounce dialogs and Generate [Keysounds] (`bounce.rs`), Preferences (`prefs.rs`), the start screen (`start.rs`), the Quick start tour (`quick_start.rs`).

Next: wave 5 (MAP.md); each unit's Left column lists what wave 4 left out.

Live checks: the VST3 host sidecar is not in this worktree; point `DAWSU_VST3_HOST` at
`E:\dawsu-build\vst3-host-build\bin\dawsu_vst3_host.exe`. A recent Tauri build for side-by-sides is
`E:\dawsu-build\wt\capture-v5\target\debug\dawsu-tauri.exe` (read-only; it opens maps through its
file dialog). Run both with `LOCALAPPDATA` set to a scratch folder, and kill `dawsu_vst3_host.exe` with
the apps, or the next build of the exe fails with "Access is denied". The VST3 scan is not kept between runs: Scan VST3 launches every installed plug-in (about 2.5 minutes here), so a live VST3 check costs one scan per launch.
Draft PR: https://github.com/YogeGod/dawsu-rs/pull/171 (not for merging until the native app covers every feature).

Build and run (own target dir; never share it with another worktree):

    CARGO_TARGET_DIR=<worktree>/target cargo run -p dawsu-native -- "<path to a .osu>"

Screenshots of an egui window: capture the desktop region (`gdigrab -i desktop` with the window's
client rect), not `gdigrab -i title=...`, which can return stale frames for GPU-drawn windows.

Load the `rust-anything` skill for logic modules (it ports `ui/src/lib` code inside the wave that
needs it) and read MAP.md before claiming a unit.
