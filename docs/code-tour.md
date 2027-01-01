# Code tour

Start here to read or change the code by hand. It shows how the parts fit and which file to open.
For what the app does, read [PRODUCT.md](PRODUCT.md). To build and test it, read
[DEVELOPMENT.md](DEVELOPMENT.md).

For unit tests, look under `tests/apps/gui/unit/` or `tests/crates/<package>/unit/` at the repository root. For example,
[`src/live_sync_merge.rs`](../crates/dawsu-application/src/live_sync_merge.rs) loads
[its tests](../tests/crates/dawsu-application/unit/live_sync_merge.rs) as a private module.

## The idea in short

One object, `Application` in [dawsu-application](../crates/dawsu-application/src/lib.rs), owns the
open map, the undo history, playback and the background jobs. The window in
[apps/gui](../apps/gui/src/lib.rs) calls its methods and draws a read-only picture of it.
Slow work runs on worker threads. `Application::poll` picks up most results at the start of each
frame; a few windows, such as the start screen and the browser, have a worker of their own. The
rules of osu! live in crates that know nothing about the window.

## What happens when you draw a hit

| Step | Where | What it does |
|---|---|---|
| 1 | [`timeline/pointer.rs`](../apps/gui/src/timeline/pointer.rs) `Action::Pointer` | Turns the mouse position into a time and a lane |
| 2 | [`editor_screen.rs`](../apps/gui/src/editor_screen.rs), then [`tools.rs`](../apps/gui/src/tools.rs) `pointer` | Hands the action to `Application::pointer_in_view` |
| 3 | [`app_editing/pointer.rs`](../crates/dawsu-application/src/app_editing/pointer.rs) `pointer_input` | Picks what the press works on: the lanes, the drum rows or the volume lane |
| 4 | [`dawsu-editor/src/tools.rs`](../crates/dawsu-editor/src/tools.rs) `ToolBox` | Runs the chosen tool (Draw, Select, Erase and so on) as down, moved, up |
| 5 | [`dawsu-editor-composer/src/tools.rs`](../crates/dawsu-editor-composer/src/tools.rs) `ToolTarget for Composer` | Adds the hit. Everything between `begin` and `commit` is one undo step |
| 6 | [`apps/gui/src/lib.rs`](../apps/gui/src/lib.rs) `draw_ui` and `sync_frame_scene` | Sees that `view_state_token` changed, takes a new `snapshot_native_scene`, and draws it |

Most keys and many menu items skip steps 1 to 4. They run a command from
[`commands.rs`](../crates/dawsu-application/src/commands.rs) through `Application::command` or
`Application::key`. [`frame_shortcuts.rs`](../apps/gui/src/frame_shortcuts.rs) routes keyboard input.
[`frame_menu.rs`](../apps/gui/src/frame_menu.rs) handles requests from [`menus.rs`](../apps/gui/src/menus.rs)
to open windows such as Export and Preferences. [`frame_windows.rs`](../apps/gui/src/frame_windows.rs)
draws those windows above the editor.

A new method on `Application` that changes something you can see must call `bump_view_revision`.
Without it the window keeps drawing the old picture.

## From a hit to a sound

**Playback.** `sync_audio` in [`app_playback.rs`](../crates/dawsu-application/src/app_playback.rs)
builds a list of sounds from the hits as they are now, saved or not. The list comes from
[`cue_schedule.rs`](../crates/dawsu-application/src/app_playback/cue_schedule.rs) and
[`cues.rs`](../crates/dawsu-hitsounding/src/cues.rs). [dawsu-audio](../crates/dawsu-audio/src/engine.rs)
plays it without knowing what a hit is.

**Save.**

1. `Application::save` in [`app_save_io/save.rs`](../crates/dawsu-application/src/app_save_io/save.rs)
   copies what it needs and starts a worker thread.
2. `prepare_save` in [`document/prepare.rs`](../crates/dawsu-application/src/document/prepare.rs)
   plans the whole write in memory.
3. [`compile.rs`](../crates/dawsu-hitsounding/src/compile.rs) turns the hits into sample sets,
   additions, custom indexes and green lines. It lists every moment osu! cannot store as drawn.
4. [`mixes/`](../crates/dawsu-application/src/mixes/mod.rs) renders new sample files for a
   moment that needs several sounds at once. What still cannot be written is left out by
   [`roll_back.rs`](../crates/dawsu-application/src/roll_back.rs) and kept in the project.
5. [`document/save.rs`](../crates/dawsu-application/src/document/save.rs) writes the samples and then
   the `.osu`, with a backup.
   [`export/transaction.rs`](../crates/dawsu-application/src/export/transaction.rs) keeps a journal
   around it and undoes the write when a part of it fails.

**Export** to the other difficulties shares the `mixes/` folder and the journal with Save, but has its
own plan, its own way into the mixing, and its own write step:

1. [`export/check.rs`](../crates/dawsu-application/src/export/check.rs) runs the check you see in
   the Export window.
2. [`output/plan.rs`](../crates/dawsu-application/src/output/plan.rs) plans every difficulty, with
   [`copy/target.rs`](../crates/dawsu-hitsounding/src/copy/target.rs) calling [`matching.rs`](../crates/dawsu-hitsounding/src/copy/matching.rs) to match hits by time.
3. [`output/left_out.rs`](../crates/dawsu-application/src/output/left_out.rs) keeps the old sound
   where a hit does not fit a difficulty.
4. [`output/execute.rs`](../crates/dawsu-application/src/output/execute.rs) writes the plan.

So Playback, Save and Export are three separate paths. When you change how sounds merge, check and
test all three.

**Opening a map** is the way back:
[`decompile.rs`](../crates/dawsu-hitsounding/src/decompile.rs) turns the `.osu` into lanes and hits,
with [`rules.rs`](../crates/dawsu-hitsounding/src/rules.rs) answering what osu! plays at each point.

## To change this, open that

| On screen | Open |
|---|---|
| Start screen | [`start.rs`](../apps/gui/src/start.rs) |
| Menus, command palette (Ctrl+K) | [`menus_data.rs`](../apps/gui/src/menus_data.rs), [`menus.rs`](../apps/gui/src/menus.rs), [`palette.rs`](../apps/gui/src/palette.rs) |
| Timeline layout, zoom and scrolling | [`timeline.rs`](../apps/gui/src/timeline.rs), [`timeline/navigation.rs`](../apps/gui/src/timeline/navigation.rs) |
| Timeline clicks and drags | [`timeline/pointer.rs`](../apps/gui/src/timeline/pointer.rs), [`tools.rs`](../apps/gui/src/tools.rs) |
| Timeline drawing | [`timeline/paint.rs`](../apps/gui/src/timeline/paint.rs), [`timeline/paint_rows.rs`](../apps/gui/src/timeline/paint_rows.rs), [`timeline_paint.rs`](../apps/gui/src/timeline_paint.rs), [`hit_paint.rs`](../apps/gui/src/hit_paint.rs) |
| Volume lane and handles | [`timeline/volume.rs`](../apps/gui/src/timeline/volume.rs), [`volume_handles.rs`](../apps/gui/src/volume_handles.rs) |
| Lane order, grouping and menus | [`timeline/lane_data.rs`](../apps/gui/src/timeline/lane_data.rs), [`lanes.rs`](../apps/gui/src/lanes.rs), [`lane_menu.rs`](../apps/gui/src/lane_menu.rs) |
| Inspector | [`inspector.rs`](../apps/gui/src/inspector.rs), [`inspector/dialogs.rs`](../apps/gui/src/inspector/dialogs.rs), [`inspector_selection.rs`](../apps/gui/src/inspector_selection.rs) |
| Drums view, Drum Map Setup | [`drums.rs`](../apps/gui/src/drums.rs), [`drum_setup.rs`](../apps/gui/src/drum_setup.rs) |
| Keysounds and the piano roll | [`keysounds.rs`](../apps/gui/src/keysounds.rs), [`roll.rs`](../apps/gui/src/roll.rs), [`roll/actions.rs`](../apps/gui/src/roll/actions.rs) |
| Piano roll controls and velocity | [`roll/inspector.rs`](../apps/gui/src/roll/inspector.rs), [`roll/velocity.rs`](../apps/gui/src/roll/velocity.rs) |
| Sample browser, Sample Editor | [`browser/`](../apps/gui/src/browser/mod.rs), [`sample_editor/`](../apps/gui/src/sample_editor/mod.rs) |
| Mixer | [`mixer.rs`](../apps/gui/src/mixer.rs) |
| Overview (all difficulties) | [`overview_screen.rs`](../apps/gui/src/overview_screen.rs) |
| Shared Base, Import master hitsounds, Export | [`shared_base.rs`](../apps/gui/src/shared_base.rs), [`copy_dialog.rs`](../apps/gui/src/copy_dialog.rs), [`export.rs`](../apps/gui/src/export.rs) |
| Preferences | [`prefs.rs`](../apps/gui/src/prefs.rs), [`prefs/general.rs`](../apps/gui/src/prefs/general.rs), [`prefs/devices.rs`](../apps/gui/src/prefs/devices.rs) |
| Shared colours, sizes and controls | [`theme.rs`](../crates/dawsu-ui/src/theme.rs), [`contrast.rs`](../crates/dawsu-ui/src/contrast.rs), [`controls.rs`](../crates/dawsu-ui/src/controls.rs) |
| Desktop fonts and colour schemes | [`theme.rs`](../apps/gui/src/theme.rs), [`schemes.rs`](../apps/gui/src/schemes.rs) |

| Behaviour | Open |
|---|---|
| Commands and their default keys | [`commands.rs`](../crates/dawsu-application/src/commands.rs), [`commands_catalogue.rs`](../crates/dawsu-application/src/commands_catalogue.rs) |
| Which sound osu! plays | [`rules.rs`](../crates/dawsu-hitsounding/src/rules.rs) |
| Matching hits between difficulties | [`copy/matching.rs`](../crates/dawsu-hitsounding/src/copy/matching.rs) |
| Shared Base | [`base_layer/`](../crates/dawsu-application/src/base_layer/mod.rs) |
| Ranking Criteria and sample checks | [`ranking_criteria.rs`](../crates/dawsu-hitsounding/src/ranking_criteria.rs), [`rc_audit.rs`](../crates/dawsu-application/src/rc_audit.rs), [`sample_checks.rs`](../crates/dawsu-application/src/sample_checks.rs) |
| Crash recovery copy | [`recovery.rs`](../crates/dawsu-application/src/recovery.rs) |
| Keysound notes, and turning them into samples | [dawsu-keysounding](../crates/dawsu-keysounding/src/lib.rs), [`keysound_session/`](../crates/dawsu-application/src/keysound_session/mod.rs), [`keysound_export.rs`](../crates/dawsu-application/src/keysound_export.rs) |
| Live Sync with osu!stable | [dawsu-live-sync](../crates/dawsu-live-sync/src/lib.rs), [`live_sync.rs`](../crates/dawsu-application/src/live_sync.rs) |
| SoundFonts, SFZ and VST3 plug-ins | [dawsu-audio-instruments](../crates/dawsu-audio-instruments/src/lib.rs), [dawsu-vst3](../crates/dawsu-vst3/src/lib.rs), [the plug-in host](../native/vst3-host) |
| Reading and writing `.osu` text | [dawsu-osu-format](../crates/dawsu-osu-format/src/file.rs), with Nisico's library pamuso for the normal lines ([dawsu-pamuso](../crates/dawsu-pamuso/src/lib.rs), [`pamuso.rs`](../crates/dawsu-osu-format/src/pamuso.rs)) |
| Writing any file safely | [`safe_write.rs`](../crates/dawsu-foundation/src/safe_write.rs) |

## The crates, from the bottom up

A crate may only use crates from its own layer or below.
[`architecture.rs`](../tests/architecture/architecture.rs) holds the exact list for each
one and fails the tests when a crate breaks it. Rules for one crate are in the `AGENTS.md` beside it.

| Layer | Crates (`dawsu-…`) |
|---|---|
| 1 Basics | `foundation` |
| 2 osu! files | `osu-format`, `pamuso`, `songs` |
| 3 Hitsound and keysound rules | `hitsounding`, `keysounding` |
| 4 Engines | `audio`, `audio-instruments`, `vst3`, `export`, `live-sync`, `media-pool`, `mv-client`, `sample-analysis`, `sample-editor`, `sound-sets`, `stems`, `updater` |
| 5 Editing | `editor`, `editor-composer` |
| 6 The app without a window | `application` |
| 7 The window | [`ui`](../crates/dawsu-ui/src/lib.rs), `apps/gui`, `tests/ui-workbench` |

Two more stand outside the layers: `test-support` is shared by the tests and never shipped, and
`test-helper` is the feedback helper in test and beta builds.

## Words in the code

- **Moment**: one point in time that has hits. **Hit**: one lane's sound at a moment.
- **Lane**: one sample's row on the timeline.
- **Cue**: one sound for the audio engine to play, with its time and volume.
- **Compile** and **decompile**: hits to `.osu` lines, and `.osu` lines to hits.
- **Mix**: a sample file rendered from several sounds.
- **HS mode**: editing a hitsound difficulty, where a hit without an object gets its own circle.
- **Scene**: the read-only picture the window draws.
- **MAP.md** and **LOOK.md** in comments: the log of the finished move to this app, in the
  `rust/` folder of older commits (`git show edda3c21:rust/MAP.md`). **Tauri** is the old app it replaced.
