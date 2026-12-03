# Changelog

## Unreleased

### Changed
- The Side Panel (Media, Mixer and the other right-hand tabs) now starts closed, so the timeline gets the
  width. Open it from the **Side Panel** button in the top bar. If you had it open before, it stays open.
- The Inspector's **Batch Volume & Scale** section shows only when hits are selected or a range is marked.
  **Edit range…** and **Scale by volume…** are still in the **Edit** menu.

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
