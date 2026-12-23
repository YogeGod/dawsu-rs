# Editor visual system

Operate mode. Preserve the accepted dark DAW arrangement rather than inventing a new workflow.

## Platform and toolkit

- **Native UI:** Pure-Rust desktop frontend in `apps/native` built with `eframe` / `egui` `0.37.0` (`wgpu` renderer), native OS file pickers via `rfd`, and image decoding via `image`.
- **Non-blocking 60 Hz loop:** `eframe::App::update` stays under 16 ms; disk scans, audio/image decoding, VST3 operations, and Bancho `.osz` size probes run on background workers and report via channels.

## Colour system and schemes

The default colour scheme is **Obsidian** (`theme::DARK`), with 6 built-in schemes (`Obsidian (Default)`, `Grey`, `Dark`, `Blue-grey dark`, `Teal dark`, `Slate`) plus 9 Custom Colors HSB override rows saved to `colour-scheme.json`.

### Default Obsidian palette tokens

| Role | Token | Value |
| --- | --- | --- |
| Primary backgrounds | `canvas`, `grid_bg`, `volume` | `#0e0e10` |
| Panel / alternate row / overview | `panel`, `alternate_row`, `overview` | `#151517` |
| Chrome / group headers | `chrome`, `group` | `#1c1c1f` |
| Controls / hover / selected | `control` / `hover` / `selected` | `#242428` / `#303036` / `#3a3a41` |
| Hairlines / major dividers / ruler | `border` / `major` / `ruler` | `#2b2b30` / `#34343a` / `#08080a` |
| Text hierarchy | `text` / `secondary` / `muted` / `disabled` | `#f5f5f7` / `#c7c7cc` / `#98989f` / `#6e6e75` |
| Outline of an empty checkbox or round button | `outline` | `#6e6e75` |
| Active accent & focus | `accent` / `accent_ink` / `focus` | `#5ac8fa` / `#08080a` / `#8ee0ff` |
| Transport & status | `play` / `warning` / `error` | `#34c759` / `#ffd60a` / `#ff453a` |
| Cycle & locators | `locator` / `cycle` / `reverse` | `#8e8e96` / `#ffd60a` / `#ff453a` |
| Sound-family accents | `kick` / `hat` / `percussion` / `clap` / `teal` | `#f1ad67` / `#9c9cfc` / `#a7d67d` / `#e28dd1` / `#4fd8d0` |

### Hit volume colours

Hit diamonds and volume controller bars interpolate across three stops (`theme::volume_colour`):

- `0%` blue `#3a6cf0` → `50%` purple `#9a48d8` → `100%` red `#ec3a3a`
- Muted hits use neutral grey `MUTED_HIT` (`#858585`)

Custom accent and focus colours automatically elevate to a **4.5:1** contrast floor when drawn as text or focus outlines (`Palette::accent_text`, `Palette::accent_text_on`, `Palette::focus_text`).

Every scheme keeps error text at 4.5:1 on `panel` and `chrome`, side text (`muted`) at 4.5:1 there and on the toolbar, `disabled` at 3:1 on `control`, and the outline of an empty box at 3:1 on `chrome` (`schemes::native_palette`). On any other fill, lift the ink with `schemes::text_on`. The accent as an edge, a mark or a wash is `Palette::accent_mark`. Inside a switched-off `ui`, which egui fades by half, use `theme::off_ink`.

The toolbar, the panel buttons, the difficulty strip, Media and the Mixer take a lit button's fill, edge and ink from `ribbon::active_face`. Tabs and pills (`chrome::pill`, `segmented_tabs`) use `selected`; a pill in the toolbar sets `lit` for the soft blue. Paused Follow is solid yellow.

Selected hits are pink everywhere: the count in the status bar, the transport, the strip and the Inspector, and the box in the Volume lane (`Palette::hit_selection_text`). Only the circles and sliders on the Song row keep the yellow edge of the osu! editor. The Mixer works its colors out from the palette in `mixer/look.rs`; only the Hitsounds orange, the meters and the grey fader caps are its own.

### Drum kit colors

Each drum row has an instrument kind (from its name, e.g. `Floor Tom`, `HH Pedal`) and a standard color for that kind. All colors are at least **3:1** against the lane background of every built-in scheme. The table lives in `crates/dawsu-hitsounding/src/colors.rs` (`DRUM_KIND_COLORS`).

| Kind | Color | Kind | Color |
| --- | --- | --- | --- |
| Kick | `#ff5a52` red | Pedal Hat | `#2a9fb3` cyan (darkest) |
| Snare | `#ff9f43` orange | Closed Hat | `#3cc4d8` cyan |
| Clap | `#ffcc4d` amber | Open Hat | `#8fe8f2` cyan (lightest) |
| Rim | `#d9a92e` amber | Ride | `#5b8cff` blue |
| High Tom | `#9be37a` green (light) | Crash | `#a67cff` violet |
| Mid Tom | `#5cc46a` green | China | `#e05fd0` magenta |
| Floor Tom | `#3d9a52` green (dark) | Splash | `#f08ae6` magenta |
| Perc | `#7fa8a3` teal-grey | FX | `#ff7aa8` pink |
| Other | `#9e9e9e` grey (the default lane grey) | | |

- A Drums view lane shows its drum row's own color, else a color set on the osu! lane, else the kind's standard color. Lanes with no drum row keep their lane color.
- On a Drums view lane of a drum row, the lane color controls (Ctrl+Alt+wheel, the color popover, the lane menu's `Instrument color` dialog, `Reset lane color`) set or clear the instrument's own color. They never change the osu! lane color, which the Hitsounds view shows: after a reset the drum lane shows that osu! lane color if one is set, else the standard color.
- The swatch in Drum Map Setup sets the row's own color. The drum map keeps it: it is saved in the `.dawsudrum` file and the session, and it follows the instrument (same kind and name) to another drum map or a rebuilt kit.

## Typography and spacing

- **Typefaces:** Embedded variable `Inter` (`Regular`, `Medium` 500, `SemiBold` 600) for UI chrome and `Roboto Mono` for timestamps, BPM, and numeric readouts.
- **Text styles:** `Small` 11 px, `Monospace` 12 px, `Body` 13 px, `Button` 13 px Medium, `Heading` 15 px SemiBold (window titles).
- **Geometry:** 1 px structural borders, `item_spacing (8, 6)`, `button_padding (8, 4)`, `window_margin 12`, `menu_margin 6`.

### Shared style (one look for every window, menu and button)

All tokens live in `apps/native/src/theme.rs`; never hand-build a frame, radius or shadow elsewhere. One corner radius (owner, 2026-12-12): every rounded rect uses `RADIUS_SMALL`, `RADIUS_PANEL` or `RADIUS_MARK`, never a number (`smoke_tests/one_radius.rs` checks the source).

| Token | Value | Used for |
|---|---|---|
| `RADIUS_SMALL` / `CONTROL` | 3 px radius | buttons, fields, pills, tiles, switches, toolbar groups |
| `RADIUS_PANEL` / `POPOVER` / `DIALOG` | 4 px radius | panels, cards, menus, popovers, toasts, dialogs, floating windows |
| `RADIUS_MARK` | 2 px radius | thin data marks: meter bars, ticks, notes, slider tracks, accent bars |
| `GAP` | 8 px | spacing unit between controls |
| `INSET` | 16 px | dialog side inset |
| `BUTTON_H` | 30 px | dialog buttons |
| `MENU_ROW_H` | 24 px | one menu row |
| `PANEL_HEADER` | 36 px | panel title rows |

- **Surfaces:** `theme::surface()` is the one raised surface (`panel` fill, 1 px `major` edge, 4 px radius, soft shadow). Dialogs use `chrome::modal_frame` / `ModalSpec` (title row, body, footer with `primary_button` / `secondary_button` / `danger_button`) on that surface over `theme::scrim()`. Menus, popovers and toasts use `theme::popover()` (the surface at 4 px radius with a 6 px inset); egui's own menus get the same look from the visuals.
- **Menus:** call `theme::menu(ui)` first in every menu and popup list: 24 px rows, 3 px apart, 8 px side padding, `hover` highlight.
- **Guard:** `apps/native/tests/architecture.rs` (`floating_surfaces_use_the_shared_frames`) fails on a raw `Modal::new`, `Frame::popup`, `Frame::menu` or `Shadow {` outside `theme.rs`, `chrome.rs` and `palette.rs`.
- **Status bar** uses the `chrome` fill, the same as the top bar.

### One look for each control

Picked by the owner from pictures on 2026-12-23. The shared pieces are in `apps/native/src/controls.rs` and `chrome.rs`; `smoke_tests/one_look.rs` reads the source and fails when a window makes its own.

| Control | Look | Use |
|---|---|---|
| A setting that is on or off | switch | `chrome::switch_row` |
| Ticking items in a list | checkbox. Rows in the menu bar keep a tick too | `ui.checkbox` |
| Pick one | one frame around all choices, the picked one on `selected` with accent text | `controls::Pick`, `pick_value`, `chrome::segmented_tabs` |
| A button that is on or off (Loop, Unused) | the border of a normal button; lit with the fill of `ribbon::active_face` and an accent edge | `controls::toggle` |
| A toolbar button with only an icon | no box while it is off, `ribbon::active_face` while it is on | `controls::icon_toggle` |
| The tabs of the bottom panel, Volume (Velocity) and Mixer | the picked one on `selected` with an accent line under it, in the same corner whichever is open | `controls::panel_tabs` |
| Slider | a 4 px line filled with the accent up to a round knob. Hit volume is pink, since pink means selected hits. Snap takes the color of the snap under the mouse | `controls::slider`, `paint_slider` |
| A button you cannot click | only a 1 px line, no fill | `controls::add_enabled` and `enabled_ui` instead of egui's own; `chrome::off_edge` in a painted button |
| Small arrow: opens a list, folds a group, sorts | two thin lines | `controls::paint_arrow`, `arrow`, `combo`, `submenu`, `submenu_button`, `fold_arrow` |
| The X that closes something | 28 × 28 px, in the corner | `chrome::close_button`, `corner_close`, `close_at` |
| Zoom | magnifier out, magnifier in, Fit. The slider between them only on the timeline and in Export | `zoom_sliders::buttons`, `time_strip` |
| Search box | magnifier, text, a small × that clears it | `list_filter::field` |
| Buttons under a window | extra buttons at the left; Cancel and the main button at the right. Blue only for the button that does something: Close and Done are grey | `m.footer` |
| Speaker in the Overview | a lit box around the difficulty you hear, blue for the open one, yellow for the one picked with S | `overview_screen/listen.rs` |
| Message | yellow for something you have to do first, red when something went wrong | `toasts::Input::tone` |
| Size of a small button | the click area is at least 24 × 24 px, also when the drawing is smaller. The rows of `Pick::SMALL` in popups are 20 px high | `ui.interact` around the drawing |

### Motion

- **Hit placement pop:** a hit placed with the pointer grows from 70 % to full size with a slight overshoot and fades in over **120 ms**.
- **Drag glide:** while a drag moves the selection, the selected diamonds glide the last snap step over **90 ms**.
- Both run only while a pointer stroke edits (never on open, undo or paste), and only for up to 24 new hits at once. State changes only when the scene changes; painting allocates nothing per frame, and the window asks for frames only while an animation runs (`repaint.rs`, `animating`).
- **Reduce motion** (Preferences) or an `animation_time` of 0 turns both off: hits appear at once.

## Layout zones

Default launch window is **`1600×900`**; minimum readable editing layout is **`1024×640`** (both side panels total 532 px by default, leaving 492 px for the timeline).

**Resizable panels:** drag the inner edge of the Left Inspector (220–440 px, default 264), the Side Panel (236–480 px, default 268) or the top edge of the bottom Volume (96–360 px, default 160) / Mixer (160–560 px) panel. The edge shows an accent line and a resize cursor; a double-click gives the default size back. The side panels always leave the timeline at least 420 px (both shrink in proportion on a small window). Sizes are UI settings, not map data: they are saved on release to `panel-sizes.json` in the data folder (`apps/native/src/panel_sizes.rs`). Detached Map Preview opens at **`560×440`**. Both side zones and the bottom Volume/Mixer panel collapse cleanly and return their space to the timeline.

**Resizable toolbar groups:** each workspace toolbar group (Modes, Tools, Vol, Audition, Snap, Event Color, Playhead, Default hitsounding, the Keysounds groups) has a dotted grip on its right edge. Drag it to the left and the group drops its labels (icons with tooltips only); drag it back and the labels return; a double-click gives the labels back. Narrow groups are UI settings, saved on release to `toolbar-groups.json` in the data folder (`apps/native/src/toolbar_groups.rs`). `Vol` stays in the row at every width.

1. **Top bar (`52 px`):** Clickable musical-note Home logo (returns to Start screen without dropping unsaved edits), application menus (folding into a single `Menus` button when narrow), map chip + `Ctrl+K` Search pill, **window-centered Transport** (jump, cycle, stop, play, tap-record, clickable/`Ctrl+G` time readout, modding timestamp copy, BPM/meter/speed), the `Focus | Studio` switch right of the Transport (the mode in use lit with the accent; `F | S` in a narrow window, never in a `…` menu), and right-side actions (`Export…`, `Save`, Overview `F2`).
2. **Workspace ribbon (`43 px`, 3 regions, `Focus` / `Studio` presets):**
   - *Pinned Left:* Palette C `Modes` (`Hitsounds | Drums | Keysounds` with Coral/Amber/Teal highlights and compact inline `Kit` trigger inside `Drums`).
   - *Scrollable Center:* `Studio` shows the full DAW controls (Drum VST3 slot when active, Event Color swatch, 7 editing Tools, Insert Volume, Audition & Object lines, Playhead controls, Snap & Grid, and Keysounds 1024 px instrument well, `2` Scissor / `3` Pencil, `Ghosts`, and `Alt+K` 1-octave scale piano). `Focus` trims the `Hitsounds` tab to `Select / Draw / Erase`, Insert Volume, Audition, and Snap & Grid; the `Focus | Studio` switch is in the top bar.
   - *Pinned Right:* `Compact toolbar` toggle and 3-zone visibility toggles (`Left Inspector`, `Volume and Mixer`, `Side Panel`).
3. **Left Inspector (`264 px` default, resizable, collapsible):** Selection card (including direct **Slider body sounds** controls), **What plays here?** playback summary, Lane & Sample settings (with **Edit sample…** launching the built-in Sample Editor), docked/detachable Map Preview, and Keysounds track/instrument controls.
4. **Center workspace:** Shared Base & difficulty strip; timeline ruler, frequency-coloured waveform, hit objects (with zoomed slider tick dots and right-click slider-span popover), colourable & smoothly drag-reorderable sample-set folders and multi-drag sample lanes (with playhead hit lighting honouring **Reduce motion**, or Drums view, Keysounds piano roll, or read-only Mapset Overview); collapsible bottom **Volume / Mixer** panel (`Per-note | Line` volume toggle, per-strip faders, meters, M/S, VST3 insert FX slots); overview strip with bottom-right time-zoom and right-edge lane-height sliders.
5. **Side Panel / Right Zone (`268 px` default, resizable, collapsible, closed by default on first run):** Tabbed `Media | History | Bookmarks | Difficulty` (output diagnostics and 1-click Mute empty slider ends).
6. **Status bar (`32 px`):** Playback speed (`25%`–`150%`) and `Pitch` toggle, Playing/Stopped state, selection count, disk-change/problem prompts, hover-zone shortcut hints (or status/error text), hit/lane counts, tap-record pill, Musical Typing (`Alt+K`) badge, and audio output trigger. (The non-blocking Bancho `.osz` upload-size budget bar lives in Export Review, Export `.osz`, and Keysounds bounce dialogs.)

## Interaction, empty states, errors, and accessibility

- **Keyboard & focus:** Standard widget focus rules; open modals and focused text fields capture typing keys before timeline shortcuts. `Ctrl+K` opens the Command Palette, `F1` searches every shortcut and mouse action, right-click opens the quick tool picker, dropdown pickers support zero-click type-to-filter, and users choose between DAW-like and osu! key presets.
- **Empty / Start screen:** With no difficulty open (or via `File › Start screen` or the clickable top-left Home logo), the Start screen is the song list: one row for each mapset with its hits on a strip as long as the song, one song unfolded, the search and filters above it, Open file, Open from osu! and Practice mapset in the top bar, and the 4 setup steps, the drop hint and the keys below it. Unsaved copies are Restore and Discard on their song. No decorative cards or fabricated maps appear inside the editor.
- **Errors & write feedback:** Errors name the failed action in `error` red (`#ff453a`) or explicit toasts, keep the open document and undo stack intact, and never silently close failing dialogs. Background Save, Export, and `.osz` writes announce completion once via toasts.
- **Export window:** One row per difficulty: switch, name, what happens to its hits, Listen. A click opens the row with a small timeline (`export/hit_timeline.rs`). A green filled diamond is copied, a yellow hollow one does not fit, a small grey one has no object, so shape and colour both tell. Settings open on the side, so the counts change in view. The window keeps its height when a row opens, and closes after a good write.
- **Accessibility status:** Keyboard-first shortcuts, visible focus outlines, enforced 4.5:1 text contrast for custom accent/focus colours across all 6 schemes, and explicit text/icon cues alongside colour. Full native screen-reader tree semantics in `egui` remain basic and unverified.

## Sources

- Toolkit & dependencies: `apps/native/Cargo.toml:23-32`
- Default window & Map Preview viewports: `apps/native/src/lib.rs:119-137`, `apps/native/src/lib.rs:1348-1362`
- Palette tokens, volume gradient, typography & visuals: `apps/native/src/theme.rs:13-160`, `apps/native/src/theme.rs:176-251`
- Built-in colour schemes & contrast enforcement: `apps/native/src/schemes.rs:322-385`, `apps/native/src/theme.rs:114-130`
- Modal chrome (`4 px` radius): `apps/native/src/chrome.rs:242-259`, `apps/native/src/chrome.rs:372-375`
- Top bar & centered transport: `apps/native/src/lib.rs:1009-1037`, `apps/native/src/top_bar.rs:1-90`
- Edge-pinned 3-region ribbon & `Focus`/`Studio` presets: `apps/native/src/ribbon.rs:1-25`, `apps/native/src/ribbon.rs:151-225`, `apps/native/src/workspace_preset.rs:1-51`
- Cubase 3-Zone layout & status bar: `apps/native/src/editor_screen.rs:50-104`, `apps/native/src/workspace_zones.rs:1-25`, `apps/native/src/status.rs:151-299`
- Start screen: `apps/native/src/start.rs`, `apps/native/src/start/list.rs`, `apps/native/src/start/song_row.rs`, `apps/native/src/start/open_song.rs`
- Background write toasts & non-blocking `.osz` budget probe: `apps/native/src/announce.rs:23-70`, `apps/native/src/budget_bar.rs:1-70`
