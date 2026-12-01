//! The keysound piano roll on the timeline (MAP.md W3-2, Tauri `KeysoundRollSurface`,
//! `KeysoundTrackList`, `KeysoundVelocitySurface` and `rollPaint.js`): the track list and the keys
//! in the lane column, the roll under the editor's own ruler and time axis, the velocity lane in
//! place of the volume lane. Gestures preview here and send one keysounds action on release.

use crate::keysounds::{self as ks, Note, RollAxis, SnapScene, Summary, TimeAxis};
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use serde_json::{Value, json};

const LANE: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1e);
const LANE_BLACK: Color32 = Color32::from_rgb(0x15, 0x15, 0x17);
const LANE_OUT_OF_SCALE: Color32 = Color32::from_rgb(0x10, 0x10, 0x12);
const NOTE_MUTED: Color32 = Color32::from_rgb(0x6e, 0x6e, 0x75);
const NOTE_NAME: Color32 = Color32::from_rgb(0x08, 0x08, 0x0a);
const ERASING: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);
const OBJECT_LINE: Color32 = Color32::from_rgba_premultiplied(0x43, 0x36, 0x1e, 0x47);
const VELOCITY_LANE: Color32 = Color32::from_rgb(0x0e, 0x0e, 0x10);
const KEYS_W: f32 = 44.0;
const TRACK_H: f32 = 44.0;
const BAR_REACH_PX: f32 = 6.0;

/// A gesture under way: a note dragged, a note drawn, or an erase.
#[derive(Clone, Debug)]
enum Drag {
    Note { index: usize, resize: bool, x0: f32, y0: f32, payload: Option<Value> },
    Draw { start: f64, length: f64, pitch: u8, x0: f32, end: f64, dragged: bool },
    Erase { indices: Vec<usize>, last: (f64, f64) },
}

/// Keysounds mode's state between frames: the summary, the selected note, the roll's scroll and
/// row height, its toggles and the gesture under way.
pub struct Roll {
    pub summary: Option<Summary>,
    pub selected: Option<usize>,
    pub ghosts: bool,
    pub object_lines: bool,
    pub scale_root: u8,
    pub scale: &'static str,
    pub fold: bool,
    scroll_y: Option<f32>,
    row_height: f32,
    drag: Option<Drag>,
    velocity: Option<(usize, u8)>,
    /// A Shift+drag velocity ramp: start and end time and velocity, its curve and the keys' shape.
    ramp: Option<Ramp>,
    /// A VST3 scan runs on the backend's thread; the summary is read again when it ends.
    scanning: bool,
    /// Musical Typing and the keys it holds down.
    pub typing: ks::Typing,
    pub held: Vec<String>,
    /// The chord resolver is open, with the policy picked in it.
    pub chords_open: bool,
    policy: &'static str,
    /// Bounce & Deduplicate… was picked (the app opens the dialog).
    pub bounce: bool,
    /// Generate [Keysounds] running on its own thread (`jobs.rs`).
    generating: Option<crate::jobs::Pending<Result<Value, String>>>,
    /// A track's VST3 or SoundFont load running on its own thread, with what it loads.
    loading: Option<(Value, crate::jobs::Pending<Result<Value, String>>)>,
}

#[derive(Clone, Copy, Debug)]
struct Ramp {
    start_ms: f64,
    end_ms: f64,
    start_vel: u8,
    end_vel: u8,
    curve: f64,
    keys: f64,
}

impl Ramp {
    fn velocity_at(&self, ms: f64) -> Option<u8> {
        ks::sample_velocity_ramp(ms, self.start_ms, self.end_ms, f64::from(self.start_vel), f64::from(self.end_vel), self.curve)
    }
}

impl Default for Roll {
    fn default() -> Self {
        Roll { summary: None, selected: None, ghosts: true, object_lines: true, scale_root: 0, scale: "chromatic", fold: false, scroll_y: None, row_height: 14.0, drag: None, velocity: None, ramp: None, scanning: false, typing: ks::Typing::default(), held: Vec::new(), chords_open: false, policy: "flatten_polyphonic", bounce: false, generating: None, loading: None }
    }
}

/// What the roll asks for; `run` does it with the application.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Send(Value),
    Add { start: f64, length: f64, pitch: u8 },
    Moved { payload: Value, from_pitch: u8, velocity: u8 },
    Delete(Vec<usize>),
    Preview(u8, u8),
    SelectTrack(u64),
    AddTrack,
    ImportMidi,
}

impl Roll {
    /// A ramp is being drawn: the wheel bends it, so the timeline leaves the wheel alone.
    pub fn wants_wheel(&self) -> bool {
        self.ramp.is_some()
    }

    pub fn track_id(&self) -> Option<u64> {
        self.summary.as_ref().and_then(|s| s.active_track_id)
    }

    fn notes(&self) -> &[Note] {
        self.summary.as_ref().and_then(Summary::active).map_or(&[], |t| t.notes.as_slice())
    }

    fn pitches(&self) -> Vec<u8> {
        ks::visible_roll_pitches(f64::from(self.scale_root), self.scale, self.fold)
    }

    /// Takes an action's answer: the new summary, or the error on the status line.
    fn take(&mut self, answer: Result<Summary, String>) -> bool {
        match answer {
            Ok(summary) => {
                let notes = summary.active().map_or(0, |t| t.notes.len());
                self.selected = self.selected.filter(|s| *s < notes);
                self.summary = Some(summary);
                true
            }
            Err(error) => {
                // Tauri `fail`: with the status row gone, a failed action says so in a toast.
                crate::toasts::show(crate::toasts::Input { tone: "error", title: "Keysounds".into(), body: error, ..Default::default() });
                false
            }
        }
    }

    /// Takes a keysounds answer another window got (a bounce preview, Generate).
    pub fn take_answer(&mut self, answer: Value) {
        let summary = serde_json::from_value(answer).map_err(|e| format!("Keysounds: {e}"));
        self.take(summary);
    }

    /// Reads the summary again (entering the mode, another map).
    pub fn refresh(&mut self, app: &mut Application) {
        let answer = ks::act(app, json!({ "kind": "view" }));
        self.take(answer);
    }

    pub fn send(&mut self, app: &mut Application, payload: Value) -> bool {
        let answer = ks::act(app, payload);
        self.take(answer)
    }

    pub fn preview(&mut self, app: &mut Application, pitch: u8, velocity: u8) {
        if let Some(track) = self.track_id() {
            let _ = ks::act(app, json!({ "kind": "preview_note", "trackId": track, "pitch": pitch, "velocity": velocity, "durationMs": 200 }));
        }
    }

    /// Does what the roll asked, as the Tauri `KeysoundsModal` handlers do.
    pub fn run(&mut self, app: &mut Application, ask: Ask) {
        let track = self.track_id();
        match ask {
            Ask::Send(payload) => {
                if self.send(app, payload.clone()) {
                    let path = || payload["path"].as_str().unwrap_or_default().to_string();
                    let told = match payload["kind"].as_str() {
                        Some("load_soundfont") => Some(("SoundFont loaded", path())),
                        Some("load_dawsuks") => Some(("Opened Keysound project", path())),
                        Some("sync_to_objects") => self.summary.as_ref().and_then(|s| s.sync_result.as_ref()).map(|r| ("Synced to beatmap objects", sync_text(r))),
                        _ => None,
                    };
                    if let Some((title, body)) = told {
                        crate::toasts::show(crate::toasts::Input { tone: "success", title: title.into(), body, ..Default::default() });
                    }
                }
            }
            Ask::Add { start, length, pitch } => {
                let Some(track) = track else { return };
                let (start, length) = (start.round().max(0.0), length.round().max(0.0));
                let payload = json!({ "kind": "add_note", "trackId": track, "startMs": start, "endMs": start + length, "pitch": pitch, "velocity": 100 });
                if self.send(app, payload) {
                    self.selected = ks::find_note_index(self.notes(), start, pitch);
                    self.preview(app, pitch, 100);
                }
            }
            Ask::Moved { payload, from_pitch, velocity } => {
                if self.send(app, payload.clone()) && payload["kind"] == "move_note" {
                    let pitch = payload["pitch"].as_u64().unwrap_or(0) as u8;
                    self.selected = ks::find_note_index(self.notes(), payload["startMs"].as_f64().unwrap_or(0.0), pitch);
                    if pitch != from_pitch {
                        self.preview(app, pitch, velocity);
                    }
                }
            }
            Ask::Delete(indices) => {
                let Some(track) = track.filter(|_| !indices.is_empty()) else { return };
                let next = ks::selection_after_delete(self.selected, &indices);
                self.selected = None;
                if self.send(app, json!({ "kind": "delete_notes", "trackId": track, "noteIndices": indices })) {
                    self.selected = next;
                }
            }
            Ask::Preview(pitch, velocity) => self.preview(app, pitch, velocity),
            Ask::SelectTrack(id) => {
                if self.send(app, json!({ "kind": "select_track", "trackId": id })) {
                    self.selected = None;
                }
            }
            Ask::AddTrack => {
                let before: Vec<u64> = self.summary.iter().flat_map(|s| s.tracks.iter().map(|t| t.id)).collect();
                if self.send(app, json!({ "kind": "add_track", "name": "Keysound Track" }))
                    && let Some(new) = self.summary.as_ref().and_then(|s| s.tracks.iter().find(|t| !before.contains(&t.id))).map(|t| t.id)
                {
                    self.run(app, Ask::SelectTrack(new));
                }
            }
            Ask::ImportMidi => {
                if let Some(path) = rfd::FileDialog::new().set_title("Import MIDI").add_filter("MIDI", &["mid", "midi"]).pick_file() {
                    self.send(app, json!({ "kind": "import_midi", "path": path.to_string_lossy() }));
                }
            }
        }
    }
}

/// How the roll draws a note: grey (Generate never considers it), hollow (left out), filled.
fn note_state(note: &Note) -> u8 {
    if note.muted || note.synced.is_none() {
        0
    } else if note.synced == Some(false) {
        1
    } else {
        2
    }
}

/// The frame the timeline gives the roll: where its parts are and the time axis.
pub struct Frame<'a> {
    /// The ruler over the time axis: chord marks sit on its bottom edge.
    pub ruler: Rect,
    pub side: Rect,
    pub area: Rect,
    pub lower_side: Rect,
    pub lower: Rect,
    pub start_ms: f64,
    pub ms_per_px: f64,
    pub ticks: &'a [(f64, Option<i64>)],
    pub objects: &'a [f64],
    pub snap: &'a SnapScene,
    pub draw_key: Option<&'a str>,
    pub tool: dawsu_editor::tools::ToolKind,
}

/// Draws the track list, the keys, the roll and the velocity lane, and turns the pointer into asks.
pub fn show(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, hovered: bool) -> Vec<Ask> {
    let p = &crate::theme::palette();
    let mut asks = Vec::new();
    let view = TimeAxis { start: frame.start_ms, zoom: 1.0 / frame.ms_per_px };
    let pitches = roll.pitches();
    let area = frame.area;
    // First sight: the octave around middle C in the middle.
    let scroll = *roll.scroll_y.get_or_insert_with(|| {
        let middle = pitches.iter().position(|p| *p <= 66).unwrap_or(0) as f32;
        (middle * roll.row_height - area.height() / 2.0).max(0.0)
    });
    let mut axis = RollAxis { top: f64::from(area.top()), height: f64::from(area.height()), row_height: f64::from(roll.row_height), scroll_y: f64::from(scroll), pitches: pitches.clone() };
    let max = ks::max_scroll_y(&axis) as f32;
    roll.scroll_y = Some(scroll.min(max));
    axis.scroll_y = f64::from(scroll.min(max));

    // Wheel over the roll: plain scrolls the pitches, Ctrl+Shift sets the row height; the rest is the
    // timeline's (zoom, pan).
    let pointer = ui.input(|i| i.pointer.hover_pos());
    if hovered && pointer.is_some_and(|q| area.contains(q) || frame.side.contains(q)) {
        let wheel = ui.input(|i| i.events.iter().find_map(|e| match e {
            egui::Event::MouseWheel { delta, modifiers, .. } => Some((delta.y, *modifiers)),
            _ => None,
        }));
        if let Some((dy, m)) = wheel {
            match ks::roll_wheel_action(f64::from(-dy), m.ctrl, m.shift, m.alt, m.mac_cmd) {
                Some("rows") => roll.row_height = (roll.row_height + if dy > 0.0 { 2.0 } else { -2.0 }).clamp(ks::ROLL_ROW_MIN, ks::ROLL_ROW_MAX),
                Some(_) => roll.scroll_y = Some((roll.scroll_y.unwrap_or(0.0) - dy * 40.0).clamp(0.0, max)),
                None => {}
            }
        }
    }

    let painter = ui.painter_at(area.union(frame.side).union(frame.lower).union(frame.lower_side));
    let notes = roll.notes().to_vec();
    let track = roll.summary.as_ref().and_then(Summary::active).cloned();
    let x_of = |ms: f64| area.left() + ((ms - frame.start_ms) / frame.ms_per_px) as f32;
    let rect_of = |note: &Note| ks::note_rect(note, view, &axis).map(|b| Rect::from_min_size(Pos2::new(area.left() + b.x as f32, b.y as f32), egui::vec2(b.w as f32, b.h as f32)));

    // Pointer: presses, drags and releases on the roll (Tauri `onDown`, `onMove`, `onUp`).
    let (pos, pressed, released, right, double, alt) = ui.input(|i| (
        i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.any_released(), i.pointer.secondary_clicked(),
        i.pointer.button_double_clicked(egui::PointerButton::Primary), i.modifiers.alt,
    ));
    let local = |q: Pos2| (f64::from(q.x - area.left()), f64::from(q.y));
    let tool = match frame.tool {
        dawsu_editor::tools::ToolKind::Draw => "draw",
        dawsu_editor::tools::ToolKind::Erase => "erase",
        _ => "select",
    };
    let mut landing = None;
    if let (Some(q), Some(track_id)) = (pos, roll.track_id()) {
        let (x, y) = local(q);
        let on_roll = hovered && area.contains(q);
        let hit = ks::hit_test(&notes, x, y, view, &axis);
        let placed = || {
            let (ms, pitch) = ks::point_at(x, y, view, &axis);
            let (start, length) = frame.snap.place_note(ms);
            (start, length, pitch)
        };
        if on_roll && pressed && roll.drag.is_none() {
            if tool == "erase" {
                roll.drag = Some(Drag::Erase { indices: hit.map(|h| vec![h.0]).into_iter().flatten().collect(), last: (x, y) });
            } else if let Some((index, edge)) = hit {
                roll.selected = Some(index);
                roll.drag = Some(Drag::Note { index, resize: edge, x0: q.x, y0: q.y, payload: None });
            } else if tool == "draw" || alt {
                let (start, length, pitch) = placed();
                roll.drag = Some(Drag::Draw { start, length, pitch, x0: q.x, end: start + length, dragged: false });
            } else {
                roll.selected = None;
            }
        } else if on_roll && double && tool == "select" && !alt && hit.is_none() {
            let (start, length, pitch) = placed();
            asks.push(Ask::Add { start, length, pitch });
        } else if on_roll && right && let Some((index, _)) = hit {
            asks.push(Ask::Delete(vec![index]));
        }
        match roll.drag.as_mut() {
            Some(Drag::Erase { indices, last }) => {
                for index in ks::notes_along(&notes, *last, (x, y), view, &axis) {
                    if !indices.contains(&index) {
                        indices.push(index);
                    }
                }
                *last = (x, y);
            }
            Some(Drag::Draw { start, length, x0, end, dragged, .. }) => {
                *dragged |= (q.x - *x0).abs() >= 2.0;
                *end = frame.snap.draw_end(*start, *length, ks::point_at(x, y, view, &axis).0, *dragged);
            }
            Some(Drag::Note { index, resize, x0, y0, payload }) => {
                let (dx, dy) = (q.x - *x0, q.y - *y0);
                *payload = if dx.abs() < 2.0 && dy.abs() < 2.0 {
                    None
                } else {
                    notes.iter().find(|n| n.index == *index).and_then(|n| ks::note_drag_payload(track_id, n, *resize, f64::from(dx), f64::from(dy), Some(&pitches), view.zoom, axis.row_height, Some(frame.snap)))
                };
            }
            None => {
                // Hover: where Draw (or Alt with Select) would put a note.
                if on_roll && hit.is_none() && (tool == "draw" || (tool == "select" && alt)) {
                    let (start, length, pitch) = placed();
                    landing = Some((start, start + length, pitch));
                }
            }
        }
        if released && let Some(done) = roll.drag.take() {
            match done {
                Drag::Erase { indices, .. } => asks.push(Ask::Delete(indices)),
                Drag::Draw { start, pitch, end, .. } => asks.push(Ask::Add { start, length: end - start, pitch }),
                Drag::Note { index, payload: Some(payload), .. } => {
                    let note = notes.iter().find(|n| n.index == index);
                    asks.push(Ask::Moved { payload, from_pitch: note.map_or(0, |n| n.pitch), velocity: note.map_or(100, |n| n.velocity) });
                }
                Drag::Note { .. } => {}
            }
        }
        let cursor = if tool == "erase" || landing.is_some() { egui::CursorIcon::Crosshair } else if let Some((_, edge)) = hit { if edge { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab } } else { egui::CursorIcon::Default };
        if on_roll {
            ui.ctx().set_cursor_icon(cursor);
        }
    }
    if let Some(Drag::Draw { start, pitch, end, .. }) = &roll.drag {
        landing = Some((*start, *end, *pitch));
    }

    // The rows: black keys and out-of-scale rows darker, an octave line under each C.
    painter.rect_filled(area, 0.0, LANE);
    let (first, last) = ks::visible_rows(&axis);
    for row in first..=last.max(0) as usize {
        let Some(&pitch) = pitches.get(row) else { break };
        let y = area.top() + row as f32 * roll.row_height - axis.scroll_y as f32;
        let outside = !roll.fold && ks::scale_pitch_mask(f64::from(roll.scale_root), roll.scale) >> (pitch % 12) & 1 == 0;
        if outside || ks::is_black_key(pitch) {
            painter.rect_filled(Rect::from_min_size(Pos2::new(area.left(), y), egui::vec2(area.width(), roll.row_height)), 0.0, if outside { LANE_OUT_OF_SCALE } else { LANE_BLACK });
        }
        let edge = if pitch % 12 == 0 { Color32::from_white_alpha(26) } else { Color32::from_white_alpha(8) };
        painter.line_segment([Pos2::new(area.left(), y + roll.row_height - 0.5), Pos2::new(area.right(), y + roll.row_height - 0.5)], Stroke::new(1.0, edge));
    }
    // The editor's grid, then the object lines, then the other tracks' notes as ghosts.
    for &(ms, bar) in frame.ticks {
        let x = x_of(ms);
        if x >= area.left() {
            painter.line_segment([Pos2::new(x, area.top()), Pos2::new(x, area.bottom())], Stroke::new(1.0, if bar.is_some() { p.major } else { p.grid }));
        }
    }
    if roll.object_lines {
        for &time in frame.objects {
            let x = x_of(time).round();
            if (area.left()..=area.right()).contains(&x) {
                painter.line_segment([Pos2::new(x, area.top()), Pos2::new(x, area.bottom())], Stroke::new(1.0, OBJECT_LINE));
            }
        }
    }
    if roll.ghosts && let Some(summary) = &roll.summary {
        for other in summary.tracks.iter().filter(|t| Some(t.id) != summary.active_track_id) {
            for note in &other.notes {
                if let Some(b) = rect_of(note) {
                    painter.rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(148, 163, 184, 56));
                }
            }
        }
    }
    // This track's notes, the selected (or dragged) one last; Erase tints what it would delete.
    let shown = |note: &Note| -> Note {
        if let Some(Drag::Note { index, payload: Some(payload), .. }) = &roll.drag
            && *index == note.index
        {
            let mut moved = note.clone();
            if let Some(start) = payload["startMs"].as_f64() {
                moved.end_ms = start + (note.end_ms - note.start_ms);
                moved.start_ms = start;
            }
            if let Some(pitch) = payload["pitch"].as_u64() {
                moved.pitch = pitch as u8;
            }
            if let Some(end) = payload["endMs"].as_f64() {
                moved.end_ms = end;
            }
            return moved;
        }
        note.clone()
    };
    let erasing: Vec<usize> = match &roll.drag {
        Some(Drag::Erase { indices, .. }) => indices.clone(),
        _ => Vec::new(),
    };
    let mut order: Vec<&Note> = notes.iter().filter(|n| Some(n.index) != roll.selected).collect();
    if let Some(selected) = notes.iter().find(|n| Some(n.index) == roll.selected) {
        order.push(selected);
    }
    for note in order {
        let drawn = shown(note);
        let Some(b) = rect_of(&drawn) else { continue };
        if b.right() < area.left() || b.left() > area.right() || b.bottom() < area.top() || b.top() > area.bottom() {
            continue;
        }
        let state = note_state(note);
        let tone = ks::velocity_colour(f64::from(drawn.velocity));
        if state != 1 {
            painter.rect_filled(b, 0.0, if state == 0 { NOTE_MUTED } else { tone });
        }
        let edge = if roll.selected == Some(note.index) { Color32::WHITE } else if state == 1 { tone } else { Color32::from_black_alpha(115) };
        painter.rect_stroke(b, 0.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        if roll.row_height >= 11.0 && b.width() >= 22.0 {
            painter.text(Pos2::new(b.left() + 3.0, b.center().y), Align2::LEFT_CENTER, ks::pitch_name(drawn.pitch), FontId::proportional(9.0), if state == 1 { tone } else { NOTE_NAME });
        }
        if erasing.contains(&note.index) {
            painter.rect_filled(b, 0.0, ERASING.gamma_multiply(0.55));
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, ERASING), egui::StrokeKind::Inside);
        }
    }
    if let Some((start, end, pitch)) = landing {
        let ghost = Note { start_ms: start, end_ms: end, pitch, ..Note::default() };
        if let Some(b) = rect_of(&ghost) {
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, Color32::from_white_alpha(217)), egui::StrokeKind::Inside);
            if roll.row_height >= 11.0 && b.width() >= 22.0 {
                painter.text(Pos2::new(b.left() + 3.0, b.center().y), Align2::LEFT_CENTER, ks::pitch_name(pitch), FontId::proportional(9.0), Color32::from_white_alpha(217));
            }
        }
    }
    if let Some(track) = &track
        && track.notes.is_empty()
    {
        painter.text(area.center(), Align2::CENTER_CENTER, ks::empty_roll_hint(&track.name, frame.draw_key), FontId::proportional(13.0), p.muted);
    }

    // Every track's chords as yellow marks on the ruler, pointing at their objects.
    if let Some(summary) = &roll.summary {
        let ruler = frame.ruler;
        let marks = ks::chord_marks(&summary.chord_conflicts, frame.start_ms, view.zoom, f64::from(ruler.width()));
        let ruler_painter = ui.painter_at(ruler);
        for (x, indexes) in marks {
            let centre = ruler.left() + (x as f32).round() + 0.5;
            let tip = Pos2::new(centre, ruler.bottom() - 1.0);
            let shape = vec![Pos2::new(centre - 4.0, tip.y - 6.0), Pos2::new(centre + 4.0, tip.y - 6.0), tip];
            ruler_painter.add(egui::Shape::convex_polygon(shape, p.warning, Stroke::new(1.0, Color32::from_rgb(0x08, 0x08, 0x0a))));
            let chords: Vec<&ks::Chord> = indexes.iter().map(|i| &summary.chord_conflicts[*i]).collect();
            let spot = Rect::from_center_size(Pos2::new(centre, tip.y - 3.0), egui::vec2(10.0, 8.0));
            ui.interact(spot, ui.scope_id().with(("chord-mark", centre as i32)), egui::Sense::hover()).on_hover_text(ks::chord_mark_title(&chords));
        }
    }
    side(ui, roll, frame, &axis, &mut asks);
    if frame.lower.height() > 0.0 {
        velocity_lane(ui, roll, frame, &notes, hovered, &mut asks);
    }
    asks
}

/// The lane column: the track list, then the keys (a press auditions the key).
fn side(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, axis: &RollAxis, asks: &mut Vec<Ask>) {
    let p = &crate::theme::palette();
    let keys = Rect::from_min_max(Pos2::new(frame.side.right() - KEYS_W, frame.side.top()), frame.side.max);
    let list = Rect::from_min_max(frame.side.min, Pos2::new(keys.left(), frame.side.bottom()));
    let painter = ui.painter_at(frame.side);
    painter.rect_filled(frame.side, 0.0, p.panel);
    let (first, last) = ks::visible_rows(axis);
    for row in first..=last.max(0) as usize {
        let Some(&pitch) = axis.pitches.get(row) else { break };
        let y = keys.top() + row as f32 * roll.row_height - axis.scroll_y as f32;
        let key = Rect::from_min_size(Pos2::new(keys.left(), y), egui::vec2(KEYS_W, roll.row_height - 1.0));
        painter.rect_filled(key, 1.0, if ks::is_black_key(pitch) { Color32::from_gray(30) } else { Color32::from_gray(200) });
        if pitch % 12 == 0 {
            painter.text(Pos2::new(key.right() - 3.0, key.center().y), Align2::RIGHT_CENTER, ks::pitch_name(pitch), FontId::proportional(9.0), Color32::from_gray(40));
        }
        if ui.interact(key, ui.scope_id().with(("ks-key", pitch)), egui::Sense::click()).on_hover_text(format!("Play {}", ks::pitch_name(pitch))).clicked() {
            asks.push(Ask::Preview(pitch, 100));
        }
    }
    let Some(summary) = &roll.summary else { return };
    // The track list's text stays in its column, clear of the keys.
    let painter = ui.painter_at(list);
    let mut y = list.top() + 4.0;
    if summary.tracks.is_empty() {
        let hint = "No keysound tracks yet. Add a track below, then click in the roll to place notes.";
        let galley = painter.layout(hint.into(), FontId::proportional(12.0), p.secondary, list.width() - 16.0);
        let h = galley.size().y;
        painter.galley(Pos2::new(list.left() + 8.0, y + 4.0), galley, p.secondary);
        y += h + 14.0;
    }
    for track in &summary.tracks {
        let row = Rect::from_min_size(Pos2::new(list.left(), y), egui::vec2(list.width(), TRACK_H));
        let active = summary.active_track_id == Some(track.id);
        if active {
            painter.rect_filled(row, 0.0, p.selected);
        }
        painter.text(Pos2::new(row.left() + 58.0, row.top() + 14.0), Align2::LEFT_CENTER, &track.name, FontId::proportional(13.0), if track.muted { p.muted } else { p.text });
        painter.text(Pos2::new(row.left() + 58.0, row.top() + 31.0), Align2::LEFT_CENTER, ks::track_caption(Some(track)), FontId::proportional(10.0), p.muted);
        if ui.interact(Rect::from_min_max(Pos2::new(row.left() + 56.0, row.top()), row.max), ui.scope_id().with(("ks-track", track.id)), egui::Sense::click()).clicked() && !active {
            asks.push(Ask::SelectTrack(track.id));
        }
        for (slot, (label, on, kind)) in [("M", track.muted, "toggle_mute"), ("S", track.solo, "toggle_solo")].into_iter().enumerate() {
            let button = Rect::from_min_size(Pos2::new(row.left() + 8.0 + slot as f32 * 24.0, row.center().y - 10.0), egui::vec2(20.0, 20.0));
            if ui.put(button, egui::Button::selectable(on, label).small()).on_hover_text(if slot == 0 { "Mute" } else { "Solo" }).clicked() {
                asks.push(Ask::Send(json!({ "kind": kind, "trackId": track.id })));
            }
        }
        y += TRACK_H;
    }
    for (label, ask) in [("+ Add track", Ask::AddTrack), ("+ Import .mid…", Ask::ImportMidi)] {
        let row = Rect::from_min_size(Pos2::new(list.left() + 6.0, y + 4.0), egui::vec2(list.width() - 12.0, 24.0));
        if ui.put(row, egui::Button::new(label).frame(false)).clicked() {
            asks.push(ask);
        }
        y += 30.0;
    }
}

/// The velocity lane: a bar per note at its start; a press on a bar drags its velocity.
fn velocity_lane(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, notes: &[Note], hovered: bool, asks: &mut Vec<Ask>) {
    let p = &crate::theme::palette();
    let lane = frame.lower;
    let painter = ui.painter_at(lane.union(frame.lower_side));
    painter.rect_filled(frame.lower_side, 0.0, p.panel);
    painter.text(Pos2::new(frame.lower_side.left() + 10.0, lane.top() + 12.0), Align2::LEFT_CENTER, "Velocity", FontId::proportional(13.0), p.text);
    for (n, line) in ["Shift+drag: ramp", "+Alt ease in · +Ctrl ease out", "wheel while dragging bends"].iter().enumerate() {
        painter.text(Pos2::new(frame.lower_side.left() + 10.0, lane.top() + 34.0 + n as f32 * 14.0), Align2::LEFT_CENTER, *line, FontId::proportional(10.0), p.muted);
    }
    painter.rect_filled(lane, 0.0, VELOCITY_LANE);
    for fraction in [0.0, 0.5, 1.0] {
        let y = lane.top() + ((lane.height() - 1.0) * fraction).round();
        painter.line_segment([Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(15)));
    }
    let x_of = |ms: f64| lane.left() + ((ms - frame.start_ms) / frame.ms_per_px) as f32;
    let (pos, pressed, released, m) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.any_released(), i.modifiers));
    // The wheel bends a ramp while it is drawn (Shift may turn it sideways).
    if let Some(ramp) = roll.ramp.as_mut() {
        let turn = ui.input(|i| i.events.iter().find_map(|e| match e {
            egui::Event::MouseWheel { delta, .. } => Some(if delta.y != 0.0 { -delta.y } else { -delta.x }),
            _ => None,
        }));
        if let Some(turn) = turn {
            ramp.curve = ks::ramp_bend(ramp.curve, f64::from(turn));
        }
    }
    if let Some(q) = pos {
        let height = f64::from(lane.height());
        let velocity = ks::velocity_at_y(f64::from(q.y - lane.top()), height);
        let ms = (frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px).max(0.0);
        if hovered && pressed && lane.contains(q) && m.shift && roll.ramp.is_none() {
            let curve = ks::ramp_curve(m.alt, m.ctrl, 0.0);
            roll.ramp = Some(Ramp { start_ms: ms, end_ms: ms, start_vel: velocity, end_vel: velocity, curve, keys: curve });
        } else if let Some(ramp) = roll.ramp.as_mut() {
            (ramp.curve, ramp.keys) = ks::ramp_move(ramp.curve, ramp.keys, m.alt, m.ctrl);
            ramp.end_ms = ms;
            ramp.end_vel = velocity;
        } else if hovered && pressed && lane.contains(q) && roll.velocity.is_none() {
            let reach = f64::from(BAR_REACH_PX) * frame.ms_per_px;
            let at = frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px;
            let best = notes.iter().filter(|n| (n.start_ms - at).abs() <= reach).min_by(|a, b| (a.start_ms - at).abs().total_cmp(&(b.start_ms - at).abs()));
            if let Some(note) = best {
                roll.selected = Some(note.index);
                roll.velocity = Some((note.index, velocity));
            }
        } else if let Some((index, _)) = roll.velocity {
            roll.velocity = Some((index, velocity));
        }
        if released
            && let Some(ramp) = roll.ramp.take()
            && ramp.end_ms != ramp.start_ms
            && let Some(track) = roll.track_id()
        {
            asks.push(Ask::Send(json!({
                "kind": "velocity_ramp", "trackId": track,
                "startMs": ramp.start_ms.round(), "endMs": ramp.end_ms.round(),
                "startVelocity": ramp.start_vel, "endVelocity": ramp.end_vel, "curve": ramp.curve.clamp(-4.0, 4.0),
            })));
        }
        if released && let Some((index, velocity)) = roll.velocity.take()
            && let Some(track) = roll.track_id()
            && notes.iter().any(|n| n.index == index && n.velocity != velocity)
        {
            asks.push(Ask::Send(json!({ "kind": "set_velocity", "trackId": track, "noteIndex": index, "velocity": velocity })));
        }
    }
    for note in notes {
        let x = x_of(note.start_ms).round();
        if x < lane.left() || x > lane.right() {
            continue;
        }
        // The ramp or bar being dragged shows over the note's own velocity (`shownVelocity`).
        let velocity = roll.ramp.and_then(|r| r.velocity_at(note.start_ms)).unwrap_or_else(|| roll.velocity.filter(|v| v.0 == note.index).map_or(note.velocity, |v| v.1));
        let bar = ((lane.height() - 2.0) * f32::from(velocity) / 127.0).round().max(1.0);
        let state = note_state(note);
        let selected = roll.selected == Some(note.index);
        let width = if state == 1 || selected { 5.0 } else { 3.0 };
        let tone = if state == 0 { NOTE_MUTED } else { ks::velocity_colour(f64::from(velocity)) };
        let b = Rect::from_min_size(Pos2::new(x, lane.bottom() - bar), egui::vec2(width, bar));
        if state == 1 {
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, tone), egui::StrokeKind::Inside);
        } else {
            painter.rect_filled(b, 0.0, tone);
        }
        if selected {
            painter.rect_stroke(b.expand(0.5), 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
        }
    }
    if let Some(ramp) = roll.ramp {
        let points: Vec<Pos2> = (0..=24).map(|i| {
            let ms = ramp.start_ms + (ramp.end_ms - ramp.start_ms) * f64::from(i) / 24.0;
            let velocity = ramp.velocity_at(ms).unwrap_or(ramp.start_vel);
            Pos2::new(x_of(ms), lane.top() + (lane.height() - 2.0) * (1.0 - f32::from(velocity) / 127.0) + 1.0)
        }).collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.5, Color32::from_rgb(0xef, 0xc1, 0x6a))));
    }
}

/// The scanned plug-ins a keysound track may use (`instrumentChoices`): instruments only, by name.
fn instrument_choices(summary: &Summary) -> Vec<&ks::Plugin> {
    let mut choices: Vec<&ks::Plugin> = summary.vst3_plugins.iter().filter(|p| p.is_instrument).collect();
    choices.sort_by_key(|p| p.name.to_lowercase());
    choices
}

/// The Inspector in Keysounds mode (Tauri `InspectorKeysounds`): the active track, its instrument
/// slot (the piano button opens the list, the Edit icon the VST3's window), the note tools, the
/// scale, and the project. Every button sends the action the Tauri section sends.
pub fn inspector(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, snap_on: bool, jobs: &crate::jobs::Jobs) {
    // A load's answer: the summary it brings, and the SoundFont's toast.
    if let Some((payload, answer)) = roll.loading.as_ref().and_then(|(payload, p)| p.poll().map(|a| (payload.clone(), a.and_then(|a| a)))) {
        roll.loading = None;
        let loaded = answer.and_then(|a| serde_json::from_value::<Summary>(a).map_err(|e| format!("Keysounds: {e}")));
        if roll.take(loaded) && payload["kind"] == "load_soundfont" {
            crate::toasts::show(crate::toasts::Input { tone: "success", title: "SoundFont loaded".into(), body: payload["path"].as_str().unwrap_or_default().into(), ..Default::default() });
        }
    }
    // Generate's answer, once its thread has one.
    if let Some(answer) = roll.generating.as_ref().and_then(crate::jobs::Pending::poll) {
        roll.generating = None;
        match answer.and_then(|a| a) {
            Ok(answer) => {
                crate::bounce::tell_generated(app, &answer["generated"]);
                roll.take_answer(answer);
            }
            Err(error) => crate::toasts::show(crate::toasts::Input { tone: "error", title: "Generate [Keysounds]".into(), body: error, ..Default::default() }),
        }
    }
    let p = &crate::theme::palette();
    if roll.scanning
        && let Some(result) = app.poll_vst3_scan()
    {
        roll.scanning = false;
        if let Err(error) = result {
            app.set_error(Some(format!("Scan VST3: {error}")));
        }
        roll.refresh(app);
    }
    let Some(summary) = roll.summary.clone() else { return };
    let track = summary.active().cloned();
    let mut asks = Vec::new();
    let mut generate = false;
    egui::CollapsingHeader::new("Keysounds").default_open(true).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Track");
            if summary.tracks.is_empty() {
                ui.label(RichText::new("No tracks").weak());
                if ui.small_button("New track").clicked() {
                    asks.push(Ask::AddTrack);
                }
            } else {
                let shown = summary.tracks.iter().position(|t| Some(t.id) == summary.active_track_id).map_or_else(String::new, |i| format!("{} · {}", i + 1, summary.tracks[i].name));
                egui::ComboBox::from_id_salt("ks-track").selected_text(shown).width(170.0).show_ui(ui, |ui| {
                    for (i, t) in summary.tracks.iter().enumerate() {
                        if ui.selectable_label(Some(t.id) == summary.active_track_id, format!("{} · {}", i + 1, t.name)).clicked() {
                            asks.push(Ask::SelectTrack(t.id));
                        }
                    }
                });
            }
        });
        if let Some(t) = &track {
            ui.label(RichText::new(ks::track_caption(Some(t))).weak());
        }
        let choices = instrument_choices(&summary);
        ui.horizontal(|ui| {
            ui.label("Instrument");
            // The slot names the track's instrument; a new track shows "No instrument" until a VST3 or
            // SoundFont is on it ("Kontakt 7 (vst3-2)" drops its instance id).
            let name = track.as_ref().filter(|t| t.has_vst3 || t.is_soundfont).map_or("No instrument".to_string(), |t| match t.instrument.rfind(" (vst3-") {
                Some(at) if t.instrument.ends_with(')') => t.instrument[..at].to_string(),
                _ => t.instrument.clone(),
            });
            let menu = ui.add_enabled_ui(track.is_some(), |ui| ui.menu_button(format!("      {name} ▾"), |ui| {
                ui.label(RichText::new("VST3 instruments").strong().small());
                if choices.is_empty() {
                    ui.label(RichText::new(if roll.scanning { "Scanning…" } else { "None found: Scan VST3" }).weak());
                }
                // A long list scrolls, so Load SFZ / SF2 and Scan stay in reach.
                egui::ScrollArea::vertical().id_salt("track-instruments").max_height(320.0).show(ui, |ui| {
                for plugin in &choices {
                    let label = if plugin.vendor.is_empty() { plugin.name.clone() } else { format!("{} · {}", plugin.name, plugin.vendor) };
                    if ui.add_enabled(summary.sidecar_available, egui::Button::new(label)).clicked()
                        && let Some(t) = &track
                    {
                        asks.push(Ask::Send(json!({ "kind": "load_vst3", "trackId": t.id, "pluginPath": plugin.path, "pluginUid": plugin.id, "pluginName": plugin.name })));
                        ui.close();
                    }
                }
                });
                ui.separator();
                if ui.button("Load SFZ / SF2…").clicked() {
                    if let (Some(t), Some(path)) = (&track, rfd::FileDialog::new().set_title("Choose SoundFont or SFZ instrument").add_filter("SoundFont / SFZ", &["sf2", "sfz"]).pick_file()) {
                        asks.push(Ask::Send(json!({ "kind": "load_soundfont", "trackId": t.id, "path": path.to_string_lossy(), "presetIndex": 0 })));
                    }
                    ui.close();
                }
                if ui.add_enabled(!roll.scanning, egui::Button::new(if roll.scanning { "Scanning…" } else { "Scan VST3" })).clicked() {
                    app.spawn_vst3_scan(false);
                    roll.scanning = true;
                }
            }).response).inner;
            crate::drums::piano_icon(ui, menu.rect);
            let loaded = track.as_ref().is_some_and(|t| t.has_vst3);
            if ui.add_enabled(loaded, egui::Button::new("Edit")).on_hover_text(if loaded { "Open the instrument's window" } else { "Load a VST3 instrument first" }).clicked()
                && let Some(t) = &track
            {
                asks.push(Ask::Send(json!({ "kind": "open_editor", "trackId": t.id })));
            }
        });
        if let Some(t) = track.as_ref().filter(|t| t.is_soundfont && t.soundfont_presets.len() > 1) {
            ui.horizontal(|ui| {
                ui.label("Preset");
                let shown = t.soundfont_presets.get(t.soundfont_preset).cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("ks-sf-preset").selected_text(shown).show_ui(ui, |ui| {
                    for (i, preset) in t.soundfont_presets.iter().enumerate() {
                        if ui.selectable_label(i == t.soundfont_preset, preset).clicked() && i != t.soundfont_preset {
                            asks.push(Ask::Send(json!({ "kind": "set_soundfont_preset", "trackId": t.id, "presetIndex": i })));
                        }
                    }
                });
            });
        }
        if let Some(t) = &track
            && ui.add(egui::Button::new(RichText::new("Delete track").color(p.error))).clicked()
        {
            asks.push(Ask::Send(json!({ "kind": "delete_track", "trackId": t.id })));
        }
        let (status, tone) = ks::keysounds_status(&summary, track.as_ref(), choices.len());
        if !status.is_empty() {
            ui.label(RichText::new(status).small().color(match tone {
                "ready" => p.accent,
                "warning" => p.warning,
                _ => p.secondary,
            }));
        }

        ui.label(RichText::new("Notes").weak().small());
        let notes = track.as_ref().map_or(0, |t| t.notes.len());
        let id = track.as_ref().map(|t| t.id);
        ui.horizontal_wrapped(|ui| {
            let mut tool = |ui: &mut egui::Ui, enabled: bool, label: &str, hint: &str, payload: Value| {
                if ui.add_enabled(enabled, egui::Button::new(label)).on_hover_text(hint).clicked() {
                    asks.push(Ask::Send(payload));
                }
            };
            tool(ui, notes > 0 && snap_on, "Snap to grid", if snap_on { "Snap every note start to the editor's snap" } else { "Turn Snap on to snap notes to the grid" }, json!({ "kind": "snap_notes_to_grid", "trackId": id }));
            tool(ui, notes > 0, "Trim overlaps", "Trim each note where the next one starts", json!({ "kind": "trim_overlaps", "trackId": id }));
            tool(ui, notes >= 2, "Strum", "Strum simultaneous chord notes (+20 ms per voice)", json!({ "kind": "strum_notes", "trackId": id, "spreadMs": 20, "direction": "up", "chordToleranceMs": 15 }));
            tool(ui, notes > 0, "Humanise", "Subtly humanise timing (±10 ms) and velocity (±12)", json!({ "kind": "humanise_notes", "trackId": id, "timingMs": 10, "velocityRange": 12 }));
            tool(ui, notes > 0, "Sync to objects", "Move each note onto the nearest hit object (50 ms at most)", json!({ "kind": "sync_to_objects", "trackId": id, "maxShiftMs": 50 }));
        });
        ui.horizontal(|ui| {
            ui.label("Transpose");
            for (label, semitones) in [("−12", -12), ("−1", -1), ("+1", 1), ("+12", 12)] {
                if ui.add_enabled(notes > 0, egui::Button::new(label).small()).clicked() {
                    asks.push(Ask::Send(json!({ "kind": "transpose_notes", "trackId": id, "semitones": semitones })));
                }
            }
        });
        if let Some(sync) = &summary.sync_result {
            let synced = sync["syncedCount"].as_u64().unwrap_or(0);
            let unsynced = sync["unsyncedCount"].as_u64().unwrap_or(0);
            let tail = if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() };
            ui.label(RichText::new(format!("Synced to beatmap objects: {synced} {}{tail}", if synced == 1 { "note" } else { "notes" })).small().color(p.accent));
        }

        ui.label(RichText::new("Scale").weak().small());
        ui.horizontal(|ui| {
            ui.label("Root");
            egui::ComboBox::from_id_salt("ks-root").selected_text(ks::NAMES[usize::from(roll.scale_root)]).width(60.0).show_ui(ui, |ui| {
                for (root, name) in ks::NAMES.iter().enumerate() {
                    ui.selectable_value(&mut roll.scale_root, root as u8, *name);
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Scale");
            let label = ks::SCALES.iter().find(|s| s.0 == roll.scale).map_or("Chromatic", |s| s.1);
            egui::ComboBox::from_id_salt("ks-scale").selected_text(label).width(130.0).show_ui(ui, |ui| {
                for (id, name, _) in ks::SCALES {
                    if ui.selectable_label(roll.scale == id, name).clicked() {
                        roll.scale = id;
                        if id == "chromatic" {
                            roll.fold = false;
                        }
                    }
                }
            });
        });
        let chromatic = roll.scale == "chromatic";
        ui.add_enabled(!chromatic, egui::Checkbox::new(&mut roll.fold, "Fold rows to scale"));

        // The keysound project (the Tauri File menu's Save and Open keysound project).
        ui.horizontal(|ui| {
            if ui.button(if summary.dirty { "Save keysound project •" } else { "Save keysound project" }).clicked() {
                asks.push(Ask::Send(json!({ "kind": "save_dawsuks" })));
            }
            if ui.button("Open…").clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("Open Keysound project").add_filter("dawsu! Keysound project", &["dawsuks"]).pick_file()
            {
                asks.push(Ask::Send(json!({ "kind": "load_dawsuks", "path": path.to_string_lossy() })));
            }
        });
        let any_notes = summary.tracks.iter().any(|t| t.note_count > 0);
        let (chords, _) = ks::generate_footer(summary.chord_conflicts.len(), any_notes, false);
        if !chords.is_empty() && ui.button(RichText::new(format!("⚠ {chords}  ›")).color(p.warning)).clicked() {
            roll.chords_open = !roll.chords_open;
        }
        // Generate [Keysounds], with Bounce & Deduplicate… beside it.
        let (_, disabled) = ks::generate_footer(summary.chord_conflicts.len(), any_notes, false);
        ui.horizontal(|ui| {
            if ui.add_enabled(!disabled, egui::Button::new(RichText::new("Generate [Keysounds]").strong())).clicked() {
                generate = true;
            }
            ui.add_enabled_ui(!disabled, |ui| {
                ui.menu_button("▾", |ui| {
                    if ui.button("Generate [Keysounds]").clicked() {
                        generate = true;
                    }
                    if ui.button("Bounce & Deduplicate…").clicked() {
                        roll.bounce = true;
                    }
                })
                .response
                .on_hover_text("More Generate options");
            });
        });
    });
    for ask in asks {
        match ask {
            // A track's plug-in or SoundFont loads on its own thread under the busy screen (plan
            // task 4); a load cannot be cancelled.
            Ask::Send(payload) if matches!(payload["kind"].as_str(), Some("load_vst3" | "load_soundfont")) => {
                if roll.loading.is_none() {
                    let what = payload["pluginName"].as_str().map(str::to_string).or_else(|| payload["path"].as_str().and_then(|p| std::path::Path::new(p).file_name()).map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "the instrument".into());
                    let sent = payload.clone();
                    roll.loading = Some((payload, jobs.spawn(&format!("Loading {what}…"), None, move |app| app.keysounds_action(&sent))));
                }
            }
            ask => roll.run(app, ask),
        }
    }
    if generate && roll.generating.is_none() {
        // The render runs on its own thread, with Cancel on the busy screen (plan task 3).
        roll.generating = Some(jobs.spawn("Generating [Keysounds]…", Some(app.bounce_cancel.clone()), |app| app.keysounds_action(&json!({ "kind": "generate_keysounds" }))));
    }
}

/// Tauri's Synced to beatmap objects body: how many notes moved onto an object, and how many had none.
pub fn sync_text(result: &Value) -> String {
    let synced = result["syncedCount"].as_u64().unwrap_or(0);
    let unsynced = result["unsyncedCount"].as_u64().unwrap_or(0);
    format!("{synced} {} synced{}", if synced == 1 { "note" } else { "notes" }, if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() })
}

/// The chord resolver (Tauri `ChordResolverPopover`): the first chord, the two ways to resolve it,
/// Audition, Apply to This Chord, Apply to All.
pub fn chord_window(ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
    let Some(summary) = roll.summary.clone().filter(|s| roll.chords_open && !s.chord_conflicts.is_empty()) else {
        roll.chords_open = false;
        return;
    };
    let chord = summary.chord_conflicts[0].clone();
    let total = summary.chord_conflicts.len();
    let mut open = true;
    let mut asks = Vec::new();
    egui::Window::new("Chord resolver").open(&mut open).collapsible(false).resizable(false).default_width(340.0).show(ctx, |ui| {
        ui.label(RichText::new(format!("Chord: {}", ks::format_chord_pitches(&chord.pitches))).strong());
        ui.label(RichText::new("osu!standard plays one sample per hit circle (storyboard samples are not used so notes never go silent when storyboards are off).").small().weak());
        for (id, label, about) in ks::CHORD_STRATEGIES {
            ui.radio_value(&mut roll.policy, id, RichText::new(label).strong());
            ui.label(RichText::new(about).small().weak());
        }
        ui.horizontal(|ui| {
            if ui.button("▶ Audition").clicked() {
                for pitch in &chord.pitches {
                    asks.push(Ask::Preview(*pitch, 100));
                }
            }
            if ui.button("Apply to This Chord").clicked() {
                asks.push(Ask::Send(json!({ "kind": "resolve_chord", "trackId": chord.track_id, "timeMs": chord.time_ms, "policy": roll.policy })));
            }
            if ui.button(format!("Apply to All {total} {}", if total == 1 { "Chord" } else { "Chords" })).clicked() {
                asks.push(Ask::Send(json!({ "kind": "resolve_all_chords", "policy": roll.policy })));
                roll.chords_open = false;
            }
        });
    });
    if !open {
        roll.chords_open = false;
    }
    for ask in asks {
        roll.run(app, ask);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri `syncToObjects`' toast body.
    #[test]
    fn sync_says_how_many_notes_moved() {
        assert_eq!(sync_text(&json!({ "syncedCount": 1, "unsyncedCount": 0 })), "1 note synced.");
        assert_eq!(sync_text(&json!({ "syncedCount": 4, "unsyncedCount": 2 })), "4 notes synced (2 not near an object).");
    }
}
