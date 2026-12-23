---
name: daw-ui-presets
description: >
  DAW interaction and look conventions for dawsu!, with a preset for each major DAW (Logic,
  Studio One, Cubase, Bitwig 6, Ableton, REAPER, FL Studio) plus dawsu's own DAW and osu!
  presets. Use when designing or changing dawsu's timeline, piano roll, velocity lane, ruler
  markers, meters, tool keys, mouse-wheel or modifier gestures; when building /grill-with-pics
  options for those; or when asked "how do other DAWs do X".
---

# DAW UI presets for dawsu!

Full evidence and per-row sources live in the project's DAW UI presets research notes (see `AGENTS.local.md` for local vault paths if configured).

Tags:
- **[off]**: the vendor's own docs.
- **[gd]**: a third-party guide.
- **[fm]**: a forum post.
- **—**: unknown.

Never present a [gd] or [fm] row as fact. Say it is unconfirmed, or ask the owner to check it in the app.

## 1. Fixed rules (presets never change these)

- **Pure-Rust UI and state:**
  - `apps/native` renders the timeline, ruler, grid, piano roll, velocity/volume lane, markers, and chrome with `eframe`/`egui`.
  - Domain and editing state live in `crates/` (exposed to `apps/native` through `ViewStateToken` / `SceneSnapshot`).
- **Commit on release.** Preview on every change. Send one action, which makes one undo step, when the pointer is released.
- **Colour meanings in dawsu.** Don't reuse these for anything else:

  | Colour | Meaning |
  |---|---|
  | Accent, cyan `#5ac8fa` by default (`accent`) | Bookmarks |
  | Grey `#8e8e96` (`locator`) | Locators |
  | Yellow `#ffd60a` (`warning`, `cycle`) | Cycle, solo, chord-conflict ▼ |
  | Amber `#f59e0b` | Output-problem squares |
  | Teal `#4fd8d0`, see-through (`teal`) | Object lines |
  | White | Selection ring, playhead |

- **Velocity colour** (decided in slice 4): `hsl(215 + 145·(v−1)/126, 85%, 62%)`, blue to red, no fade.
  - Hollow: `synced:false`.
  - Grey: muted, or `synced:null`.
  - Bars mirror their notes.
- **Theme tokens, not raw colours** in new UI code (use `apps/native/src/theme.rs` palette tokens).
- **Every control** has an accessible name and a hit area larger than what is drawn. Draw the dragging, active and focus states, not only hover.
- **Value controls:** bipolar values fill from the centre, and frequency controls use a log scale.

## 2. Choosing a preset

dawsu ships two key presets:
- **DAW:** Ableton-, Cubase- and Bitwig-like.
- **osu!:** osu! editor habits.

When a design choice depends on habit, offer options labelled by DAW ("Cubase-like", "Logic-like"), lead with the one that matches dawsu's current preset, and cite the tag. Make a preset its own option only when its behaviour really differs (for example REAPER's plain-wheel zoom).

## 3. Preset tables

### Tool keys

| Preset | Keys |
|---|---|
| dawsu DAW | 1–4 with hold-key quasimodes; 3 = Draw |
| dawsu osu! | 2 = Draw |
| Cubase | 1 select, 2 range, 3 split, 4 glue, 5 erase, 7 mute, 8 draw [off] |
| Bitwig 6+ | 1 pointer, 2 time select, 3 pencil, 4 spray, 5 knife, 6 eraser, 7 audition, 8 step input [off]. Before 6.0: 1–5 = pointer, time, pen, eraser, knife |
| Studio One / Fender Studio Pro | 1 arrow (press again to cycle alternatives), 2 range, 4 eraser [off]; 3 split, 5 paint, 6 mute, 7 listen [gd]. Hold Ctrl/Cmd for the alternative tool [off] |
| Logic | `T` opens a tool menu, then a letter: P pencil, E eraser, I scissors, R marquee [off]. Hold Ctrl+Cmd for the Velocity tool [off] |
| FL Studio | P draw, B paint, D delete, E select, C slice, T mute, Z zoom; Alt bypasses snap [off] |
| Pro Tools | F5 zoom, F6 trim, F7 select [off]; F8 grab, F9 scrub, F10 pencil [off, 10.0 only] |
| Ableton | No palette; `B` toggles Draw [off] |
| REAPER | No palette; mouse modifiers decide [fm] |

### Mouse wheel (plain / Shift / Ctrl / Alt)

| Preset | Plain | Shift | Ctrl / Cmd | Alt / Option |
|---|---|---|---|---|
| dawsu DAW | Scroll; scrolls pitch over the roll | Pan time | Zoom time (Ctrl+Shift: lane height) | — |
| dawsu osu! | Seek | — | Change snap | — |
| Common standard | Vertical scroll | Horizontal scroll | Zoom time | — |
| Ableton 12 | Scroll | Horizontal [fm] | Zoom time [off] | Track height [off] |
| Cubase | Scroll | Horizontal [fm] | Zoom [off] | Vertical zoom [fm] |
| FL Studio (piano roll) | Scroll | Horizontal; over a note, nudge [off] | Zoom time [off] | Vertical zoom; over a note, its velocity [off] |
| Bitwig | Scroll [off] | — | Ctrl+Alt zooms [off]; Ctrl alone [fm] | Scroll time [vendor Q&A]. Drag on the ruler to zoom [off] |
| Pro Tools | Scroll | Horizontal [fm] | — | Zoom time [off] |
| Logic | Scroll | — | — | Modifier unknown: Apple doesn't document it. Option [fm] |
| **REAPER** | **Zoom time** [off] | — | Track height [off] | Horizontal scroll [off] |

### Velocity colour

| Preset | Model |
|---|---|
| dawsu / Logic / Studio One | Hue: Logic is cool to warm, Studio One purple to red [off] |
| Cubase | Event Colors menu (Velocity, Pitch, Channel, Part, Scale/Chords), editable [off] |
| Bitwig | Meter-style range, or pitch class with velocity as saturation [off] |
| Ableton | Saturation: soft notes are paler [off] |
| FL Studio | Darker when soft [fm] |

### Velocity ramp

| Preset | Gesture |
|---|---|
| dawsu | Shift+drag is linear; +Alt eases in, +Ctrl eases out; the wheel bends ±0.25 up to ±2 |
| Ableton | In Draw mode, Ctrl/Option+drag draws a line [off] |
| Cubase | Line tool, Line or Parabola mode; Ctrl reverses, Alt moves, Shift changes the exponent [off] |
| FL Studio | Scale Levels (Alt+X, with Tension); Alt+wheel on a note; no ramp gesture [off]. "Gradient" [gd] |
| Logic | Velocity tool drag keeps the differences; Option+Shift sets one value; no line gesture documented [off] |
| REAPER | Alt+drag on a note; paint the lane [off / fm] |

### Markers

- **Logic:** Marker and Arrangement tracks [gd].
- **Ableton:** locators that follow musical time [gd].
- **Cubase:** marker track with cycle markers [gd].
- **REAPER:** `M` adds a marker, and regions are separate [gd].
- **Bitwig:** cue markers [off].
- **Colour defaults:** none documented.

### Meters

- No vendor documents its defaults.
- Common zones: green below −18 dBFS, yellow up to −6 to −10, red above.
- dawsu already has nonlinear EBU / REAPER-style meters with peak hold.

## 4. Known gaps

These can only be settled in the app itself:
- Logic's wheel modifier and whether it has a velocity line gesture.
- Shift+wheel in Ableton, Cubase and Pro Tools.
- Studio One keys 3, 5, 6 and 7.
- REAPER's pencil.
- Meter and marker colour defaults.

When one of these decides a design, ask the owner to check it rather than guessing.
