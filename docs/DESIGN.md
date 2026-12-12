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
| Active accent & focus | `accent` / `accent_ink` / `focus` | `#5ac8fa` / `#08080a` / `#8ee0ff` |
| Transport & status | `play` / `warning` / `error` | `#34c759` / `#ffd60a` / `#ff453a` |
| Cycle & locators | `locator` / `cycle` / `reverse` | `#8e8e96` / `#ffd60a` / `#ff453a` |
| Sound-family accents | `kick` / `hat` / `percussion` / `clap` / `teal` | `#f1ad67` / `#9c9cfc` / `#a7d67d` / `#e28dd1` / `#4fd8d0` |

### Hit volume colours

Hit diamonds and volume controller bars interpolate across three stops (`theme::volume_colour`):

- `0%` blue `#3a6cf0` → `50%` purple `#9a48d8` → `100%` red `#ec3a3a`
- Muted hits use neutral grey `MUTED_HIT` (`#858585`)

Custom accent and focus colours automatically elevate to a **4.5:1** contrast floor when drawn as text or focus outlines (`Palette::accent_text`, `Palette::accent_text_on`, `Palette::focus_text`).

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
- **Text styles:** `Small` 11 px, `Monospace` 12 px, `Body` / `Button` 13 px, `Heading` 20 px.
- **Geometry:** 1 px structural borders, `6 px` widget corner radius (`10 px` on modals), `item_spacing (8, 6)`, `button_padding (8, 4)`.

## Layout zones

Default launch window is **`1600×900`**; minimum readable editing layout is **`1024×640`** (both side panels total 532 px, leaving 492 px for the timeline). Detached Map Preview opens at **`560×440`**. Both side zones and the bottom Volume/Mixer panel collapse cleanly and return their space to the timeline.

1. **Top bar (`52 px`):** Clickable musical-note Home logo (returns to Start screen without dropping unsaved edits), application menus (folding into a single `Menus` button when narrow), map chip + `Ctrl+K` Search pill, **window-centered Transport** (jump, cycle, stop, play, tap-record, clickable/`Ctrl+G` time readout, modding timestamp copy, BPM/meter/speed), and right-side actions (`Default` hitsounding toggle, `Export…`, `Save`, Overview `F2`).
2. **Workspace ribbon (`43 px`, 3 regions, `Focus` / `Studio` presets):**
   - *Pinned Left:* Palette C `Modes` (`Hitsounds | Drums | Keysounds` with Coral/Amber/Teal highlights and compact inline `Kit` trigger inside `Drums`).
   - *Scrollable Center:* `Studio` shows the full DAW controls (Drum VST3 slot when active, Event Color swatch, 7 editing Tools, Insert Volume, Audition & Object lines, Playhead controls, Snap & Grid, and Keysounds 1024 px instrument well, `2` Scissor / `3` Pencil, `Ghosts`, and `Alt+K` 1-octave scale piano). `Focus` trims the `Hitsounds` tab to `Select / Draw / Erase`, Insert Volume, Audition, and Snap & Grid, with a 1-click `Studio ▸` switch on the right.
   - *Pinned Right:* `Studio ▸` switch (added on the left in `Focus` mode), `Compact toolbar` toggle, and 3-zone visibility toggles (`Left Inspector`, `Volume and Mixer`, `Side Panel`).
3. **Left Inspector (`264 px`, collapsible):** Selection card (including direct **Slider body sounds** controls), **What plays here?** playback summary, Lane & Sample settings (with **Edit sample…** launching the built-in Sample Editor), docked/detachable Map Preview, and Keysounds track/instrument controls.
4. **Center workspace:** Shared Base & difficulty strip; timeline ruler, frequency-coloured waveform, hit objects (with zoomed slider tick dots and right-click slider-span popover), colourable & smoothly drag-reorderable sample-set folders and multi-drag sample lanes (with playhead hit lighting honouring **Reduce motion**, or Drums view, Keysounds piano roll, or read-only Mapset Overview); collapsible bottom **Volume / Mixer** panel (`Per-note | Line` volume toggle, per-strip faders, meters, M/S, VST3 insert FX slots); overview strip with bottom-right time-zoom and right-edge lane-height sliders.
5. **Side Panel / Right Zone (`268 px`, collapsible, closed by default on first run):** Tabbed `Media | History | Bookmarks | Difficulty` (output diagnostics and 1-click Mute empty slider ends).
6. **Status bar (`32 px`):** Playback speed (`25%`–`150%`) and `Pitch` toggle, Playing/Stopped state, selection count, disk-change/problem prompts, hover-zone shortcut hints (or status/error text), hit/lane counts, tap-record pill, Musical Typing (`Alt+K`) badge, and audio output trigger. (The non-blocking Bancho `.osz` upload-size budget bar lives in Export Review, Export `.osz`, and Keysounds bounce dialogs.)

## Interaction, empty states, errors, and accessibility

- **Keyboard & focus:** Standard widget focus rules; open modals and focused text fields capture typing keys before timeline shortcuts. `Ctrl+K` opens the Command Palette, `F1` searches every shortcut and mouse action, right-click opens the quick tool picker, dropdown pickers support zero-click type-to-filter, and users choose between DAW-like and osu! key presets.
- **Empty / Start screen:** With no difficulty open (or via `File › Start screen` or the clickable top-left Home logo), the Start screen presents Open difficulty, Import `.osz`, Open from osu!, Try practice mapset, OS drag-and-drop intake, the 4-step Ready checklist, crash recovery prompts, and `osu!.db` Songs search. No decorative cards or fabricated maps appear inside the editor.
- **Errors & write feedback:** Errors name the failed action in `error` red (`#ff453a`) or explicit toasts, keep the open document and undo stack intact, and never silently close failing dialogs. Background Save, Export, and `.osz` writes announce completion once via toasts.
- **Accessibility status:** Keyboard-first shortcuts, visible focus outlines, enforced 4.5:1 text contrast for custom accent/focus colours across all 6 schemes, and explicit text/icon cues alongside colour. Full native screen-reader tree semantics in `egui` remain basic and unverified.

## Sources

- Toolkit & dependencies: `apps/native/Cargo.toml:23-32`
- Default window & Map Preview viewports: `apps/native/src/lib.rs:119-137`, `apps/native/src/lib.rs:1348-1362`
- Palette tokens, volume gradient, typography & visuals: `apps/native/src/theme.rs:13-160`, `apps/native/src/theme.rs:176-251`
- Built-in colour schemes & contrast enforcement: `apps/native/src/schemes.rs:322-385`, `apps/native/src/theme.rs:114-130`
- Modal chrome (`10 px` radius): `apps/native/src/chrome.rs:242-259`, `apps/native/src/chrome.rs:372-375`
- Top bar & centered transport: `apps/native/src/lib.rs:1009-1037`, `apps/native/src/top_bar.rs:1-90`
- Edge-pinned 3-region ribbon & `Focus`/`Studio` presets: `apps/native/src/ribbon.rs:1-25`, `apps/native/src/ribbon.rs:151-225`, `apps/native/src/workspace_preset.rs:1-51`
- Cubase 3-Zone layout & status bar: `apps/native/src/editor_screen.rs:50-104`, `apps/native/src/workspace_zones.rs:1-25`, `apps/native/src/status.rs:151-299`
- Start screen & Ready checklist: `apps/native/src/start.rs:1-119`
- Background write toasts & non-blocking `.osz` budget probe: `apps/native/src/announce.rs:23-70`, `apps/native/src/budget_bar.rs:1-70`
