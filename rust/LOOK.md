# Visual Parity Log (Historical, 2026-12-01)

> **Status (2026-12-03):** Historical side-by-side visual parity log from the completed native `egui 0.37` cutover (`apps/native`). Active visual standards and polish work live in [docs/MASTER_ROADMAP.md](../docs/MASTER_ROADMAP.md).

Captured 2026-12-01 during the cutover. Both builds opened the scratch [Dignity] with the same data
folder. Each window's client area was sized to 1600 × 900 and grabbed with PrintWindow; no key or
click was sent. Picture: [screens/w5-1-side-by-side-editor.png](screens/w5-1-side-by-side-editor.png)
(Tauri on top).

The two views do not start at the same place: Tauri opened at bar 1, native at bar 18 (each reads
its own saved view). So this list compares layout and look; it does not compare hit positions.

Pixel-identical is not the goal: a browser and egui draw text and anti-aliasing differently. The
goal is the same layout, sizes, colours, icons and grouping, so the two read alike at a glance.
Each region is checked with a crop like the ones below.

## Gaps, region by region (Tauri → native)

### 1. Top bar (the biggest difference)
- Tauri has one 50 px header row:
  - the ◆ dawsu! logo, then the menus;
  - the difficulty chip ("Pan | Dignity ▾");
  - the transport buttons as icons in one grouped well (back, forward, loop, stop, play, record ○);
  - a large time readout (00:00.000), then small stat blocks with captions (130.0 BPM · 4/4 TIME · No selection SELECTION);
  - a filled accent Export… button and Save with an icon;
  - three panel-toggle icons.
- Native has a plain menu bar with the window title and text-only Export… and Save, then a separate row with text-only transport buttons and a small monospace readout ("0.4.435 130.0 BPM 4/4").
- Tauri's second row has:
  - the mode pills (Hitsounds, Drums, Keysounds) with icons, in a well;
  - the VST chip ("Matt Garstka Signatur… ▾") and its icon button;
  - three tool pills (Select, Draw, Erase) with icons, plus ▾ for the other tools;
  - Audition and Object lines as outlined toggles;
  - the Playhead group as an icon cluster;
  - Snap, its slider, an Objects pill and a 1/4 pill.
- Native has all seven tools as text, Snap as a checkbox, Grid ▾ and Lanes ▾, the Playhead group as text toggles, and the mode buttons after it. Nothing has an icon or a well.

### 2. Browser (left)
- Tauri: a 'Browser' header in the panel's title size with a collapse icon; a search field with a search icon and two folder buttons; Mapset and Library as a segmented control (the chosen one filled with the accent); the tag chips small and outlined; the samples as a tree under 'Mapset samples', with a folder icon and a speaker icon per file; '+ Add as lane', 'Browse…' and a full-width 'Use in …' at the bottom.
- Native: a large 'Browser' heading; plain tabs; no icons; a flat list; Browse… only in Library; the actions directly under the list instead of at the panel's foot.

### 3. Lane column and timeline
- Tauri has, above the lanes:
  - the difficulty tab strip (Base · Copy · Dignity · Hitsounds · Keysounds, plus Capture and Base Studio…);
  - a toolbar of icon buttons (zoom out and in, ↔ Fit all, the row-height steps).
- Native has neither.
- Tauri's lane rows: a lane-number column (1–8); an arm ◎ icon; folder rows with a folder icon and a count badge; names in semibold with no subtitle; VST only on lanes routed to the drum VST3.
- Native's lane rows: no number column, no icons, a 'Normal · skin' subtitle under every name, and VST on every drum-kit lane.
- Tauri hides the unused default skin lanes (the project's `hidden_lanes`) and offers 'Show 12 default lanes' and 'Add lane' rows. Native shows all 18 lanes. This one is a behaviour gap, not only a look gap.
- The Song row: Tauri's header has a teal strip and the waveform / notes / Song buttons. Native has a plain label.
- The ruler: Tauri has bar numbers with beat ticks on a darker band. Native has bar numbers on the chrome colour with no beat ticks.

### 4. Volume lane and overview
- Tauri's header has Volume and Mixer as a segmented control, a 'Linear' curve dropdown, and guide numbers 100 / 75 / 50 / 25 / 0 at the lane's left edge.
- Native's header has 'Volume', a hint line and a Mixer button, with the guide numbers at the header's right edge.
- The overview: Tauri says 'Objects overview' and shows 'All clear' and 'Diffs (3)' as chips. Native shows the same as plain text.

### 5. Inspector (right)
- Tauri has an 'Inspector' header with a collapse icon, and each section's drag grip ⠿ on the left before its chevron. Native has no header, and the grips are on the right.
- Section order: Tauri starts with Map preview (on in its view state). Native starts with Selection.
- Selection: Tauri has Edit range… and Scale by volume… buttons, an Insert volume number field with %, and Protect normals and Audition as toggle switches. Native has an Insert volume slider; Protect and Audition are only in the Edit menu.
- Lane: Tauri shows 'Normal 100 · Normal set' in semibold with the sample file under it, and Lane colour as a round swatch with its name. Native shows 'Normal 100 · Normal', a checkbox with 'No colour', and Colour….

### 6. Status bar
- Tauri: the speeds with 100 % filled; 'Stopped · Difficulty loaded' with a dot between them; Audio warnings as a chip; on the right the counts, Pads, Fit, a zoom slider filled with the accent, and the output device.
- Native: the same parts, but it also shows the file name (Tauri keeps it hidden), there is no dot, and the slider is not filled.

### 7. Everywhere
- Tauri draws a 1 px border between the panels and between toolbar groups; native mostly does not.
- Tauri uses icons throughout (`apps/tauri/ui/src/icons/*.svg`, 27 stroke icons); native uses none.
- Text sizes: Tauri's body text is 13 px Inter and its panel titles 14 px semibold. Native's panel headings are larger (the Browser's about 20 px), and its toolbar text is about the same size as Tauri's.

## How it is closed
- Icons: the 27 SVGs are rendered once to PNG and decoded with eframe's own PNG loader (as the skin sprites are), tinted per state. No new dependency.
- Order: by how much of the screen each region takes.
  1. Top bar and second row.
  2. Lane column (with `hidden_lanes`).
  3. Inspector.
  4. Browser.
  5. Volume lane and overview.
  6. Status bar.
- Each step is checked against a Tauri crop of the same region and recorded in MAP.md.

## Progress

- **Look 1, top bar and ribbon:** done. [screens/look-1-top-rows.png](screens/look-1-top-rows.png) has Tauri on top and native below.
  - Icons: the 79 icons are embedded (`assets/icons`, `icon_data.rs`); the pieces live in `chrome.rs` (well, pill, icon button, divider).
  - Header (`header.rs`): the ◆ dawsu! mark, the menus pill, the map chip with its difficulty list, the transport (segments with Tauri's states, the readout with BPM, TIME and the selection as osu!'s timestamp), Export… in the accent, Save, and the three panel switches.
  - Ribbon: the mode well with icons and the instrument chip; Select, Draw and Erase with ▾ for the other tools; Audition and Object lines; the Playhead well with icon toggles; Snap with the Objects pill, the 1/4 chip and ▾ for the grid options.
  - Left: nothing; the semibold text and the ◂ tab it listed are done in Looks 7 and 10.
- **Look 2, lane column:** done. [screens/look-2-lane-column.png](screens/look-2-lane-column.png) has Tauri on the left and native on the right; the rows line up to the pixel.
  - The lanes that show are now the scene's `lane_order`, as Tauri's are: 8 lanes on [Dignity], not 18. This is a behaviour fix: native showed the unused default skin lanes the map hides.
  - New rows: 'Show 12 default lanes' when some are hidden (`show_default_skin_lanes`), then Add lane.
  - Tauri's lane rows: the folder spine, the number cell on the lane's colour, the tile (a target for a skin sound, a file for a file lane), M and S lit in the accent and the warning yellow, names with an ellipsis, the outlined VST tag, the quiet + and −.
  - Folder rows: the grey fold button with the folder icon (folding works; the backend's scene layout gained `folder_collapsed`), M and S for the whole folder, and the count chip.
  - Above the lanes:
    - the Base and difficulty strip (`strip.rs`: Base and Base Studio… open Shared Base, a tab opens that difficulty);
    - the 40 px ruler with zoom out and in, Fit all, shorter and taller lanes;
    - the 83 px Song row with its teal strip and M.
  - Left:
    - The strip's matched counts (Capture, Apply and Apply all are in Look 7).
    - The Song row's S, sound-first and Song stem buttons are drawn but greyed (no native feature behind them yet).
    - Tauri's disabled ↕ glyph in the ruler tools.
- **Look 3, Inspector and panel frames:** done. [screens/look-3-inspector.png](screens/look-3-inspector.png) has Tauri on the left and native on the right.
  - Both side panels are Tauri's 246 px with the 6 px dock grip on the canvas colour, so the timeline area is Tauri's 1096 px.
  - Each panel has a title row with a fold button.
  - The Inspector's section heads are Tauri's: the grip on the left, then the chevron and a 12 px title. Bodies are indented 12 px, with a rule between sections.
  - The empty Selection: Edit range… and Scale by volume… (they run those commands), the Insert volume field, and Protect normals and Audition as switches (`chrome::switch`).
  - Lane: the name with its folder, the sample file, Lane colour as a round swatch with the colour's name, and Replace sample…. Mute, Solo and ▶ left this section; Tauri has them on the lane row.
  - Left: nothing; Map preview's default and its own window are in Look 9.
- **Look 4, Browser:** done. [screens/look-4-browser.png](screens/look-4-browser.png) has Tauri on the left and native on the right.
  - Head: the black search field with its icon; the open-mapset and open-library folder buttons; Mapset and Library as a segmented control; the small tag chips.
  - List: 28 px rows with a speaker icon and '…' names under a 'Mapset samples' root row. Library folders use the same rows.
  - Foot: '+ Add as lane', 'Browse…' (a file for the active lane, Tauri's `pick_sample`) and 'Use in …' at the panel's foot.
- **Look 5, volume panel, overview and status bar:** done. [screens/look-5-bottom.png](screens/look-5-bottom.png) has Tauri on top and native below.
  - Volume: Volume and Mixer as a segmented control, the ramp shape menu under it, the panel 160 px tall with its 0 to 100 guides numbered inside the lane.
  - Overview: 45 px with an 'Objects overview' label, the green 'All clear' pill and the 'Diffs (N)' button.
  - Status bar: 32 px on #303036; the speed and Pitch buttons, 'Stopped •' then the status, then 'Audio warnings'; Pads and Fit as filled buttons; the file name is gone, as in Tauri.
- **Look 6, overview markers:** done. [screens/look-6-overview.png](screens/look-6-overview.png) has Tauri on top and native below.
  - Objects as grey diamonds binned into 300 columns (Tauri `overviewBins`), and under them one dot per lane row and column in its moment's volume band (`overviewLaneDots`). The dots come from the scene, so they follow edits; before, the overview kept the moments the map opened with.
  - The zoom slider is filled with the accent up to its knob.
- **Look 7, top rows and strip:** done. [screens/look-7-top.png](screens/look-7-top.png) has Tauri on top and native below.
  - Transport: the 18 px ◂ tab that folds the go-to-start and go-to-end buttons away (Tauri's `collapsed`).
  - Playhead well: Tauri's glyph, a 1 px line under a small accent triangle, before 'Playhead'.
  - Lanes ▾ is gone from the ribbon. Tauri has no button for its Lanes popover: Filter lanes… (Ctrl+F) opens it with the filter focused, and native now does the same. Before, native's Filter lanes… did nothing (the edit dialog dropped the request).
  - Strip: Capture, and Apply and Apply all while the Shared Base is on. Capture and Apply run at once with Tauri's toasts; a Capture over an existing Base and Apply all ask first in the Base Studio window.
  - Not tried by hand (each needs a click or a key): the Lanes popover through Filter lanes… and Ctrl+F (the binding is `commands.rs` `filter`, Ctrl+F), the strip's Capture, Apply and Apply all, and the ◂ tab. Built, clippy-clean and drawn in the captures; their behaviour is unchecked.
  - Left: the tabs' matched counts; about 16 px more space after the instrument chip than in Tauri.
- **Look 8, lane column:** done. [screens/look-8-lanes.png](screens/look-8-lanes.png) has Tauri on the left and native on the right.
  - Lane toolbar: Tauri's muted ↕ glyph before Shorter and Taller lanes.
  - Song row: the AudioLines bars on the teal strip; the waveform and sound-first toggles as Tauri's AudioWaveform and Music icons.
  - '+ Show 12 default lanes' and '+ Add lane' as Tauri's text rows: a 14 px + at 23 px and the 13 px label from 38 px.
  - Left: Song solo and Sound-first are not in the native app yet, so they stay greyed.
- **Look 9, Map preview:** done. [screens/look-9-map-preview.png](screens/look-9-map-preview.png) has Tauri on the left and native on the right.
  - On at start, as Tauri's `mapPreview`, at the top of the Inspector.
  - The playfield at most 176 px wide and centred; under it 'Skin' with Browse… at the right, the skin list across the panel, and 'Open in its own window'.
  - Open in its own window opens a second OS window (an egui viewport); the panel then says 'The map preview is in its own window.' with Show it here, and closing the window brings the preview back. Not yet tried by hand: it needs a click.
  - Left: the Map preview head has no ⠿ grip (the other sections' grips come from the dock, which does not hold the preview).
- **Look 10, type weights and Inspector spacing:** done. [screens/look-10-semibold.png](screens/look-10-semibold.png) and [screens/look-10-inspector.png](screens/look-10-inspector.png) have Tauri first.
  - Semibold and medium without a new font file: egui 0.37 sets a variable font's axes (`FontTweak.coords`), so the bundled Inter is registered twice more, at wght 600 ('semibold') and 500 ('medium').
  - Semibold where the Tauri dump has `font-weight: 600`: the dawsu! mark, Export… and Save, the time readout, Objects and the 1/4 chip, the Browser and Inspector titles, the Inspector section heads and the lane summary, the strip's Base and open tab, the lane column (Song · objects, M, S, +, −, names, folder names, counts, numbers, VST), All clear and Stopped. Medium: the map chip's title, Playhead and the lane toolbar.
  - Inspector: buttons and rows flush with the section heads, text lines inset 12 px (`summary`), and an always-shown scroll bar in the right gutter in Tauri's greys.
  - Browser: the search row 8 px lower, as in Tauri.
  - Left: the scroll bar is 9 px; Tauri's (the WebView's) is a 9 px thumb on a 15 px track. Inspector sections run a few px taller than Tauri's.

## The timeline canvas, like for like

Looks 1 to 10 compared the chrome with Tauri opened at 0:00 and native at the first hit, so the canvas was never compared. [screens/canvas-like-for-like.png](screens/canvas-like-for-like.png) moves Tauri's view to native's (first hit − 1 s, 0.2 px/ms, through the editor's own `view` action over CDP) and puts Tauri on top; it is the before picture for Look 11.

- **Look 11, the canvas:** done. [screens/look-11-canvas.png](screens/look-11-canvas.png) has Tauri on top and native below, at the same view.
  - Timing grid (`grid.rs`, a tested port of `drawTimingGrid`): bars, beats and snap steps in Tauri's faint whites over the song row and lanes; in the ruler white bar lines, 12 px beat ticks, the snap steps in osu!'s divisor colours and 13 px semibold bar numbers, thinned musically when zoomed out; the editor's own time-signature bars. The ruler on #08080a with its #2b2b30 edge, the song row on #121718.
  - Song row (`wave.rs`, tested): the waveform coloured by its low, mid and high bands with the white RMS core; the objects in their combo colours with a 2 px white ring, the combo numbers, slider tracks in the colour's shade with a white edge, repeats at track size, spinners as a white bar.
  - Lanes: Tauri's row fills (active #26262a, stripes #151517 and #0e0e10, folders #1c1c1f) with a #2b2b30 line under each; hit diamonds 8 px to each point.
  - Volume panel: only the active lane's bars, or the lanes with a selected hit (`visibleVolumeLanes`); 5 px bars with a 5 px cap (white when selected), a faint line joining their tops, white ticks for other shown volumes; Tauri's guide lines and labels. This is a behaviour change too, as in Tauri: a click in the panel and the tools' strokes change the volume only on the lanes shown (`volume_lanes` to `set_moment_volume_at_scoped` and `pointer_in_view`), at Tauri's pointer scale; before, a click changed every lane's hit at that moment.
  - Left (cleared 2026-12-01): Song row now draws skin hit-circle sprites when a sprite skin is loaded (`skin.piece`), waveform shifts by `app.song_offset()` and marks clipped columns (`peak >= 0.99`), difficulty strip shows per-difficulty matched counts when Shared Base is active, Song solo + Sound-first + Stem toggle are wired, and row-2 ribbon `Snap` spacing + status-bar `100%` accent pill + Inspector above-the-fold density are polished ([screens/w5-2-parity-polish.png](screens/w5-2-parity-polish.png)).
- **Look 12, Start screen:** done (2026-12-01). [screens/look-12-start.png](screens/look-12-start.png).
  - When no map is open or `start.home` is active, ribbon, Browser, Inspector, Mixer, and Status bar stay hidden so only the 52 px top bar (`◆ dawsu!` + menus pill) and centered 1040 px Start canvas show.
  - Added the 40×40 embedded `d!` logo (`chrome::app_icon`), uniform ≥64 px bordered action cards (`#151517`, `1 px #2b2b30`, hover `#5ac8fa`) with 20 px `#5ac8fa` icons (including custom vector `Link2`), 4-column Ready checklist card (32 px `#1c1c1f` pills, 14 px `#5ac8fa` check circles), 1 px dashed drop-hint bar (`chrome::dashed_rect`), 40 px family-tinted Recent chips, and ≥112 px 10 px-radius Songs cards with vertex-shaded bottom scrims and 23 px diff pills.
- **Look 13, shared modal/dialog chrome & Node Graph:** done (2026-12-01). [screens/look-13-prefs.png](screens/look-13-prefs.png), [screens/look-13-palette.png](screens/look-13-palette.png), [screens/look-13-quickstart.png](screens/look-13-quickstart.png), [screens/look-13-nodegraph.png](screens/look-13-nodegraph.png).
  - Added reusable `chrome::modal_frame` (`rgba(6,8,13,174)` scrim, `#151517` surface, `1 px #2b2b30`, `10 px` radius, 48–56 px `#1c1c1f` header with crisp vector `×`, 52 px footer), `primary_button`, `secondary_button`, `danger_button`, `teal_button`, `nav_item` (32 px with 3 px left `#5ac8fa` active bar), `segmented_tabs`, and `switch_row`; adopted across Preferences, Export, Shared Base, Prompts, Stems, MIDI Import, Drum VST, Bounce, Drum Map Setup/Editor, Add Lane, Time Signatures, Edit Dialogs, Revert, Sound Sets, and Drum Detect (`300 px` sidebar + `110 px #121718` waveform strip).
  - Command Palette (`palette.rs`): top-aligned 560 px card, `#1c1c1f` search bar + `Esc` chip, `#084266` active row with `1 px #5ac8fa` border + cyan dot.
  - Quick Start (`quick_start.rs`): 380 px floating `#292929` card with `1 px #efc16a` border, `16×4` gold progress pills, `#efc16a` `Next`/`Done`, no backdrop.
  - Node Graph (`graph_window.rs`): custom 52 px header with teal `Show in Editor` pill, responsive 4-column `12 px`-radius `#151517` cards, semantic stage headers, `82 px #08080a` curve well, `#34c759 ON` pill, and teal/primary footer CTAs.
- **Look 14, docked Mixer:** done (2026-12-01). [screens/look-14-mixer.png](screens/look-14-mixer.png).
  - Docked Mixer inside the timeline's bottom split above the Overview strip (`min(300 px, 60%)` height, sharing the left `Volume/Velocity | Mixer` segmented control).
  - Matched `MixerStrip`/`Fader`/`Master` CSS: `84 px` strips, `2 px` gap, full-width `20 px` M/S and `15 px` FX bars, `30 px` recessed fader slot with `22×12 #cdcdcd` cap + scale + `11 px` stereo L/R meter, `16 px` dB boxes, stroked `12×12` set icons, full-bleed `22 px` color-coded bottom name plates (`#000` ink), and `180 px` Master card with `18 px` Level/Peak boxes, live stereo peak bars + phase correlation bar (`audio_telemetry`), and `20 px` FX/Spectrum buttons.
- **Look 15, Keysounds & main editor micro-polish:** done (2026-12-01). [screens/look-15-keysounds.png](screens/look-15-keysounds.png), [screens/look-15-editor.png](screens/look-15-editor.png).
  - Keysounds: moved `Ghosts`, `Object lines`, and `Typing` into `chrome::well` pills with icons and accent active borders; styled track rows to `46 px` with `24 px` left number block (`#5ac8fa` active), `rgba(90,200,250,0.14)` active fill + `1 px #5ac8fa` border, right `24×25` M/S buttons, dashed empty state, and `34 px` Add/Import rows; switched Keysounds Inspector to `inspector::collapsing` + `field_row` + `⠿` grip; pinned sticky bottom footer with yellow-bordered chord alert banner (`rgba(255,214,10,0.06)` / `0.45` border) and `32 px` split `#efc16a` `Generate [Keysounds]` | `#d7ae5f ▾` CTA; restyled Chord Resolver popover.
  - Main editor micro-polish: highlighted all lanes containing selected hits (header + row fill + tint), added Save-problem `9 px` amber bands + `2 px #e86b72` red problem-hit rings, added matching `⠿` grip to `Map preview` header, capped `header::map_chip` width + fixed transport double-centering so long filenames never crowd `Export…`, sized the top menu pill to content (`12 px` horizontal padding, `14 px` gaps, no trailing slack), squared interior transport segment corners (`5 px` outer left/right only), inset `Snap` slider endpoints with `8 px` breathing room before `Objects`, restored `#454545` + `#5ac8fa` active speed pill + custom 4 px cyan zoom slider in the status bar, and gave the Mixer Master `Spectrum` button room to render cleanly without clipping.

Also opened differently: Tauri opens a map at 0:00 at 0.12 px/ms (the editor's own view); native opens at the first hit − 1 s at 0.2 px/ms.
