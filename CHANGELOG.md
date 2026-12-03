# Changelog

## Unreleased

### Changed
- The Side Panel (Media, Mixer and the other right-hand tabs) now starts closed, so the timeline gets the
  width. Open it from the **Side Panel** button in the top bar. If you had it open before, it stays open.
- The Inspector's **Batch Volume & Scale** section shows only when hits are selected or a range is marked.
  **Edit range…** and **Scale by volume…** are still in the **Edit** menu.
- Zoom moved to the timeline's corners, as in Cubase: the time zoom (**−**, slider, **+**, **Fit**) sits at
  the bottom right beside the overview strip, and a **Lane height** slider sits on the lanes' right edge.
  The status bar's zoom slider and Fit, and the ruler corner's zoom, Fit all and lane-height buttons are
  gone. Ctrl+wheel and **View › Fit difficulty** still work.
- The Media table's columns are now **Name | Folder | Length**. **Folder** shows each sample's top folder
  in the library (`—` for files at its root) and sorts by it. The Rate column is gone; the **Rate** filter
  is still in **Filters**.
- **Drum Map Setup** uses plain headers: **Mute**, **Listen**, **Sample** and **osu! lane** (hover for the
  Cubase term, e.g. "Mute (M)"). **In note**, **Out note** and **Channel** are hidden until you tick
  **Show MIDI columns**. The cells now line up under their headers.
- The top bar's transport now sits on the window's centre line. On narrower windows (about 1700 px and
  less) the six menus fold into one **Menus** button that holds File, Edit, Playback, Map, View and Help.

### Fixed
- **G** / **H**, **View › Zoom out / Zoom in** and their command-palette entries zoom the timeline again, by
  the same steps as the corner **−** / **+** buttons, keeping the playhead in place when it is on screen.

### Removed
- **Drum hit detection** (`Map › Drum hit detection…`) and the **Node graph** (`Map › Node graph…`, Simple Flow,
  Raw Blocks) are gone. The osu! Ranking Criteria forbid automated hitsound placement, so dawsu! no longer
  detects or places hits for you.
- Preferences › VST3: the "Use VST3 sounds for drum map" switch is gone. It only routed detected hits to a
  `Drum Map (VST3)` keysound track.
- Project files saved by older builds still open. Their drum detection lanes and node graph bindings are
  ignored and left out on the next Save.
- Existing `.dawsugraph` recipe files are no longer read. dawsu! does not delete them; remove them by hand if
  you want.

- **Pattern stamp…** (`Edit` menu) and the Inspector's **Rhythm Gallery** are gone. Use **Repeat…** or
  copy and paste to repeat a groove.

### Kept
- **Separate drums (AI)…**, **Attach drum stem…**, **Clear drum stem** and the `T` Song/Drums toggle stay as a
  listening and waveform aid. They never place hits.
