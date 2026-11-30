//! The keysound piano roll on the timeline (MAP.md W3-2, Tauri `KeysoundRollSurface`,
//! `KeysoundTrackList`, `KeysoundVelocitySurface` and `rollPaint.js`): the track list and the keys
//! in the lane column, the roll under the editor's own ruler and time axis, the velocity lane in
//! place of the volume lane. Gestures preview here and send one keysounds action on release.

use crate::keysounds::{self as ks, Note, RollAxis, SnapScene, Summary, TimeAxis};
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};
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
}

impl Default for Roll {
    fn default() -> Self {
        Roll { summary: None, selected: None, ghosts: true, object_lines: true, scale_root: 0, scale: "chromatic", fold: false, scroll_y: None, row_height: 14.0, drag: None, velocity: None }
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
    fn take(&mut self, app: &mut Application, answer: Result<Summary, String>) -> bool {
        match answer {
            Ok(summary) => {
                let notes = summary.active().map_or(0, |t| t.notes.len());
                self.selected = self.selected.filter(|s| *s < notes);
                self.summary = Some(summary);
                true
            }
            Err(error) => {
                app.set_error(Some(error));
                false
            }
        }
    }

    /// Reads the summary again (entering the mode, another map).
    pub fn refresh(&mut self, app: &mut Application) {
        let answer = ks::act(app, json!({ "kind": "view" }));
        self.take(app, answer);
    }

    pub fn send(&mut self, app: &mut Application, payload: Value) -> bool {
        let answer = ks::act(app, payload);
        self.take(app, answer)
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
                self.send(app, payload);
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
    let p = &crate::theme::DARK;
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

    side(ui, roll, frame, &axis, &mut asks);
    velocity_lane(ui, roll, frame, &notes, hovered, &mut asks);
    asks
}

/// The lane column: the track list, then the keys (a press auditions the key).
fn side(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, axis: &RollAxis, asks: &mut Vec<Ask>) {
    let p = &crate::theme::DARK;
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
    let p = &crate::theme::DARK;
    let lane = frame.lower;
    let painter = ui.painter_at(lane.union(frame.lower_side));
    painter.rect_filled(frame.lower_side, 0.0, p.panel);
    painter.text(Pos2::new(frame.lower_side.left() + 10.0, lane.top() + 12.0), Align2::LEFT_CENTER, "Velocity", FontId::proportional(13.0), p.text);
    painter.rect_filled(lane, 0.0, VELOCITY_LANE);
    for fraction in [0.0, 0.5, 1.0] {
        let y = lane.top() + ((lane.height() - 1.0) * fraction).round();
        painter.line_segment([Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(15)));
    }
    let x_of = |ms: f64| lane.left() + ((ms - frame.start_ms) / frame.ms_per_px) as f32;
    let (pos, pressed, released) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.any_released()));
    if let Some(q) = pos {
        let height = f64::from(lane.height());
        let velocity = ks::velocity_at_y(f64::from(q.y - lane.top()), height);
        if hovered && pressed && lane.contains(q) && roll.velocity.is_none() {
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
        let velocity = roll.velocity.filter(|v| v.0 == note.index).map_or(note.velocity, |v| v.1);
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
}
