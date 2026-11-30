# MAP: dawsu! to a pure Rust app

Goal: `apps/native` (egui) does everything the Tauri app does; then Yoge decides the cutover and
the Svelte/JS frontend is deleted. Decisions: [DECISIONS.md](DECISIONS.md) (ADR-001 to ADR-007).
Inventory and risks from `rust-anything analyze`: [research/analyze-2026-11-29.md](research/analyze-2026-11-29.md).

A session claims one unit before it starts (`claimed by <session> <date>`), and marks it `done`
with its test and screenshot results. Stop after each wave (ADR-007).

## Wave 0: foundation

| Unit | What | State |
| --- | --- | --- |
| W0-1 | `apps/native` shell: eframe window, opens a .osu with `dawsu-application`, draws the hitsound lanes and hits read-only on a scrollable, zoomable timeline, Space plays and stops | done 2026-11-29: `cargo test -p dawsu-native` 2/2, clippy `-D warnings` clean; live on Plini - Pan: lanes and hits match the Tauri app, click seeks, Space plays with sound ([screens/w0-1-side-by-side.png](screens/w0-1-side-by-side.png)) |
| W0-2 | Shared view model: the scene snapshot (`SceneSnapshot`, `ViewSnapshot`, `snapshot_view`) and the recent-maps meta moved from `apps/tauri/src/scene.rs` into `dawsu_application::view` (the existing shared crate, beside `presentation`; most of the rest was already shared since Slice 0), plus `image_data_url` into `dawsu_application::skin_textures`. The Tauri crate re-exports them and keeps its IPC telemetry push | done 2026-11-29: 842 lines moved, no behaviour change: `cargo test -p dawsu-tauri` 116 passed, `-p dawsu-application` 581 passed, clippy `-D warnings` clean on all three crates; dawsu-native now reads its rows from the shared scene (same rows, tests 2/2, same screen) |
| W0-3 | Theme: dawsu!'s palette, sizes and fonts (Inter, Roboto Mono) as an egui style (`apps/native/src/theme.rs`), and hit diamonds in their volume colour (`volumePalette` of `editor/helpers.js` ported to Rust; muted hits grey) | done 2026-11-29: palette test parses tokens.css (24 tokens equal); volume colours equal the JS at all 101 volumes (recorded with Node); clippy `-D warnings` clean on dawsu-native, dawsu-application, dawsu-tauri; tests: native 4/4, tauri 116/116 ([screens/w0-3-side-by-side.png](screens/w0-3-side-by-side.png)) |

## Wave 1: the timeline

| Unit | What | State |
| --- | --- | --- |
| W1-1 | Timeline painter: ruler, grid and snap lines, lanes, hits, waveform, playhead, objects overview (from `editor/canvas.js`, `lib/view.js`, `lib/rollPaint.js`) | done 2026-11-29: bar/beat ruler (the tempo map's `ruler_ticks`, bars from `editor_bar_at`), song row (waveform, circles, slider bodies and spinners), overview strip (moments in `overviewVolumeHex`'s bands; a click moves the view). Tests 7/7 (ticks and bar numbers on a 120 BPM map, song row objects and moments, overview bands at their JS edges); clippy clean ([screens/w1-1-side-by-side.png](screens/w1-1-side-by-side.png)). Left for later: combo numbers and colours on the circles, the waveform's low/mid/high colours |
| W1-2 | Transport bar: play, stop, loop, time, BPM, go to time | done 2026-11-29: first/last, cycle, stop, play through the command catalogue (`app.command`, as the Tauri keys and menus run them); the time readout (click, type, Enter) with `clock` and `parseTime` ported from `lib/transport.js` (35 cases recorded from the JS, quirks kept); bar.beat, BPM and meter from the shared `musical_position_text`; the view follows a jump. Tests 9/9; at 2:20.120 the ruler shows bars 78-81 where the Tauri app does ([screens/w1-2-side-by-side.png](screens/w1-2-side-by-side.png)). Drawn icons (gap fill 2026-11-30). Left: MIDI record (with W3-2 keysounds) |
| W1-3 | Lane headers: mute, solo, names, folders, height | done 2026-11-29: sample-set folders in the mapper's folder order with lane counts, lanes named and tagged as the Tauri headers do (`laneSound`, `mixSampleName` ported; 13 cases recorded by running `editor/lanes.js` in Node), the mapper's own lane names, mute and solo through `Application::mute`/`solo` (muted lanes grey). Tests 12/12; clippy clean ([screens/w1-3-side-by-side.png](screens/w1-3-side-by-side.png), [screens/w1-3-mute.png](screens/w1-3-mute.png)). Left: numbered-layer families folding under their main lane, collapsing folders, lane heights, add/delete lane (lane colours done in the second gap fill: `lib/colour.js` ported, 254 cases recorded with Node all equal; headers in the lane's shades with its strip, rows tinted 8 %/16 %, Ctrl+wheel on a header cycles the swatches; [screens/gaps-lane-colours.png](screens/gaps-lane-colours.png)), the 'Show default lanes' row |

## Wave 2: editing

| Unit | What | State |
| --- | --- | --- |
| W2-1 | Tools: select, draw, erase, quasimodes, snap (from `lib/quasimode.js`, `lib/tools.js`) | done 2026-11-30: tool pills (Select, Range, Draw, Erase), Snap on/off, divisor and Objects mode; presses, moves and releases on the lanes go to the editor's own tools (`Application::pointer_in_view`, as the Tauri canvas sends them); keys run the editor's keymap (`Application::key`: tool keys, Ctrl+Z, Delete...); selected hits drawn with the selection ring; lanes re-read when `view_state_token` changes. Tests 14/14 (Draw places a hit snapped to 1/4, Erase removes it; key mapping); clippy clean; live: key 3 picks Draw, a click toggles the hit under Objects snap, Ctrl+Z undoes ([screens/w2-1-draw-undo.png](screens/w2-1-draw-undo.png)). Gap fill 2026-11-30: all seven tool pills (Grab, Mute, Ramp added), the volume lane (bars coloured by volume, a click or drag sets one moment's volume as one undo step, Ramp or Shift draws a ramp through the value-lane pointer surface); test: a ramp over three hits gives 100/60/20; live ramp drag over a bar ([screens/gaps-ramp-lane.png](screens/gaps-ramp-lane.png)). Second gap fill 2026-11-30: the box-select (and Range) rectangle while the editor's tool shows a marquee, the Tauri pointer's row rule (a drag clamps to the first or last lane and keeps the last lane it crossed on a folder row; only Select and Range start on empty space), tool cursors (Select arrow, Grab hand, the rest a crosshair: egui has no image cursors for Draw's pencil and Erase's eraser); live: a box over 10 hits selects them ([screens/gaps-box-select.png](screens/gaps-box-select.png)). Left: Draw and Erase image cursors |
| W2-2 | Inspector: selection, lane, difficulty, bookmarks, map preview | done 2026-11-30: Selection (summary with the selected lanes, start time that moves the selection, volume range with the slider and -5/+5, audition, sample set, additions, the object, Duplicate, Delete; insert volume when nothing is selected), Difficulty (coverage, the mapset's difficulties to switch to), Bookmarks (go to, add at the playhead), all through the Tauri Inspector's own `Application` calls; the scene is built once per view state and shared. Tests 15/15; clippy clean; live: a box selection of 10 hits shows in the Inspector, -5 takes them from 80% to 75% and Ctrl+Z back ([screens/w2-2-selection.png](screens/w2-2-selection.png), [screens/w2-2-volume-undo.png](screens/w2-2-volume-undo.png)). Lane section added in the gap fill (the active lane, picked by its name: mute, solo, audition, replace sample). The Lane section's colour (72 swatches, a custom colour, Clear colour; saved with the session as the Tauri dialog does; [screens/gaps-colour-menu.png](screens/gaps-colour-menu.png)) came in the second gap fill. Left: undo of lane colours (the Tauri app keeps its own colour undo stack), map preview, rhythm gallery, change-volume form, slider-body controls |
| W2-3 | Menus, command palette, key presets (from `lib/commands.js`, `lib/commandPalette.js`) | done 2026-11-30: the menu bar row for row (`menus_data.rs` generated from `commands.js` with Node; rows naming a catalogue command run it with the keymap's shortcut, rows whose Tauri version opens a JS flow stay off and say so); the command palette on Ctrl+K with `scoreMatch` ported (360 cases recorded from the JS, all equal); key presets come with the editor's keymap (W2-1). Tests 18/18 (every menu command is in the catalogue); clippy clean ([screens/w2-3-menu-palette.png](screens/w2-3-menu-palette.png)). Left: the JS-flow rows (dialogs, Preferences, Export...) as their screens are ported; the palette's recent commands and enabled rules |
| W2-4 | Browser panel: mapset and library samples | done 2026-11-30: Mapset tab (the lanes' sample files, a click auditions), Library tab (the hitsound library folder by folder through `library::Location`, choose the folder when none is set, a click auditions, + Add as lane), search; sorted as `byFolderThenName` sorts (recorded with Node; ASCII names equal, accented names differ from ICU and are noted in the code). Tests 19/19; clippy clean ([screens/w2-4-browser.png](screens/w2-4-browser.png)). Left: the sample category chips, the preview outline, drag-and-drop onto lanes, "Use in <lane>" |

## Wave 3: modes

| Unit | What | State |
| --- | --- | --- |
| W3-1 | Drums view, drum instrument slot (piano icon + list + Edit instrument), Drum Map Setup | done 2026-11-30: the Hitsounds / Drums switch (Drums again opens Drum Map Setup); the drum rows drawn from the backend's `drum_view` (`build_decorated_view`, as the Tauri `decorate` does; the scene is rebuilt when the drum view's revision changes): one row per drum with its lanes' hits, name-only rows for drums with no lane, a drum row's M/S mute its lanes together (`presentation::mix_lanes`); the instrument slot (drawn piano icon, Built-in kits, scanned VST3 instruments, Scan VST3 on the backend's scan thread, Drum Map…) with the Edit icon beside it (`open_drum_vst_editor`); Drum Map Setup (presets, Open .dawsudrum, each row's lane, order, MIDI note and audition, auto-detect, hide unassigned) and the Drum Map Editor (note labels, Test, choke groups, Import, Save .dawsudrum). `drumRowToMidiNote`, `formatHostLatency`, `formatMidiNoteLabel`, `formatChokeGroup`, `groupDrumPresets` ported (129 cases recorded with Node, all equal; `drumRowToMidiNote`'s regexes hand-ported, no regex crate). Tests 26/26: the drum rows equal the backend's in order and name with merged hits, off shows the lanes as before, Draw on a drum row lands on its lane and Undo removes it; clippy clean. Live on Plini - Pan: the same rows (Snare, Open Hat) as the Tauri Drums view ([screens/w3-1-side-by-side.png](screens/w3-1-side-by-side.png), [screens/w3-1-instrument-slot.png](screens/w3-1-instrument-slot.png), [screens/w3-1-drum-map-setup.png](screens/w3-1-drum-map-setup.png), [screens/w3-1-drum-map-editor.png](screens/w3-1-drum-map-editor.png)). Left: loading a VST3 is not live-checked (no plug-in scan was run under the test profile; the slot lists scanned instruments only), and it loads on the UI thread; VST3 Settings & State and Bounce VST3 Kit (W4-4); MIDI Learn (needs MIDI input); the 'Auto-detected kit · Setup…' and 'Show unassigned rows' rows under the drums; dragging rows to reorder (the arrows do it) |
| W3-2 | Keysounds: piano roll, tracks, typing, chord resolver | in progress. Slice 1-2 done 2026-11-30: the Keysounds mode button; the roll under the editor's ruler and time axis (rows, black and out-of-scale rows, the grid, object lines, ghost notes, notes in their velocity colour, grey and hollow by Generate's sync, the selected note on top, Draw's landing outline, Erase's red tint, the empty-track hint), the key column (a press auditions), the track list (select, mute, solo, Add track, Import .mid), the velocity lane (a bar per note; a drag sets its velocity); Draw places with the editor's Snap, Select moves and resizes, Alt or double-click places, Erase and right-click delete, wheel scrolls pitch and Ctrl+Shift+wheel sets the row height; Ctrl+Z/Y undo the keysound edits; all through `Application::keysounds_action`, the summary cached and replaced by each answer. `lib/midi.js`, `rollPaint.js`, `rollSnap.js` and `keysounds.js` helpers ported (1,299 cases recorded with Node, all equal). Tests 30/30; live on a scratch copy of Plini - Pan: a track, three notes drawn, one moved, a velocity dragged and undone ([screens/w3-2-roll-edit.png](screens/w3-2-roll-edit.png), [screens/w3-2-velocity-undo.png](screens/w3-2-velocity-undo.png)). Slices 3-4 done 2026-11-30: the Shift+drag velocity ramp (Alt eases in, Ctrl eases out, the wheel bends it; `sampleVelocityRamp`, `rampCurve`, `rampMove`, `rampBend` ported, 156 cases recorded with Node, all equal); the Inspector's Keysounds section in Selection's place: the track, its instrument slot (piano icon, the scanned VST3 instruments, Load SFZ / SF2, Scan VST3 on the backend's scan thread) with Edit beside it (`open_editor`), the SoundFont preset, Delete track, the host status line (`keysoundsStatus`), Snap to grid, Trim overlaps, Strum, Humanise, Sync to objects, Transpose, the scale root, scale and fold, Save and Open keysound project (the Tauri File menu has these). Tests 32/32; live: a ramp over two notes and Transpose +1 twice ([screens/w3-2-inspector-ramp.png](screens/w3-2-inspector-ramp.png), [screens/w3-2-transpose.png](screens/w3-2-transpose.png)). Left: musical typing, the chord resolver, loading a VST3 or SoundFont (not live-checked: no plug-in scan under the test profile), Generate and its bounce (W4-4) |
| W3-3 | Mixer and FX | open |

## Wave 4: windows and dialogs

| Unit | What | State |
| --- | --- | --- |
| W4-1 | Save review, export window | open |
| W4-2 | Drum hit detection window, AI stem separation | open |
| W4-3 | Node graph window | open |
| W4-4 | Bounce dialogs (VST3 kit, keysounds), preferences, start screen, quick start | open |

## Wave 5: parity and cutover

| Unit | What | State |
| --- | --- | --- |
| W5-1 | Every UI test ported and green; side-by-side screenshot review of every screen | open |
| W5-2 | Packaging, updater, crash reporting for the native binary | open |
| W5-3 | Cutover (Yoge decides), then delete `apps/tauri/ui` and the Tauri shell | open |

## Logic modules through rust-anything

W0-3's `volume_colour` was the first: its 101 recorded cases come from running the JS original with Node, the same proof `rust-anything record` gives, at function size (the tool's units are whole directories).

`rust-anything` treats `ui/src/lib` as one 6.6k-line unit marked "keep". Its pure logic is ported
inside the wave that first needs it, with recorded cases from the JS where a function has no DOM
dependency (ADR-006).

## Out of scope

- The C++ VST3 host (ADR-004).
- `tools/` test harness scripts (everyday-check, mv-oracle): they test the Tauri app and retire with it.

## Open questions

