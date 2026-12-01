# W5-1: the Tauri UI tests and the native app

The Tauri UI has 61 test files (about 490 tests, `apps/tauri/ui/tests`). They test two kinds of
thing: the pure helpers in `ui/src/lib/*.js`, and the Svelte parts that draw the UI. The native
app proves the first kind by **recorded cases**: the JS helper's own answers, recorded in Node and
replayed against the Rust port (`apps/native/src/cases/*.json`). The second kind has no direct
Rust form: an egui window is checked by its own native test where the logic sits in Rust, and by
a live check with a screenshot beside Tauri's (MAP.md).

Status of each file (2026-11-30, a first pass by file: each test name has not yet been checked against native, so a file marked Ported can still hold a test native does not pass):

- **Ported**: the helpers it tests are ported with recorded cases, and the feature is in native.
- **Native test**: the behaviour is native code with its own Rust test.
- **Missing**: the feature is not in native yet; the file's tests wait for it.
- **Tauri only**: the test is about the WebView (DOM, CSS, localStorage, focus between OS
  windows, the stylesheet) and has nothing to port.

| Test file | Status | Native |
|---|---|---|
| audio-prefs | Ported | `prefs.rs` (`bufferError`, `canApply`; 320 cases) |
| bottom-panel | Native test (helpers, `faderKey` with the test's own values); the ramp legend is drawn; the rest is Svelte layout | `mixer.rs` |
| bounce | Ported | `bounce.rs` |
| browser | Ported (`previewLength`, `outlineBars`; the preview, Use in the active lane, + Add as lane, the instrument tag chips and Find similar sound through the backend's fingerprint index, `sampleDropAction` (Native test from Tauri's case) and dropping a sample on a lane row, `sampleKey`'s Up, Down and Enter on a focused sample row) | `browser.rs`, `timeline.rs` |
| chord-resolver | Ported | `roll.rs` chord window, `keysounds.rs` |
| colour | Ported | `colour.rs` |
| command-palette | Ported (`scoreMatch`, `filterAndRank` with recent commands, `recordRecent`) | `palette.rs` |
| controls | Ported: `wheelIntent`, `wheelHints`, `presetSummary`, `toolTitle` (cases recorded, `status.rs`); the timeline wheel follows the preset | `timeline.rs` wheel |
| coverage-review | Ported: `analyzeCoverage`, `normalizeCoverage`, the filter, the 200-row cap, `stepCoverageIssue`, `activeCoverageIssueId`, the labels (cases recorded) and the panel with N / Shift+N | `coverage.rs` |
| diff-ribbon | Ported: `ribbonRowRects`, `ribbonRowAtY`, `ribbonRowSummary` (cases recorded) and Diffs (N) with its rows, from the backend's `PreviewDiffCache` | `diagnostics.rs` |
| drum-instrument | Ported | `drums.rs` |
| drum-map-editor | Ported | `drums.rs` |
| drum-vst3 | Ported (GM notes, per-lane VST tag lit / dim / none; Native test) | `drums.rs`, `drum_vst.rs`, `timeline.rs` |
| drum-window | Ported | `drum_detect.rs` |
| editor-menu | Native test | `menus.rs` (every command in the catalogue; toggles read back) |
| export-review-pane | Tauri only (CSS wrapping) | — |
| export-window | Ported (choices, preview, the export rule); Missing: what MAP.md W4-1 lists as left | `export.rs` |
| general-tab | Ported | `prefs.rs` |
| hit-card | Ported: `tooltipDelay`, the card's two lines and `hitObjectName` (Native tests from Tauri's cases) and the card itself | `hit_card.rs` |
| hitsounds-parity | Ported (export choices, the status bar's Pads toggle and the beat step pads on the lane headers, `StepPadsRow`'s grid as a Native test from Tauri's case; Keep Pitch is the status bar's Pitch, ported with it) | `export.rs`, `status.rs`, `timeline.rs` |
| inspector-bookmarks | Ported: `historyRows` (Native test from Tauri's case) and the History section; bookmark rows are links with their labels, without v3's dot | `inspector.rs` |
| inspector-dock | Ported: `normalizeOrder`, `reorderIds`, `computeDropIndex`, `shouldDetach`, `clampFloatingPosition` (cases recorded), the saved order and floating sections; a grip drags, where Tauri drags the header | `dock.rs`, `inspector.rs` |
| inspector-sections | Ported (tints); Native test | `colour.rs`, `inspector.rs` |
| inspector-v2 | Ported: the mixed volume's slider at the middle, `sampleSetPills` (mixed, custom-file-only greyed), addition pills' mixed state (Native test from Tauri's cases); the slider has no colour gradient (`volumeSliderPercent`); `consolidateDiagnostics` is problem-map's | `inspector.rs` |
| keysound-bounce | Ported | `bounce.rs` |
| keysound-track-list | Ported | `keysounds.rs` |
| lane-handlers | Native test | `timeline.rs` (M, S, name clicks) |
| lane-headers | Native tests (`familyMains`); ported: family fold arrow and layer guide, + (add numbered layer), − (remove lane, greyed when protected or busy), the 170–250 px column, the Add lane row (and Map › Add lane…) | `timeline.rs`, `lanes.rs`, `add_lane.rs` |
| map-preview | Ported: `fit`, `visible`, `followPointRange`, `opacity`, `approach`, `snake`, `pointAt`, `pathTo`, `ball`, `reverseArrow`, `ticksShown`, `arrowsShown`, the piece and body opacities, `comboColour` (380 recorded frames) and the preview in plain shapes; not `clock` (native reads the position every frame), not the skins (preview-skin); Missing: its own window, Tauri's follow-point fade (native draws its own) | `preview.rs` |
| mapset-intake | Ported | `start.rs` |
| micro-hud | Not ported: nothing in Tauri calls `showMicroHud`, so the toolbar never shows there either (only the test sets it) | — |
| midi | Ported (helpers, `importArgs`, `importToast`'s text; Native test) and File › Import MIDI…'s modal: tracks, tempo, offset, snap, velocity | `keysounds.rs`, `midi_import.rs` |
| mixer-fx | Ported (`stripFxKey`, `wetDryPercent`, `latencyLabel`) and the wrapper bar (`fx_bar`: power, order, A/B, Copy, mix, window, Pin, Undo/Redo, Add FX, PDC; W3-3) | `mixer.rs` |
| node-graph | Ported | `node_graph.rs` (391 view cases) |
| piano-roll | Ported | `keysounds.rs` |
| playhead-group | Ported: the Playhead group (Follow and Return as the menu toggles, Centre for this window, waiting without a map, while busy, and Centre for Follow) | `transport.rs`, `main.rs` |
| popovers | Ported: `clampSnapPart`, `tripletSnapAction`, `stepLaneHeight`, the lane filter (Native test from Tauri's cases), Grid options and Lane options, and the Time signatures dialog behind it and View › Time signatures… (`time_sig.rs`, a Native test of Tauri's Apply rules) | `popovers.rs`, `tools.rs` |
| preview-skin | Ported: the kept pick (Argon by default; Native test), the Skin picker with Browse…, and the map preview's sprites (hit circle tinted, overlay above or below the number, number sprites with the skin's overlap and @2x scale, approach circle, the skin's combo colours first); Missing: the timeline objects row in lazer Classic (`timelineSkinSource`), slider end circles, the reverse arrow sprite, slider track and border colours, Argon's own look (native draws plain shapes) | `skin.rs`, `preview.rs` |
| problem-map | Ported: `problemStrip`, `signedClock`, `consolidateDiagnostics`, `stepDiagnostic` (cases recorded), Inspector › Difficulty's strip (marks go to their time), and the Objects overview's badge, ◀ ▶ and Fix; the strip's Left, Right, Home and End between marks (`problemMarkHandlers().key`, Native test). F8 is only in Tauri's tooltips; nothing binds it | `problems.rs`, `diagnostics.rs`, `inspector.rs` |
| quick-start | Ported | `quick_start.rs` |
| review | Ported: `reviewMixSections` (new and reused .wav files apart, each mix's audition index, the volume lines shown once) and `reviewSampleWarnings` (Native test from Tauri's cases) in the write review; not checked live | `prompts.rs` |
| rhythm-gallery | Ported: `activeBarMs`, `rhythmPresets`, `rhythmStampAction` (Native test from Tauri's cases) and the chips with Custom… in the Selection section | `inspector.rs` |
| roll-paint | Ported | `keysounds.rs`, `roll.rs` |
| roll-snap | Ported | `keysounds.rs` |
| shared-base | Ported: `clampLeniency`, `formatStatusLine`, `formatApplySummary`, `formatApplyAllSummary`, `uniqueLaneOptions` and the confirms (Native test from Tauri's cases), and Map › Shared Base layer…'s Overview, Rules and Volume tabs; the volume curve is a list of points, not Tauri's drawn curve | `shared_base.rs` |
| snap-groups | Ported: `nextGroup`, `stepInGroup` and the colours (cases recorded, `snap.rs`); the snap wheel steps through the group | `snap.rs` |
| snap-slider | Ported: `nearestStop`, `onStop`, `stopAt`, `stepStop` (cases recorded) and the slider itself in place of the 1/x list; not checked live: its keys with Tab focus | `snap.rs` |
| space | Tauri only (Space between OS windows); native is one window | — |
| spectrum | Ported: `binToFreq`, `freqToX`, `xToFreq`, `applyTilt`, `freqToNote`, `magmaRgb` (Native test from Tauri's cases) and the Mixer's spectrum panel from the backend's `SpectrumAnalyzer`; `parseSpectrumFrame` is not needed (no IPC frames in native) | `spectrum.rs`, `mixer.rs` |
| start-screen | Ported | `start.rs` |
| status-bar | Ported: `splitFileName`, the labels, `problemTooltip`, `zoomSliderValue`, `hintsFor` (cases recorded, `status.rs`) and the bar: speeds, Pitch, hints, Next problem, file, counts, Fit, zoom slider, audio output | `status.rs` |
| stem-separation | Ported | `stems.rs` |
| tap-record | Ported: Playback › Tap record (a menu toggle) and A to L tapping and recording the visible lanes 1 to 9 while armed (`tapLaneSlotForKey`, `resolveVisibleTapRow`; Native test); Missing: Numpad 1–9 live taps (egui reads Numpad 1 as the 1 above the letters, a tool key), the toasts | `input.rs`, `main.rs`, `menus.rs` |
| theme | Ported: the six schemes, `hexToHsb`, `hsbToHex`, `inkFor`, `rowStartHsb` and `resolvePalette` (cases recorded, 17 configurations) and Preferences › Colours, kept in the data folder's `colour-scheme.json`; Missing: the Cycle Region and Ruler Colors rows colour nothing native draws, so they are greyed | `schemes.rs`, `theme.rs`, `prefs.rs` |
| toasts | Ported: `makeToast`, `pushToast`, `pauseToast`, `resumeToast` (Native test, every case of toasts.test.mjs but the markup ones) and the stack (bottom right, errors first, five seconds, paused while hovered); Import MIDI's result is a toast. + layer's 'Added <file> with the default family sound' and the stamp count are status lines in Tauri too, hidden by the hints there as here. Missing: toast action buttons, and the other Tauri toasts (Saved, Shared Base, Keysounds, Preferences errors) are still status lines in native | `toasts.rs`, `midi_import.rs` |
| tool-pills | Native test | `tools.rs` |
| tools-quasimode | Ported: `buildToolKeyMap` and the quasimode controller (Native test, tools-quasimode.test.mjs case for case), on the timeline's tool keys and pointer strokes. A tap of 4 picks Erase where Tauri opens its More tools picker (native shows every tool's pill, so there is no picker). Missing: Keysounds mode keeps the plain keymap for 1–4 | `quasimode.rs`, `main.rs` |
| transport-bar | Ported | `transport.rs` |
| velocity-lane | Ported: what Tauri uses, the Drums mode Volume readout's velocity and tier (`osuVolumeToMidiVelocity` through the backend's `gain_to_midi_velocity`, `velocityTier`; Native test). Tauri draws no lollipop lane: `yToVelocity`, `midiVelocityToOsuVolume` and `applyVelocityLollipopDrag` have no caller but their test, so they are not ported | `inspector.rs` |
| volume-bubble | Ported: `parseVolumeInput`, `formatVolumeTime`, `placeVolumeBubble` and the nearest-moment pick (Native test, volume-bubble.test.mjs case for case but the markup ones) and the bubble: hover readout, double-click to type. It reads the bar native draws (each moment's loudest hit), not Tauri's visible or active lane's hit, as native's volume lane does not split by lane | `volume_bubble.rs`, `timeline.rs` |
| wheel-guard | Tauri only (browser focus and wheel) | — |

Gaps no Tauri test file covers, found while porting:
- The edit dialogs (Tauri `dialogs-edit.js`): done (batch 37, `edit_dialogs.rs`): Quantize…, Repeat…, Pattern stamp… (and the rhythm gallery's Custom…), Edit range…, Scale by volume…, opened by the editor's `requested_edit`. Not checked live.
- View › Used lanes only and Collapse sample layers: done (batch 34), as Lanes ▾ does them.

The native menus mark the same gaps: a row Tauri runs that native cannot yet is greyed out with
"Not in the native app yet". Wave 5 works through them; MAP.md W5-1 records each batch.
