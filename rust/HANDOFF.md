# Handoff: dawsu! to a pure Rust app

Where it stands (2026-11-30): waves 0 to 4 are done (wave 4 ran as a chain, W4-1 to W4-4); stopped for Yoge's go-ahead on wave 5.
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

Long jobs (branch `claude/native-editor-thread`, plan docs/plans/2026-11-30-native-editor-thread.md): the app is `Arc<Mutex<Application>>`; `ui()` locks it each frame. `jobs.rs` runs a render or a plug-in load on its own thread with the lock held, names it in the busy slot (the UI draws the busy screen, with Cancel for renders, instead of touching the app) and answers through `Pending`. A window keeps its `Pending` and applies the answer when it arrives: the bounce dialogs, Generate [Keysounds], VST3 Settings, the drum instrument slot, a keysound track's VST3 or SoundFont, and the Mixer's Add FX.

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
