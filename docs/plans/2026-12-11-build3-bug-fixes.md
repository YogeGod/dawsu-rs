# Test build 3: bug fix plan

Source: four computer-use test runs on test build 3 (commit 0b316302, branch `feat/gui-test-helper`), 2026-12-11 15:46-16:58. The app code in that build is the same as `main` (the helper branch adds only the test helper). Look, wording and feel findings are in [2026-12-11-build3-ui-findings.md](2026-12-11-build3-ui-findings.md).

Cause tags: **measured** = the code path was read and does this; **assumed** = best guess, the fix track confirms it first.

## Top 10 (owner: fix these first)

Picked by: blocks a core workflow, or changes or hides map data without telling the user; seen more than once; fix is bounded. Where a fix would change behaviour the owner may care about, the top-10 fix is the small safe one and the behaviour choice is an owner question.

### T1. Open from osu! fails when osu! is not in the default folder (94)
- **What happens:** File > Open from osu! says "No open osu! map found" while the stable editor has the map open. The running osu! is `F:\osu!`; dawsu! only looks in the Songs folder preference and `%LOCALAPPDATA%\osu!\Songs`.
- **Cause (measured):** `candidate_songs_folders` (crates/dawsu-application/src/osu_link.rs:36-65) never asks the running osu! where it lives. `BeatmapDirectory` from `osu!.<user>.cfg` is read only by the Songs index (crates/dawsu-songs/src/songs_index/build.rs:292-360).
- **Fix:** add two candidates: `<folder of the running osu!.exe>\Songs` (from the osu! window's process, `QueryFullProcessImageNameW`, `\\?\` prefix stripped) and the `BeatmapDirectory` from that folder's `osu!.<user>.cfg` (relative paths resolved against the osu! folder). Read only; never write to the osu! folder. When the window title matches but no file is found, the error names the folders searched and points to Preferences > Songs folder.
- **Test first:** a unit test with a fake osu! folder (temp dir with `osu!.<user>.cfg` and a Songs map) where the old candidate list finds nothing and the new one finds the map.
- **Related (1, measured):** the Songs browser BPM and Stars filters return nothing when no `osu!.db` was found, because the fallback scan stores BPM and stars as 0 (crates/dawsu-songs/src/songs_index/scan.rs:103). The same wrong-folder cause made it likely here (assumed). Fix in the same track: when the index has no stats, the filter row says "BPM and stars need osu!.db (not found)" instead of an empty list.

### T2. Drums "Default" button hides map hits (73)
- **What happens:** the "Default" button swaps the lane list to the 12 default skin lanes; every hit on other lanes disappears from view, though the status bar still counts them. It sits where Draw sits on the Hitsounds tab.
- **Cause (measured):** `lane_header_rows` (crates/dawsu-application/src/presentation.rs:467-471) keeps only `Standard` lanes with index 0 in default mode. Hits on custom-index, file and slider lanes get no row.
- **Fix:** in default mode, also show every lane that has hits, under a divider "Other lanes in this map". A user never sees fewer hits than the map has.
- **Test first:** a presentation test: a map with a hit on a custom-index lane, default mode on: that lane has a header row.

### T3. Paste onto an existing hit is dropped without a word (14, 64)
- **What happens:** pasting onto a moment that already has a hit in the same lane changes nothing; pasting 2 hits added 1. The selection still shows both.
- **Cause (measured):** `Composer::paste` (crates/dawsu-editor-composer/src/lib.rs:777-797) merges into a moment within 5 ms, and `add_hit_with_volume_and_color` (crates/dawsu-hitsounding/src/colors.rs:132-139) does nothing when the lane is already there. `added` still records the key (lib.rs:789).
- **Fix:** paste returns how many hits it skipped; the app shows "Pasted 1 hit · 1 already there (kept)". The selection holds only hits that exist after the paste.
- **Owner question (not in the top-10 fix):** should paste overwrite the existing hit's volume and color instead of keeping it? Recommend: keep (no silent overwrite), because the message now tells the user.
- **Test first:** composer test: paste 2 hits where one lane-time already exists: result says 1 added, 1 skipped.

### T4. A whistle added from the Inspector shows in no lane (40)
- **What happens:** Inspector W adds a whistle ("drum-hitwhistle.wav (skin fallback)"), but the Drum set Whistle lane stays empty, also with all 12 default lanes shown.
- **Cause (measured):** `toggle_selection_addition` (crates/dawsu-editor-composer/src/lib.rs:620-698) copies the custom index of the hit's existing sound, so the whistle lands on index N. Drum rows bind by exact lane key (crates/dawsu-hitsounding/src/drums.rs:279-299). Which row the user looked at is assumed.
- **Fix:** same rule as T2: every lane with hits gets a visible row in both the Hitsounds and Drums views (unbound lanes go under "Other lanes in this map"). Do not change which index the whistle gets: that is the osu! rule (additions share the hit's index).
- **Test first:** add a whistle to a hit on index 2: a visible row exists for the new lane in both views.

### T5. Slider body double-click changes the sound, and undo leaves an empty lane (69, 70)
- **What happens:** double-click on the "soft-sliderslide" bar switches the body sound (Normal, Soft, Drum). Ctrl+Z puts the sound back but an extra empty lane stays (16 to 17 lanes).
- **Cause (measured):** handler at apps/native/src/slider_lanes.rs:207-215; `ensure_slider_lane_clip` (crates/dawsu-application/src/slider_body.rs:202-203, 238-239) pushes a lane outside the undo history, and nothing removes empty lanes.
- **Fix:** the lane add becomes part of the same undo step (snapshot before the push), so Ctrl+Z removes it. Change the hint near the bar to "Double-click: change body sound (Normal, Soft, Drum)".
- **Test first:** double-click, then undo: lane count and sound equal the start.

### T6. Sample Editor shows the wrong state after Undo and Reset (75, 76, 77)
- **What happens:** Undo and Reset do not update the "Zero-crossing snap" and "Remove leading silence" boxes. "Remove leading silence" changes nothing visible. "A/B: Edited" shows with no edits.
- **Cause:** the panel reads its snapshot before the toolbar Undo/Reset runs (apps/native/src/sample_editor/mod.rs:76 vs :155-163) and asks for no repaint after (assumed: the boxes catch up on the next input). Leading-silence trim cuts only up to the first sample above -60 dB (crates/dawsu-sample-editor/src/cleanup.rs:12-14, 222-229), while the warning measures the time to 50% of peak (crates/dawsu-application/src/sample_checks.rs:135-148), so a quiet onset trims nothing (measured). The A/B label shows "Edited" whenever the A/B switch is on B (mod.rs:148, measured).
- **Fix:** take the snapshot after the toolbar actions (or request a repaint after them). When the trim removes nothing, show "Nothing to trim: the sound starts within 0.5 ms" next to the box. Show the A/B switch only when there are edits.
- **Owner question (later):** should "Remove leading silence" trim to the same point the late-start warning measures? Recommend: yes, as a separate change, because it changes the audio.
- **Test first:** application test: set a recipe option, undo: the next snapshot shows the old value (passes); UI kittest: click Undo, the checkbox shows the old value in the same frame (fails today).

### T7. "Studio" button switches the workspace and disappears (57, 11)
- **What happens:** in Focus mode the toolbar shows "Studio ▸". One click switches to Studio and the button is gone. The only way back is View > Workspace > Focus mode. It reads like the current mode.
- **Cause (measured):** apps/native/src/workspace_preset.rs:31-49 sets `studio_switch` only for Focus; apps/native/src/ribbon.rs:179-182 draws it only then; no Focus counterpart.
- **Fix:** one toggle chip in both modes: "Focus | Studio", the current one highlighted. Tooltip says what Studio adds.
- **Test first:** kittest: click Studio, then a "Focus" control exists and returns to Focus.

### T8. Space presses the focused button instead of Play (9)
- **What happens:** after clicking a button, Space presses that button again (for example "Show 12 default lanes") instead of play/stop.
- **Cause (measured):** the editor keymap runs only when `!ctx.egui_wants_keyboard_input()` (apps/native/src/lib.rs:745-758), which in egui 0.37 is true for any focused widget; egui then turns Space into a click on that widget.
- **Fix:** treat Space as play/stop unless a text field has focus. Before widgets run, if the focused widget is not a text edit, take the Space key out of the input and run play/stop. A focused Songs browser row keeps Space only if it has a documented Space action; otherwise play/stop.
- **Test first:** kittest: click a button, press Space: transport toggles, the button's action does not run again.

### T9. Test helper and mascot cover real controls (4, 5, 22, 32, 49, 82, plus the earlier drag and recording items)
- **What happens:** the helper panel and mascot sit over Fit, the zoom buttons, bookmark "Remove", the Media preview, the Save toast and the Master strip. Mascot drag snaps back to the corner on release. During a recording the mascot jumps bottom-left over the 25%/50% zoom buttons.
- **Cause:** the panel is an `Order::Tooltip` area anchored to the mascot in the bottom-right corner (apps/native/src/test_helper/panel.rs:198, 278-284, branch `feat/gui-test-helper`) (measured). Why drag snaps back is assumed (the dragged position is not kept after release).
- **Fix (helper branch, not a queue track):** keep the dragged mascot position and save it across restarts; add a "minimize" button that folds the panel to the mascot only, remembered; move toasts so they never sit under the mascot; during recording keep the mascot where it was.
- **Test first:** kittest in apps/native/src/test_helper/tests.rs: drag the mascot, release: it stays; minimize: the panel area is gone.

### T10. Five different "hits" numbers for one difficulty (35, 39, 43, 54, 65, 86)
- **What happens:** for Normal the app says 10 hits (Overview), 9 (tab label), 15 (status bar), "Covered 10" (Difficulty tab), "6 matched" (Shared Base) and "17 lanes · 10 hits" (Export).
- **Cause (measured):** they count different things under one word. Overview and Export count moments; the status bar counts sounds (a moment with 3 lanes counts 3); the tab label counts objects matched by Shared Base at 5 ms; Export lanes count hidden and default lanes too (apps/native/src/overview_screen.rs:670, strip.rs:75, status.rs:201-202, coverage.rs:59-78, shared_base.rs:233/301, export.rs:523-524). Why the tab says 9 and the dialog says 6 for the same thing is assumed: a different leniency, or a stale cache in the dialog.
- **Fix:** one word per count, used everywhere: "moments" (a time with one or more sounds) and "sounds" (one lane at one moment). Status bar: "15 sounds · 10 moments · 4 lanes shown". Tab label tooltip: "9 objects match the Shared Base". Export: "10 moments · 17 lanes (4 shown)". Find and fix the 9 vs 6 gap: the dialog and the tab use the same leniency and refresh after edits.
- **Test first:** a test that the tab and the dialog give the same matched count for one map and one leniency.

## Track plan for the top 10

Four queue tracks with no shared files, plus T9 on the helper branch:

| Track | Items | Main files |
|---|---|---|
| R-B3-OSU-LINK | T1, plus the export test below | crates/dawsu-application/src/osu_link.rs, crates/dawsu-songs (filter message), apps/native browser filter row, export test |
| R-B3-HIDDEN-HITS | T2, T3, T4 | crates/dawsu-application/src/presentation.rs, crates/dawsu-editor-composer/src/lib.rs, crates/dawsu-hitsounding/src/drums.rs, apps/native toast |
| R-B3-CHROME | T7, T8, T10 | apps/native/src/workspace_preset.rs, ribbon.rs, lib.rs (keys), status.rs, overview_screen.rs, strip.rs, export.rs labels, shared_base.rs |
| R-B3-SLIDER-SAMPLE | T5, T6 | crates/dawsu-application/src/slider_body.rs, apps/native/src/slider_lanes.rs, apps/native/src/sample_editor/, crates/dawsu-application/src/sample_editor.rs |
| (helper branch) | T9 | apps/native/src/test_helper/ on `feat/gui-test-helper` |

**Export test (owner, 2026-12-11):** an automated test that Export with unsaved edits writes the same `.osu` bytes that Save would write. Then on test build 4, check by hand in osu! stable: Export before Save (unsaved edits) and after Save, import both, compare hitsounds.

## Other bugs (after the top 10)

| Id | What happens | Cause / fix idea | Tag |
|---|---|---|---|
| 1 | Songs BPM and Stars filters give nothing. | See T1 (stats are 0 without osu!.db). | measured |
| 3 | End key does nothing. | Bind Home/End to start/end in the editor keymap. | assumed |
| 8 | Double-click on a slider body only highlights; Inspector says "Nothing selected". | Double-click on the slider in the objects row selects its hits. | assumed |
| 10 | Mouse wheel over the lanes moves the playhead; you cannot scroll 16 lanes. | Wheel over the lane headers scrolls lanes; wheel over the grid follows the scroll setting. | assumed |
| 12 | Map Preview pop-out falls behind the main window. | Make the pop-out viewport "always on top of its parent" (egui viewport level). | assumed |
| 15 | Scan VST3 fails in the test build: `dawsu-vst3-host.exe` is not copied; the message shows full developer paths. | Copy the host exe in tools/make-test-build.ps1; plain message "VST3 support is missing from this build". | measured (file missing) |
| 22 | Bookmarks: no right-click or Delete to remove one; Ctrl+Z does not undo Add bookmark. | Right-click menu (Go to, Rename, Remove); Delete key removes the selected one; bookmark add/remove in undo history. | assumed |
| 23 | One bookmark shows 00:00.000 in Normal and 00:00.250 in Hard. | Check whether bookmarks are per difficulty by design (osu! stores them per .osu); if so, say so in the panel. | assumed |
| 24 | Switching difficulty loses "Used lanes only"; status says 16 lanes while 4 show. | Keep lane view options per mapset, not per document. | assumed |
| 29 | "Revert mapset to original" stays grey after a backup exists. | Check the enable condition against the backup folder. | assumed |
| 41 | Ctrl+Z after "Show 12 default lanes" undoes the lane view first. | View toggles do not go into the undo history. | assumed |
| 42 | Keysound edits never show in the History list (undo works). | Push keysound edits as named History entries. | assumed |
| 79 | Mixer fader: Ctrl+Z does not undo a move; no double-click or Ctrl+click reset to 0 dB. | Fader moves as undoable steps (merged while dragging); double-click and Ctrl+click reset to 0 dB. | assumed |
| 87 | Export coverage strip shows 4 red cells but "1 unmatched"; "Outside Match within · 500 ms" next to a 5.0 ms field. | Count and strip from one list; write the distance as "0.5 s away". | assumed |
| 90 | Copy hitsounds review says "Editing ...[Normal].osu" but writes [Hard].osu. | prompts.rs:525 uses the open document; show "Copy from Normal to Hard" (measured). | measured |
| 91 | Playback menu shows the Tap record shortcut as "(A~;)". | Wrong key name for a non-ASCII key; fix the shortcut label. | assumed |
| 97 | Helper checklist: a row scrolled out of view keeps its accessibility box over the "More" button, so a screen-reader click toggles a step. | Do not register a widget for rows outside the scroll clip (helper branch). | measured (seen twice) |
| 98 | Add bookmark dialog: Cancel, X and Add are missing from the accessibility tree. | Use real egui buttons with labels in that dialog. | measured |
| (no id) | Drum Map Setup in default mode shows every row "Unassigned"; "Hide unassigned rows" does nothing. | Check the row binding in default mode (likely the same cause as T2). | assumed |
| (no id) | Helper: panel and mascot hide during recording; bubble says "Recording?!" before Record is pressed. | Show the recording quip only after Record starts (helper branch). | assumed |

## Index: every finding and its home

Bug plan (this doc): 1, 3, 8, 9, 10, 11, 12, 14, 15, 22, 23, 24, 29, 35, 39, 40, 41, 42, 43, 54, 57, 64, 65, 69, 70, 73, 75, 76, 77, 79, 86, 87, 90, 91, 94, 97, 98, the T9 overlap items (4, 5, 32, 49, 82 overlap parts), the unnumbered Drum Map Setup and helper items.

UI findings doc: 2, 6, 7, 13, 16, 17, 18, 19, 20, 21, 25, 26, 27, 28, 30, 31, 33, 34, 36, 37, 38, 44, 45, 46, 47, 48, 50, 51, 52, 53, 55, 56, 58, 59, 60, 61, 62, 63, 66, 67, 68, 72, 74, 78, 80, 81, 83, 84, 85, 88, 89, 92, 93, 95, 96, 99, 100, 101, 102, the UI-feel list, the unnumbered Updates page and helper items.

Retracted: 71 (an invisible Claude window ate the clicks, not a dawsu! bug).

Duplicates merged: 14/64, 34/93, 37/99, 52/89, 15/68 (the build part here, the menu part in the UI doc), 32/66, 30/60, 56/100, 6/86.
