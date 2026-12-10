//! Keysounds mode (MAP.md W3-2): the keysound tracks the backend keeps for the map as a piano roll.
//! The data is the backend's own summary (`Application::keysounds_action`, the call the Tauri
//! `keysounds_action` command makes), cached and replaced by each action's answer. The helpers
//! below are ported from `lib/midi.js`, `lib/rollPaint.js`, `lib/rollSnap.js` and `lib/keysounds.js`.

use crate::colour::js_round;
use eframe::egui::Color32;
use serde::Deserialize;
use serde_json::{Value, json};

/// The keysound summary (`keysound_session::summary`): the tracks, the active one's notes, undo.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Summary {
    pub sidecar_available: bool,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub dirty: bool,
    pub active_track_id: Option<u64>,
    pub chord_conflicts: Vec<Chord>,
    pub tracks: Vec<Track>,
    pub vst3_plugins: Vec<Plugin>,
    pub loaded_plugins: Vec<Value>,
    /// Sync to objects' result: how many notes moved onto an object and how many had none near.
    pub sync_result: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub id: u64,
    pub name: String,
    pub is_drum: bool,
    pub muted: bool,
    pub solo: bool,
    pub color: Option<String>,
    pub note_count: usize,
    pub instrument: String,
    pub has_vst3: bool,
    pub vst3_uid: Option<String>,
    pub vst3_path: Option<String>,
    pub is_soundfont: bool,
    pub soundfont_preset: usize,
    pub soundfont_presets: Vec<String>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Note {
    pub index: usize,
    pub start_ms: f64,
    pub end_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub muted: bool,
    pub color: Option<String>,
    /// Whether Generate places the note on an object; `None` when it never considers it.
    pub synced: Option<bool>,
}

/// A chord: notes of one track landing on one hit object, which osu! plays one sample for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Chord {
    pub time_ms: f64,
    pub track_id: u64,
    pub pitches: Vec<u8>,
    pub suggested_name: String,
}

/// The resolver's two ways (`CHORD_STRATEGIES`): its id, label and what it does.
#[cfg(test)]
pub const CHORD_STRATEGIES: [(&str, &str, &str); 2] = [
    (
        "flatten_polyphonic",
        "Flatten Chord to 1 Polyphonic Sample (Recommended)",
        "Renders all chord notes together into one reusable sample on the hit circle.",
    ),
    ("top_note_only", "Top Note Only", "Keeps the highest melody note on the hit circle and mutes lower voices."),
];

/// Returns whether `track_id` is audible under current Mute and Solo rules.
pub fn is_track_audible(summary: Option<&Summary>, track_id: u64) -> bool {
    let Some(summary) = summary else { return true };
    let Some(track) = summary.tracks.iter().find(|t| t.id == track_id) else {
        return true;
    };
    if track.muted {
        return false;
    }
    let any_solo = summary.tracks.iter().any(|t| t.solo);
    !any_solo || track.solo
}

/// `isTrackVst3Active`: true when `choice` is the VST3 already loaded on `track`.
pub fn is_track_vst3_active(track: Option<&Track>, choice_id: &str, choice_path: &str, fallback_id: &str) -> bool {
    let Some(track) = track.filter(|t| t.has_vst3) else { return false };
    if let Some(uid) = track.vst3_uid.as_deref().filter(|s| !s.is_empty()) {
        return choice_id == uid;
    }
    if let Some(path) = track.vst3_path.as_deref().filter(|s| !s.is_empty()) {
        return !choice_path.is_empty() && choice_path == path;
    }
    !fallback_id.is_empty() && choice_id == fallback_id
}

/// `formatChordPitches`: "C4 + E4 + G4", low to high.
#[cfg(test)]
pub fn format_chord_pitches(pitches: &[u8]) -> String {
    let mut sorted = pitches.to_vec();
    sorted.sort_unstable();
    sorted.iter().map(|p| pitch_name(*p)).collect::<Vec<_>>().join(" + ")
}

/// `chordMarks`: the chords in view as marks on the ruler, left to right: each mark's x and its
/// chords (indexes into `conflicts`); chords under 8 px from a mark share it.
#[cfg(test)]
pub fn chord_marks(conflicts: &[Chord], start: f64, zoom: f64, width: f64) -> Vec<(f64, Vec<usize>)> {
    let mut seen: Vec<(usize, f64)> =
        conflicts.iter().enumerate().map(|(i, c)| (i, (c.time_ms - start) * zoom)).filter(|(_, x)| *x >= 0.0 && *x <= width).collect();
    seen.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut marks: Vec<(f64, Vec<usize>)> = Vec::new();
    for (i, x) in seen {
        match marks.last_mut() {
            Some(last) if x - last.0 < 8.0 => last.1.push(i),
            _ => marks.push((x, vec![i])),
        }
    }
    marks
}

/// `chordMarkTitle`: a mark's tooltip, its chords and where to resolve them.
#[cfg(test)]
pub fn chord_mark_title(chords: &[&Chord]) -> String {
    let mut lines: Vec<String> = chords.iter().map(|c| format!("Chord {}", c.pitches.iter().map(|p| pitch_name(*p)).collect::<Vec<_>>().join(" "))).collect();
    lines.push("Resolve chords from Generate in the Inspector.".into());
    lines.join("\n")
}

/// `generateFooter`: the chord row's text (only while chords need resolving), and whether Generate
/// is off (no model, busy, or no notes).
pub fn generate_footer(chords: usize, any_notes: bool, loading: bool) -> (String, bool) {
    (if chords > 0 { format!("{} to resolve", count(chords, "chord")) } else { String::new() }, loading || !any_notes)
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub path: String,
    pub is_instrument: bool,
}

impl Summary {
    pub fn active(&self) -> Option<&Track> {
        self.active_track_id.and_then(|id| self.tracks.iter().find(|t| t.id == id))
    }
}

/// Runs one keysounds action and returns the new summary (every action answers with it).
pub fn act(app: &mut dawsu_application::Application, payload: Value) -> Result<Summary, String> {
    let answer = app.keysounds_action(&payload)?;
    serde_json::from_value(answer).map_err(|e| format!("Keysounds: {e}"))
}

/// midi.js `whole`: rounded, then clamped (non-numbers are 0).
fn whole(value: f64, low: f64, high: f64) -> f64 {
    let v = if value.is_nan() { 0.0 } else { js_round(value) };
    v.max(low).min(high)
}

// The roll's pitches: C2 (36) at the bottom to C6 (84) at the top.
pub const ROLL_LOW: u8 = 36;
pub const ROLL_HIGH: u8 = 84;
const QUANTIZE_MS: f64 = 125.0;
pub const ROLL_ROW_MIN: f32 = 8.0;
pub const ROLL_ROW_MAX: f32 = 28.0;
const NOTE_EDGE_PX: f64 = 6.0;
const NOTE_MIN_PX: f64 = 4.0;
pub const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub const SCALES: [(&str, &str, &[u8]); 10] = [
    ("chromatic", "Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    ("major", "Major", &[0, 2, 4, 5, 7, 9, 11]),
    ("natural_minor", "Minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("harmonic_minor", "Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("melodic_minor", "Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("dorian", "Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("mixolydian", "Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("pentatonic_major", "Pentatonic Major", &[0, 2, 4, 7, 9]),
    ("pentatonic_minor", "Pentatonic Minor", &[0, 3, 5, 7, 10]),
    ("blues", "Blues", &[0, 3, 5, 6, 7, 10]),
];

/// `scalePitchMask`: bit n set when pitch class n is in the scale on `root`.
pub fn scale_pitch_mask(root: f64, scale: &str) -> u16 {
    let intervals = SCALES.iter().find(|s| s.0 == scale).unwrap_or(&SCALES[0]).2;
    let r = (js_round(if root.is_nan() { 0.0 } else { root }) as i64).rem_euclid(12);
    intervals.iter().fold(0, |mask, &i| mask | 1 << ((r + i64::from(i)) % 12))
}

/// `visibleRollPitches`: the roll's rows, highest first; folded to the scale when asked.
#[cfg(test)]
pub fn visible_roll_pitches(root: f64, scale: &str, fold: bool) -> Vec<u8> {
    let base: Vec<u8> = (ROLL_LOW..=ROLL_HIGH).rev().collect();
    if !fold || scale == "chromatic" {
        return base;
    }
    let mask = scale_pitch_mask(root, scale);
    base.into_iter().filter(|p| mask >> (p % 12) & 1 == 1).collect()
}

pub fn pitch_name(pitch: u8) -> String {
    format!("{}{}", NAMES[usize::from(pitch % 12)], i32::from(pitch / 12) - 1)
}

pub fn is_black_key(pitch: u8) -> bool {
    NAMES[usize::from(pitch % 12)].len() > 1
}

/// `velocityColour`'s hue: blue (215°) at 1 through purple to red (360°) at 127.
pub fn velocity_hue(velocity: f64) -> f64 {
    let v = if velocity == 0.0 || velocity.is_nan() { 1.0 } else { velocity };
    215.0 + 145.0 * (v.clamp(1.0, 127.0) - 1.0) / 126.0
}

/// A note's colour from its velocity, `hsl(hue, 85%, 62%)` as the canvas draws it.
pub fn velocity_colour(velocity: f64) -> Color32 {
    hsl(velocity_hue(velocity), 0.85, 0.62)
}

/// CSS `hsl()` to sRGB.
fn hsl(hue: f64, s: f64, l: f64) -> Color32 {
    let f = |n: f64| {
        let k = (n + hue / 30.0) % 12.0;
        let a = s * l.min(1.0 - l);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    let byte = |c: f64| (c * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(byte(f(0.0)), byte(f(8.0)), byte(f(4.0)))
}

/// `velocityAtY`: the velocity at `y` in a lane `height` tall (127 at the top).
pub fn velocity_at_y(y: f64, height: f64) -> u8 {
    whole(127.0 * (1.0 - y / height.max(1.0)), 1.0, 127.0) as u8
}

/// `sampleVelocityRamp` (lib/pianoRoll.js, mirroring the backend's `apply_velocity_ramp`): the
/// velocity a ramp from `(start, v0)` to `(end, v1)` gives at `t`, or `None` outside it. `curve`
/// bends it: the exponent is 2^curve, curve within ±4.
pub fn sample_velocity_ramp(t: f64, start: f64, end: f64, v0: f64, v1: f64, curve: f64) -> Option<u8> {
    let clamp = |v: f64| js_round(if v == 0.0 || v.is_nan() { 1.0 } else { v }).clamp(1.0, 127.0);
    let (t0, t1, a, b) = if start <= end { (start, end, clamp(v0), clamp(v1)) } else { (end, start, clamp(v1), clamp(v0)) };
    if t < t0 || t > t1 {
        return None;
    }
    let exponent = 2f64.powf(if curve.is_finite() { curve.clamp(-4.0, 4.0) } else { 0.0 });
    let span = t1 - t0;
    let x = if span.abs() < 1e-6 { 1.0 } else { ((t - t0) / span).clamp(0.0, 1.0) };
    Some(clamp(a + (b - a) * x.powf(exponent)) as u8)
}

/// `rampCurve`: Alt eases in (+1), Ctrl eases out (-1), neither keeps `fallback`.
pub fn ramp_curve(alt: bool, ctrl: bool, fallback: f64) -> f64 {
    if alt {
        1.0
    } else if ctrl {
        -1.0
    } else {
        fallback
    }
}

/// `rampMove`: a move during a ramp changes its shape only when Alt or Ctrl is newly pressed, so a
/// wheel bend survives. Returns the curve and the keys' shape.
pub fn ramp_move(curve: f64, keys: f64, alt: bool, ctrl: bool) -> (f64, f64) {
    let now = ramp_curve(alt, ctrl, 0.0);
    (if now != keys && now != 0.0 { now } else { curve }, now)
}

/// `rampBend`: a wheel turn bends the ramp a quarter step, up to ±2.
pub fn ramp_bend(curve: f64, delta: f64) -> f64 {
    if delta == 0.0 { curve } else { (curve + if delta > 0.0 { 0.25 } else { -0.25 }).clamp(-2.0, 2.0) }
}

/// The editor's time axis: `x = (ms - start) * zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeAxis {
    pub start: f64,
    pub zoom: f64,
}

/// The roll's part of the canvas and its pitch axis (`pitches` highest first).
#[derive(Clone, Debug, PartialEq)]
pub struct RollAxis {
    pub top: f64,
    pub height: f64,
    pub row_height: f64,
    pub scroll_y: f64,
    pub pitches: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `noteRect`: a note's box, or `None` when its pitch has no row (folded away).
pub fn note_rect(note: &Note, view: TimeAxis, roll: &RollAxis) -> Option<NoteRect> {
    let row = roll.pitches.iter().position(|p| *p == note.pitch)?;
    Some(NoteRect {
        x: (note.start_ms - view.start) * view.zoom,
        y: roll.top + row as f64 * roll.row_height - roll.scroll_y,
        w: NOTE_MIN_PX.max((note.end_ms - note.start_ms) * view.zoom),
        h: roll.row_height - 1.0,
    })
}

/// `pointAt`: the time and pitch under a point.
pub fn point_at(x: f64, y: f64, view: TimeAxis, roll: &RollAxis) -> (f64, u8) {
    let row = ((y - roll.top + roll.scroll_y) / roll.row_height).floor();
    let last = roll.pitches.len().saturating_sub(1) as f64;
    let at = row.max(0.0).min(last) as usize;
    ((view.start + x / view.zoom).max(0.0), roll.pitches.get(at).copied().unwrap_or(60))
}

/// `visibleNotes` with a plain scan: the notes overlapping `[from, to]`.
fn visible_notes(notes: &[Note], from: f64, to: f64) -> impl Iterator<Item = &Note> {
    notes.iter().filter(move |n| n.end_ms >= from && n.start_ms <= to)
}

/// `hitTest`: the note under a point, the last drawn first, and whether the point is on its
/// resize edge.
pub fn hit_test(notes: &[Note], x: f64, y: f64, view: TimeAxis, roll: &RollAxis) -> Option<(usize, bool)> {
    let reach = NOTE_MIN_PX / view.zoom;
    let at = view.start + x / view.zoom;
    let near: Vec<&Note> = visible_notes(notes, at - reach, at + reach).collect();
    near.iter().rev().find_map(|note| {
        let b = note_rect(note, view, roll)?;
        (x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h).then(|| (note.index, x >= b.x + b.w - NOTE_EDGE_PX.min(b.w / 2.0)))
    })
}

/// `notesAlong`: the notes a pointer's path crosses, sampled every couple of px.
pub fn notes_along(notes: &[Note], from: (f64, f64), to: (f64, f64), view: TimeAxis, roll: &RollAxis) -> Vec<usize> {
    let steps = ((to.0 - from.0).hypot(to.1 - from.1) / (NOTE_MIN_PX / 2.0)).ceil().max(1.0) as usize;
    let mut seen = Vec::new();
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        if let Some((index, _)) = hit_test(notes, from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t, view, roll)
            && !seen.contains(&index)
        {
            seen.push(index);
        }
    }
    seen
}

/// `visibleRows`: the first and last row in view.
pub fn visible_rows(roll: &RollAxis) -> (usize, i64) {
    let first = (roll.scroll_y / roll.row_height).floor().max(0.0) as usize;
    let last = (roll.pitches.len() as i64 - 1).min(((roll.scroll_y + roll.height) / roll.row_height).ceil() as i64 - 1);
    (first, last)
}

/// `maxScrollY`: the furthest the roll scrolls down.
pub fn max_scroll_y(roll: &RollAxis) -> f64 {
    (roll.pitches.len() as f64 * roll.row_height - roll.height).max(0.0)
}

/// `rollWheelAction`: "rows" (Ctrl+Shift: row height), "pitch" (plain: scroll), or nothing (the
/// editor's own zoom, snap and pan).
pub fn roll_wheel_action(delta_y: f64, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Option<&'static str> {
    if delta_y == 0.0 {
        None
    } else if ctrl && shift && !alt {
        Some("rows")
    } else if ctrl || shift || alt || meta {
        None
    } else {
        Some("pitch")
    }
}

/// The editor's Snap as the roll reads it from the scene.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapScene {
    pub snap: bool,
    pub objects: bool,
    pub beats: u32,
    pub divisor: u32,
    /// Tempo sections: start and beat length.
    pub sections: Vec<(f64, f64)>,
    /// Moments: time, and whether an object sits there.
    pub moments: Vec<(f64, bool)>,
}

pub const NOTE_FLOOR_MS: f64 = 20.0;
const FALLBACK_BEAT_MS: f64 = 500.0;

fn whole_ms(ms: f64) -> f64 {
    js_round(ms).max(0.0)
}

impl SnapScene {
    /// The editor's Snap from the scene (`snap`, `snapMode`, `beats`, `divisor`, `sections`, moments).
    pub fn of(scene: &dawsu_application::view::SceneSnapshot) -> Self {
        SnapScene {
            snap: scene.snap,
            objects: scene.snap_mode == "objects",
            beats: scene.beats,
            divisor: scene.divisor,
            sections: scene.sections.as_ref().map(|s| s.iter().map(|&(start, beat, _)| (start, beat)).collect()).unwrap_or_default(),
            moments: scene.moments.times().collect(),
        }
    }

    fn section_at(&self, ms: f64) -> (f64, f64) {
        let mut found = None;
        for &section in &self.sections {
            if section.0 <= ms || found.is_none() {
                found = Some(section);
            }
            if section.0 > ms {
                break;
            }
        }
        found.filter(|s| s.1 > 0.0).unwrap_or((0.0, FALLBACK_BEAT_MS))
    }

    fn step_at(&self, ms: f64) -> (f64, f64) {
        let (origin, beat) = self.section_at(ms);
        (origin, beat * f64::from(self.beats.max(1)) / f64::from(self.divisor.max(1)))
    }

    fn closest_object(&self, ms: f64) -> Option<f64> {
        let mut best = (f64::INFINITY, None);
        for &(time, on_object) in &self.moments {
            if on_object && (time - ms).abs() < best.0 {
                best = ((time - ms).abs(), Some(time));
            }
        }
        best.1
    }

    /// helpers.js `snapToActiveGridInScene` (Rust's `TempoMap::snap`).
    fn snap_to_grid(&self, ms: f64) -> f64 {
        let clamped = ms.max(0.0);
        if !self.snap || self.sections.is_empty() {
            return clamped;
        }
        let active = self.sections.iter().rposition(|s| s.0 <= clamped).unwrap_or(0);
        let after = self.sections.iter().position(|s| s.0 > clamped);
        let (origin, beat) = self.sections[active];
        if beat <= 0.0 {
            return clamped;
        }
        let step = beat * f64::from(self.beats.max(1)) / f64::from(self.divisor.max(1));
        if step <= 0.0 {
            return clamped;
        }
        let grid = (clamped - origin) / step;
        let rounded = if grid < 0.0 { -js_round(-grid) } else { js_round(grid) };
        let mut snapped = origin + rounded * step;
        if snapped < 0.0 {
            snapped += step;
        }
        if let Some(after) = after {
            let next = self.sections[after].0;
            if (clamped - next).abs() <= (clamped - snapped).abs() {
                return next;
            }
        }
        snapped
    }

    /// helpers.js `snapTimeInScene`.
    fn snap_time(&self, ms: f64) -> f64 {
        let clamped = ms.max(0.0);
        if !self.snap {
            clamped
        } else if self.objects {
            self.closest_object(clamped).unwrap_or(clamped)
        } else {
            self.snap_to_grid(clamped)
        }
    }

    /// `placeNote`: a clicked note's start and length.
    pub fn place_note(&self, ms: f64) -> (f64, f64) {
        let at = ms.max(0.0);
        if !self.snap {
            return (whole_ms(at), whole_ms(self.section_at(at).1));
        }
        if self.objects {
            let start = whole_ms(self.snap_time(at));
            return (start, whole_ms(self.section_at(start).1));
        }
        let (origin, step) = self.step_at(at);
        let start = origin + ((at - origin) / step + 1e-6).floor() * step;
        (whole_ms(start), whole_ms(start + step) - whole_ms(start))
    }

    /// `snapNearest`: where a moved start or a resized end lands.
    pub fn nearest(&self, ms: f64) -> f64 {
        whole_ms(self.snap_time(ms))
    }

    /// `noteSnap(...).minLength`: a note is at least one step long (20 ms with Snap off).
    pub fn min_length(&self, ms: f64) -> f64 {
        if self.snap { NOTE_FLOOR_MS.max(whole_ms(self.step_at(ms).1)) } else { NOTE_FLOOR_MS }
    }

    /// `drawEnd`: the end of a note drawn from `(start, length)` and released at `ms`.
    pub fn draw_end(&self, start: f64, length: f64, ms: f64, dragged: bool) -> f64 {
        let click_end = start + length;
        if !self.snap {
            return if dragged { (start + NOTE_FLOOR_MS).max(whole_ms(ms)) } else { click_end };
        }
        click_end.max(self.nearest(ms))
    }

    /// Active snapped step duration in ms at `ms`, or the floor duration when off.
    pub fn step_ms(&self, ms: f64) -> f64 {
        self.step_at(ms.max(0.0)).1
    }
}

/// Computes split cut positions across `(start_ms, end_ms)` for Cubase Scissor `Alt+click`
/// preview and cut-step calculation (`NOTE_FLOOR_MS` minimum segment spacing).
pub fn repeated_split_cuts(start_ms: f64, end_ms: f64, step_ms: f64) -> Vec<f64> {
    let step = step_ms.round().max(NOTE_FLOOR_MS);
    let mut cuts = Vec::new();
    let mut t = start_ms + step;
    while t <= end_ms - NOTE_FLOOR_MS + 1e-6 && cuts.len() < 256 {
        cuts.push(t.round());
        t += step;
    }
    cuts
}

/// `noteDragPayload`: what a finished note drag sends (`move_note` or `resize_note`), or `None`
/// when the note did not change. Without `snap`, the old fixed 125 ms grid.
#[expect(clippy::too_many_arguments, reason = "the JS function's own parameters, kept for the recorded cases")]
pub fn note_drag_payload(
    track_id: u64,
    note: &Note,
    resize: bool,
    dx: f64,
    dy: f64,
    visible: Option<&[u8]>,
    px_per_ms: f64,
    row_px: f64,
    snap: Option<&SnapScene>,
) -> Option<Value> {
    let nearest = |ms: f64| snap.map_or_else(|| js_round(ms / QUANTIZE_MS) * QUANTIZE_MS, |s| s.nearest(ms));
    if resize {
        if dx == 0.0 {
            return None;
        }
        let shortest = snap.map_or(QUANTIZE_MS, |s| s.min_length(note.start_ms));
        let end = (note.start_ms + shortest).max(nearest(note.end_ms + dx / px_per_ms));
        return (end != note.end_ms).then(|| json!({ "kind": "resize_note", "trackId": track_id, "noteIndex": note.index, "endMs": end }));
    }
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    let start = nearest(note.start_ms + dx / px_per_ms).max(0.0);
    let pitch = match visible.filter(|v| !v.is_empty()) {
        Some(visible) => {
            let current = visible
                .iter()
                .position(|p| *p == note.pitch)
                .unwrap_or_else(|| (0..visible.len()).min_by_key(|&i| (i32::from(visible[i]) - i32::from(note.pitch)).abs()).unwrap_or(0));
            visible[whole(current as f64 + js_round(dy / row_px), 0.0, (visible.len() - 1) as f64) as usize]
        }
        None => whole(f64::from(note.pitch) - js_round(dy / row_px), f64::from(ROLL_LOW), f64::from(ROLL_HIGH)) as u8,
    };
    if start == note.start_ms && pitch == note.pitch {
        return None;
    }
    Some(json!({ "kind": "move_note", "trackId": track_id, "noteIndex": note.index, "startMs": start, "pitch": pitch }))
}

/// `findNoteIndex`: the note at this start and pitch after the backend re-sorted the track.
pub fn find_note_index(notes: &[Note], start_ms: f64, pitch: u8) -> Option<usize> {
    notes.iter().find(|n| n.pitch == pitch && (n.start_ms - start_ms).abs() < 1.0).map(|n| n.index)
}

/// `selectionAfterDelete`: the selected note's index once `deleted` are gone.
pub fn selection_after_delete(selected: Option<usize>, deleted: &[usize]) -> Option<usize> {
    let selected = selected.filter(|s| !deleted.contains(s))?;
    Some(selected - deleted.iter().filter(|d| **d < selected).count())
}

fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// `trackCaption`: "Vital · 128 notes".
pub fn track_caption(track: Option<&Track>) -> String {
    let instrument = track.map(|t| t.instrument.as_str()).filter(|i| !i.is_empty()).unwrap_or("No instrument");
    format!("{instrument} · {}", count(track.map_or(0, |t| t.note_count), "note"))
}

/// `emptyRollHint`: the roll's line for a track with no notes.
pub fn empty_roll_hint(track_name: &str, draw_key: Option<&str>) -> String {
    let draw = match draw_key.filter(|k| matches!(*k, "1" | "2" | "3" | "4")) {
        Some(key) => format!("Draw ({key})"),
        None => "Draw".to_string(),
    };
    let name = if track_name.is_empty() { "this track" } else { track_name };
    format!("No notes on {name} yet. Double-click in the roll, or pick {draw}, to place one.")
}

/// `NO_PLUGINS`: what the Inspector says with no VST3 instrument scanned.
pub const NO_PLUGINS: &str = "No VST3 plug-ins found. Install one in the system VST3 folder, then scan again.";

/// `keysoundsStatus`: the instrument host's state for the active track, and its tone.
pub fn keysounds_status(summary: &Summary, track: Option<&Track>, instruments: usize) -> (String, &'static str) {
    if let Some(track) = track.filter(|t| t.is_soundfont) {
        (format!("SoundFont / SFZ ready · {}", track.instrument), "ready")
    } else if instruments == 0 {
        (NO_PLUGINS.to_string(), "warning")
    } else {
        (sidecar_status(summary), if summary.sidecar_available { "ready" } else { "" })
    }
}

/// `sidecarStatus`: the VST3 host's state in one line.
pub fn sidecar_status(summary: &Summary) -> String {
    let loaded = summary.loaded_plugins.len();
    if !summary.sidecar_available {
        "VST3 host not found: notes preview with the built-in tone.".into()
    } else if loaded > 0 {
        format!("VST3 host ready · {} loaded.", count(loaded, "instrument"))
    } else {
        "VST3 host ready · no instrument loaded.".into()
    }
}

/// Musical Typing (`lib/musicalTyping.js`): the computer keyboard as a MIDI keyboard. The home row
/// plays white keys from the base pitch, the row above the black keys; Z and X move an octave, C and
/// V the velocity, Escape turns it off. Keys are named by their physical place (`KeyboardEvent.code`).
pub const KEY_OFFSETS: [(&str, u8); 18] = [
    ("KeyA", 0),
    ("KeyW", 1),
    ("KeyS", 2),
    ("KeyE", 3),
    ("KeyD", 4),
    ("KeyF", 5),
    ("KeyT", 6),
    ("KeyG", 7),
    ("KeyY", 8),
    ("KeyH", 9),
    ("KeyU", 10),
    ("KeyJ", 11),
    ("KeyK", 12),
    ("KeyO", 13),
    ("KeyL", 14),
    ("KeyP", 15),
    ("Semicolon", 16),
    ("Quote", 17),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typing {
    pub enabled: bool,
    pub base_pitch: u8,
    pub velocity: u8,
}

impl Default for Typing {
    fn default() -> Self {
        Typing { enabled: false, base_pitch: 60, velocity: 100 }
    }
}

/// What a key did to Musical Typing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TypingAction {
    Off,
    Octave(u8),
    Velocity(u8),
    /// A key pressed: its pitch and velocity (sounds, and records while armed and playing).
    Note(u8, u8),
    /// A held key repeating: nothing new sounds.
    Repeat(u8, u8),
}

pub fn clamp_base_pitch(pitch: f64) -> u8 {
    (if pitch.is_finite() { js_round(pitch) } else { 60.0 }).clamp(24.0, 96.0) as u8
}

pub fn clamp_velocity(velocity: f64) -> u8 {
    (if velocity.is_finite() { js_round(velocity) } else { 100.0 }).clamp(1.0, 127.0) as u8
}

/// `pitchForKeyCode`: the pitch a key plays from `base`, or `None` for a key that plays nothing.
pub fn pitch_for_code(code: &str, base: f64) -> Option<u8> {
    let offset = KEY_OFFSETS.iter().find(|(c, _)| *c == code)?.1;
    Some((clamp_base_pitch(base) + offset).min(127))
}

/// `octaveLabel`: "C4" for base pitch 60.
pub fn octave_label(base: f64) -> String {
    format!("C{}", i32::from(clamp_base_pitch(base)) / 12 - 1)
}

/// `typingReadout`: what the Typing pill adds while on ("C4 · v100").
pub fn typing_readout(typing: &Typing) -> String {
    format!("{} · v{}", octave_label(f64::from(typing.base_pitch)), typing.velocity)
}

/// `handleMusicalTypingKeyDown`: a key pressed while Musical Typing is on. `held` lists the keys down.
pub fn typing_key_down(state: &mut Typing, held: &mut Vec<String>, code: &str, ctrl: bool, meta: bool, alt: bool, repeat: bool) -> Option<TypingAction> {
    if !state.enabled || ctrl || meta || alt {
        return None;
    }
    match code {
        "Escape" => {
            held.clear();
            state.enabled = false;
            return Some(TypingAction::Off);
        }
        "KeyZ" | "KeyX" => {
            state.base_pitch = clamp_base_pitch(f64::from(state.base_pitch) + if code == "KeyZ" { -12.0 } else { 12.0 });
            return Some(TypingAction::Octave(state.base_pitch));
        }
        "KeyC" | "KeyV" => {
            state.velocity = clamp_velocity(f64::from(state.velocity) + if code == "KeyC" { -10.0 } else { 10.0 });
            return Some(TypingAction::Velocity(state.velocity));
        }
        _ => {}
    }
    let pitch = pitch_for_code(code, f64::from(state.base_pitch))?;
    if repeat || held.iter().any(|h| h == code) {
        return Some(TypingAction::Repeat(pitch, state.velocity));
    }
    held.push(code.to_string());
    Some(TypingAction::Note(pitch, state.velocity))
}

/// `handleMusicalTypingKeyUp`: the key is no longer held.
pub fn typing_key_up(held: &mut Vec<String>, code: &str) -> bool {
    let before = held.len();
    held.retain(|h| h != code);
    held.len() != before
}

/// `typedNoteRecords`: a typed note is recorded only while recording is armed and the song plays.
pub fn typed_note_records(armed: bool, playing: bool, track: Option<u64>) -> bool {
    armed && playing && track.is_some()
}

/// The `KeyboardEvent.code` of an egui key, for the keys Musical Typing reads.
pub fn key_code(key: eframe::egui::Key) -> Option<&'static str> {
    use eframe::egui::Key;
    Some(match key {
        Key::A => "KeyA",
        Key::W => "KeyW",
        Key::S => "KeyS",
        Key::E => "KeyE",
        Key::D => "KeyD",
        Key::F => "KeyF",
        Key::T => "KeyT",
        Key::G => "KeyG",
        Key::Y => "KeyY",
        Key::H => "KeyH",
        Key::U => "KeyU",
        Key::J => "KeyJ",
        Key::K => "KeyK",
        Key::O => "KeyO",
        Key::L => "KeyL",
        Key::P => "KeyP",
        Key::Semicolon => "Semicolon",
        Key::Quote => "Quote",
        Key::Z => "KeyZ",
        Key::X => "KeyX",
        Key::C => "KeyC",
        Key::V => "KeyV",
        Key::Escape => "Escape",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from the originals (lib/midi.js, lib/rollPaint.js, lib/rollSnap.js, lib/keysounds.js)
    /// run in Node, 2026-11-30.
    fn cases() -> Value {
        serde_json::from_str(include_str!("cases/keysounds.json")).unwrap()
    }

    fn f(v: &Value) -> f64 {
        v.as_f64().unwrap()
    }

    fn note(v: &Value) -> Note {
        Note {
            index: v["index"].as_u64().unwrap() as usize,
            start_ms: f(&v["startMs"]),
            end_ms: f(&v["endMs"]),
            pitch: v["pitch"].as_u64().unwrap() as u8,
            velocity: v["velocity"].as_u64().unwrap() as u8,
            ..Note::default()
        }
    }

    fn roll(v: &Value) -> RollAxis {
        RollAxis {
            top: f(&v["top"]),
            height: f(&v["height"]),
            row_height: f(&v["rowHeight"]),
            scroll_y: f(&v["scrollY"]),
            pitches: v["pitches"].as_array().unwrap().iter().map(|p| p.as_u64().unwrap() as u8).collect(),
        }
    }

    fn scene(v: &Value) -> SnapScene {
        SnapScene {
            snap: v["snap"].as_bool().unwrap(),
            objects: v["snapMode"] == "objects",
            beats: v["beats"].as_u64().unwrap() as u32,
            divisor: v["divisor"].as_u64().unwrap() as u32,
            sections: v["sections"].as_array().unwrap().iter().map(|s| (f(&s[0]), f(&s[1]))).collect(),
            moments: v["moments"].as_array().unwrap().iter().map(|m| (f(&m[0]), m[2].as_bool().unwrap())).collect(),
        }
    }

    /// Two payloads are the same action with the same numbers (a JS 1125 equals a Rust 1125.0).
    fn same(a: &Option<Value>, b: &Value) -> bool {
        match a {
            None => b.is_null(),
            Some(a) => {
                let (a, b) = (a.as_object().unwrap(), b.as_object().unwrap());
                a.len() == b.len()
                    && a.iter().all(|(k, v)| match (v.as_f64(), b[k].as_f64()) {
                        (Some(x), Some(y)) => x == y,
                        _ => *v == b[k],
                    })
            }
        }
    }

    #[test]
    fn scales_pitches_and_colours_match_the_js() {
        let c = cases();
        for m in c["masks"].as_array().unwrap() {
            assert_eq!(u64::from(scale_pitch_mask(f(&m[0]), m[1].as_str().unwrap())), m[2].as_u64().unwrap(), "{m}");
        }
        for p in c["pitches"].as_array().unwrap() {
            let want: Vec<u8> = p[3].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect();
            assert_eq!(visible_roll_pitches(f(&p[0]), p[1].as_str().unwrap(), p[2].as_bool().unwrap()), want, "{}", p[1]);
        }
        for n in c["names"].as_array().unwrap() {
            let pitch = n[0].as_u64().unwrap() as u8;
            assert_eq!(pitch_name(pitch), n[1].as_str().unwrap());
            assert_eq!(is_black_key(pitch), n[2].as_bool().unwrap());
        }
        for v in c["colours"].as_array().unwrap() {
            assert_eq!(format!("hsl({}, 85%, 62%)", velocity_hue(f(&v[0]))), v[1].as_str().unwrap());
        }
        for v in c["velocityAtY"].as_array().unwrap() {
            assert_eq!(u64::from(velocity_at_y(f(&v[0]), f(&v[1]))), v[2].as_u64().unwrap(), "{v}");
        }
        for w in c["wheels"].as_array().unwrap() {
            let e = &w[0];
            let key = |k: &str| e[k].as_bool().unwrap_or(false);
            assert_eq!(roll_wheel_action(f(&e["deltaY"]), key("ctrlKey"), key("shiftKey"), key("altKey"), key("metaKey")), w[1].as_str(), "{e}");
        }
    }

    #[test]
    fn roll_geometry_matches_the_js() {
        let c = cases();
        let notes: Vec<Note> = c["notes"].as_array().unwrap().iter().map(note).collect();
        let views: Vec<TimeAxis> = c["views"].as_array().unwrap().iter().map(|v| TimeAxis { start: f(&v["start"]), zoom: f(&v["zoom"]) }).collect();
        let rolls: Vec<RollAxis> = c["rolls"].as_array().unwrap().iter().map(roll).collect();
        let at = |v: &Value| (views[v[0].as_u64().unwrap() as usize], &rolls[v[1].as_u64().unwrap() as usize]);
        for r in c["rects"].as_array().unwrap() {
            let (view, roll) = at(r);
            match note_rect(&notes[r[2].as_u64().unwrap() as usize], view, roll) {
                None => assert!(r[3].is_null(), "{r}"),
                Some(b) => assert_eq!([b.x, b.y, b.w, b.h], [f(&r[3]["x"]), f(&r[3]["y"]), f(&r[3]["w"]), f(&r[3]["h"])], "{r}"),
            }
        }
        for p in c["points"].as_array().unwrap() {
            let (view, roll) = at(p);
            let (ms, pitch) = point_at(f(&p[2]), f(&p[3]), view, roll);
            assert_eq!((ms, u64::from(pitch)), (f(&p[4]["ms"]), p[4]["pitch"].as_u64().unwrap()), "{p}");
        }
        for h in c["hits"].as_array().unwrap() {
            let (view, roll) = at(h);
            let want = (!h[4].is_null()).then(|| (h[4][0].as_u64().unwrap() as usize, h[4][1].as_bool().unwrap()));
            assert_eq!(hit_test(&notes, f(&h[2]), f(&h[3]), view, roll), want, "{h}");
        }
        for (roll, r) in rolls.iter().zip(c["rows"].as_array().unwrap()) {
            let (first, last) = visible_rows(roll);
            assert_eq!((first as i64, last, max_scroll_y(roll)), (r[0][0].as_i64().unwrap(), r[0][1].as_i64().unwrap(), f(&r[1])));
        }
    }

    #[test]
    fn snap_and_drags_match_the_js() {
        let c = cases();
        let scenes: std::collections::HashMap<String, SnapScene> = c["scenes"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), scene(v))).collect();
        for p in c["place"].as_array().unwrap() {
            let (start, length) = scenes[p[0].as_str().unwrap()].place_note(f(&p[1]));
            assert_eq!((start, length), (f(&p[2]["startMs"]), f(&p[2]["lengthMs"])), "{p}");
        }
        for p in c["nearest"].as_array().unwrap() {
            assert_eq!(scenes[p[0].as_str().unwrap()].nearest(f(&p[1])), f(&p[2]), "{p}");
        }
        for p in c["minLen"].as_array().unwrap() {
            assert_eq!(scenes[p[0].as_str().unwrap()].min_length(f(&p[1])), f(&p[2]), "{p}");
        }
        for e in c["ends"].as_array().unwrap() {
            let got = scenes[e[0].as_str().unwrap()].draw_end(f(&e[1]), f(&e[2]), f(&e[3]), e[4].as_bool().unwrap());
            assert_eq!(got, f(&e[5]), "{e}");
        }
        let notes: Vec<Note> = c["notes"].as_array().unwrap().iter().map(note).collect();
        let folded = roll(&c["rolls"][1]).pitches;
        for d in c["drags"].as_array().unwrap() {
            let snap = scenes.get(d[0].as_str().unwrap());
            let visible = (d[1] == 1).then_some(folded.as_slice());
            let got = note_drag_payload(7, &notes[d[2].as_u64().unwrap() as usize], d[3] == "resize", f(&d[4]), f(&d[5]), visible, 0.16, 14.0, snap);
            assert!(same(&got, &d[6]), "{d} got {got:?}");
        }
    }

    /// `keysoundsStatus`'s three branches, as the JS reads (a SoundFont track, no instruments, the host).
    #[test]
    fn the_status_line_follows_the_js_branches() {
        let summary = Summary { sidecar_available: true, ..Summary::default() };
        let font = Track { is_soundfont: true, instrument: "Piano.sf2".into(), ..Track::default() };
        assert_eq!(keysounds_status(&summary, Some(&font), 0), ("SoundFont / SFZ ready · Piano.sf2".to_string(), "ready"));
        assert_eq!(keysounds_status(&summary, None, 0), (NO_PLUGINS.to_string(), "warning"));
        assert_eq!(keysounds_status(&summary, None, 2), ("VST3 host ready · no instrument loaded.".to_string(), "ready"));
        let lost = Summary { sidecar_available: false, ..Summary::default() };
        assert_eq!(keysounds_status(&lost, None, 2), ("VST3 host not found: notes preview with the built-in tone.".to_string(), ""));
    }

    #[test]
    fn musical_typing_matches_the_js() {
        let c = cases();
        let num = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
        for x in c["typingPitches"].as_array().unwrap() {
            assert_eq!(pitch_for_code(x[1].as_str().unwrap(), num(&x[0])).map(u64::from), x[2].as_u64(), "{x}");
        }
        for x in c["typingLabels"].as_array().unwrap() {
            assert_eq!(octave_label(num(&x[0])), x[1].as_str().unwrap(), "{x}");
        }
        for x in c["typingReadouts"].as_array().unwrap() {
            let t =
                Typing { enabled: true, base_pitch: x[0]["basePitch"].as_u64().unwrap_or(60) as u8, velocity: x[0]["velocity"].as_u64().unwrap_or(100) as u8 };
            assert_eq!(typing_readout(&t), x[1].as_str().unwrap(), "{x}");
        }
        for run in c["typingRuns"].as_array().unwrap() {
            let mut state = Typing { enabled: true, ..Typing::default() };
            let mut held = Vec::new();
            for step in run.as_array().unwrap() {
                let code = step[0].as_str().unwrap();
                if step[1] == "up" {
                    assert_eq!(typing_key_up(&mut held, code), step[2].as_bool().unwrap(), "{step}");
                    continue;
                }
                let key = |k: &str| step[1][k].as_bool().unwrap_or(false);
                let got = typing_key_down(&mut state, &mut held, code, key("ctrlKey"), key("metaKey"), key("altKey"), key("repeat"));
                let want = &step[2];
                let as_js = match got {
                    None => ("null".to_string(), None, None, None),
                    Some(TypingAction::Off) => ("off".into(), None, None, None),
                    Some(TypingAction::Octave(b)) => ("octave".into(), None, None, Some(b)),
                    Some(TypingAction::Velocity(v)) => ("velocity".into(), None, Some(v), None),
                    Some(TypingAction::Note(p, v)) => ("note".into(), Some(p), Some(v), None),
                    Some(TypingAction::Repeat(p, v)) => ("repeat".into(), Some(p), Some(v), None),
                };
                let action = want["action"].as_str().unwrap_or("null").to_string();
                let opt = |k: &str| want[k].as_u64().map(|n| n as u8);
                assert_eq!(as_js, (action, opt("pitch"), opt("velocity"), opt("basePitch")), "{step}");
                let s = &want["state"];
                assert_eq!(
                    (state.enabled, u64::from(state.base_pitch), u64::from(state.velocity)),
                    (s["enabled"].as_bool().unwrap(), s["basePitch"].as_u64().unwrap(), s["velocity"].as_u64().unwrap()),
                    "{step}"
                );
            }
        }
        for x in c["typingRecords"].as_array().unwrap() {
            assert_eq!(typed_note_records(x[0].as_bool().unwrap(), x[1].as_bool().unwrap(), x[2].as_u64()), x[3].as_bool().unwrap(), "{x}");
        }
    }

    #[test]
    fn chords_match_the_js() {
        let c = cases();
        let conflicts: Vec<Chord> = serde_json::from_value(c["chordConflicts"].clone()).unwrap();
        for m in c["chordMarks"].as_array().unwrap() {
            let got = chord_marks(&conflicts, f(&m[0]), f(&m[1]), f(&m[2]));
            let want = m[3].as_array().unwrap();
            assert_eq!(got.len(), want.len(), "{m}");
            for ((x, indexes), w) in got.iter().zip(want) {
                let ids: Vec<usize> = w[1].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect();
                assert_eq!((*x, indexes.clone()), (f(&w[0]), ids), "{m}");
                let chords: Vec<&Chord> = indexes.iter().map(|i| &conflicts[*i]).collect();
                assert_eq!(chord_mark_title(&chords), w[2].as_str().unwrap());
            }
        }
        for x in c["chordPitches"].as_array().unwrap() {
            let pitches: Vec<u8> = x[0].as_array().unwrap().iter().map(|p| p.as_u64().unwrap() as u8).collect();
            assert_eq!(format_chord_pitches(&pitches), x[1].as_str().unwrap());
        }
        for x in c["chordFooters"].as_array().unwrap().iter().skip(1) {
            let m = &x[0];
            let got = generate_footer(m["chordCount"].as_u64().unwrap() as usize, m["anyNotes"].as_bool().unwrap(), m["loading"].as_bool().unwrap_or(false));
            assert_eq!(got, (x[1]["chords"].as_str().unwrap().to_string(), x[1]["disabled"].as_bool().unwrap()), "{x}");
        }
        let strategies = c["chordStrategies"].as_array().unwrap();
        for ((id, label, about), s) in CHORD_STRATEGIES.iter().zip(strategies) {
            assert_eq!((*id, *label, *about), (s["id"].as_str().unwrap(), s["label"].as_str().unwrap(), s["description"].as_str().unwrap()));
        }
    }

    #[test]
    fn velocity_ramps_match_the_js() {
        let c = cases();
        for x in c["rampSamples"].as_array().unwrap() {
            let got = sample_velocity_ramp(f(&x[0]), f(&x[1]), f(&x[2]), f(&x[3]), f(&x[4]), f(&x[5]));
            assert_eq!(got.map(u64::from), x[6].as_u64(), "{x}");
        }
        let key = |e: &Value, k: &str| e[k].as_bool().unwrap_or(false);
        for x in c["rampCurves"].as_array().unwrap() {
            assert_eq!(ramp_curve(key(&x[0], "altKey"), key(&x[0], "ctrlKey"), f(&x[1])), f(&x[2]), "{x}");
        }
        for x in c["rampMoves"].as_array().unwrap() {
            let got = ramp_move(f(&x[0]["curve"]), f(&x[0]["keys"]), key(&x[1], "altKey"), key(&x[1], "ctrlKey"));
            assert_eq!(got, (f(&x[2]["curve"]), f(&x[2]["keys"])), "{x}");
        }
        for x in c["rampBends"].as_array().unwrap() {
            assert_eq!(ramp_bend(f(&x[0]), f(&x[1])), f(&x[2]), "{x}");
        }
    }

    #[test]
    fn text_helpers_match_the_js() {
        let c = cases();
        let notes: Vec<Note> = c["notes"].as_array().unwrap().iter().map(note).collect();
        for x in c["finds"].as_array().unwrap() {
            assert_eq!(find_note_index(&notes, f(&x[0]), x[1].as_u64().unwrap() as u8).map(|i| i as u64), x[2].as_u64(), "{x}");
        }
        for x in c["afterDelete"].as_array().unwrap() {
            let deleted: Vec<usize> = x[1].as_array().unwrap().iter().map(|d| d.as_u64().unwrap() as usize).collect();
            assert_eq!(selection_after_delete(x[0].as_u64().map(|s| s as usize), &deleted).map(|s| s as u64), x[2].as_u64(), "{x}");
        }
        for x in c["captions"].as_array().unwrap() {
            let track = (!x[0].is_null()).then(|| Track {
                instrument: x[0]["instrument"].as_str().unwrap_or("").into(),
                note_count: x[0]["noteCount"].as_u64().unwrap_or(0) as usize,
                ..Track::default()
            });
            assert_eq!(track_caption(track.as_ref()), x[1].as_str().unwrap(), "{x}");
        }
        for x in c["hints"].as_array().unwrap() {
            assert_eq!(empty_roll_hint(x[0].as_str().unwrap_or(""), x[1].as_str()), x[2].as_str().unwrap(), "{x}");
        }
        for x in c["sidecars"].as_array().unwrap().iter().skip(1) {
            let summary = Summary {
                sidecar_available: x[0]["sidecarAvailable"].as_bool().unwrap(),
                loaded_plugins: x[0]["loadedPlugins"].as_array().unwrap().clone(),
                ..Summary::default()
            };
            assert_eq!(sidecar_status(&summary), x[1].as_str().unwrap(), "{x}");
        }
    }

    #[test]
    fn is_track_vst3_active_matches_by_uid_path_or_fallback() {
        let by_uid = Track { has_vst3: true, vst3_uid: Some("uid-1".into()), vst3_path: Some("/a.vst3".into()), ..Track::default() };
        assert!(is_track_vst3_active(Some(&by_uid), "uid-1", "/other.vst3", ""));
        assert!(!is_track_vst3_active(Some(&by_uid), "uid-2", "/a.vst3", "uid-2"));

        let by_path = Track { has_vst3: true, vst3_uid: None, vst3_path: Some("/a.vst3".into()), ..Track::default() };
        assert!(is_track_vst3_active(Some(&by_path), "any", "/a.vst3", ""));
        assert!(!is_track_vst3_active(Some(&by_path), "any", "/b.vst3", "any"));

        let fallback = Track { has_vst3: true, vst3_uid: None, vst3_path: None, ..Track::default() };
        assert!(is_track_vst3_active(Some(&fallback), "uid-x", "", "uid-x"));
        assert!(!is_track_vst3_active(Some(&fallback), "uid-x", "", ""));

        let unloaded = Track { has_vst3: false, vst3_uid: Some("uid-1".into()), ..Track::default() };
        assert!(!is_track_vst3_active(Some(&unloaded), "uid-1", "/a.vst3", "uid-1"));
        assert!(!is_track_vst3_active(None, "uid-1", "/a.vst3", "uid-1"));
    }
}
