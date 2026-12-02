//! The keysound piano roll on the timeline (MAP.md W3-2, Tauri `KeysoundRollSurface`,
//! `KeysoundTrackList`, `KeysoundVelocitySurface` and `rollPaint.js`): the track list and the keys
//! in the lane column, the roll under the editor's own ruler and time axis, the velocity lane in
//! place of the volume lane. Gestures preview here and send one keysounds action on release.

use crate::keysounds::{self as ks, Note, RollAxis, SnapScene, Summary, TimeAxis};
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use serde_json::{Value, json};

const OBJECT_LINE: Color32 = Color32::from_rgba_premultiplied(0x43, 0x36, 0x1e, 0x47);
const KEYS_W: f32 = 44.0;
const TRACK_H: f32 = 46.0;
const BAR_REACH_PX: f32 = 6.0;

/// A gesture under way: a note dragged, a note drawn, or an erase.
#[derive(Clone, Debug)]
pub(crate) enum Drag {
    Note { index: usize, resize: bool, x0: f32, y0: f32, payload: Option<Value> },
    Draw { start: f64, length: f64, pitch: u8, x0: f32, end: f64, dragged: bool },
    Erase { indices: Vec<usize>, last: (f64, f64) },
}

/// Keysounds mode's state between frames: the summary, the selected note, the roll's scroll and
/// row height, its toggles and the gesture under way.
pub struct Roll {
    pub summary: Option<Summary>,
    pub selected: Option<usize>,
    pub selected_notes: std::collections::BTreeSet<usize>,
    pub clipboard: Vec<crate::keysound_keys::ClipboardNote>,
    pub ghosts: bool,
    pub object_lines: bool,
    pub scale_root: u8,
    pub scale: &'static str,
    pub fold: bool,
    scroll_y: Option<f32>,
    row_height: f32,
    pub(crate) drag: Option<Drag>,
    pub(crate) velocity: Option<(usize, u8)>,
    pub(crate) vel_paint: Option<crate::keysound_keys::VelPaint>,
    /// A Shift+drag velocity ramp: start and end time and velocity, its curve and the keys' shape.
    pub(crate) ramp: Option<Ramp>,
    pub vel_handles: crate::volume_handles::State,
    pub(crate) last_track_id: Option<u64>,
    /// A VST3 scan runs on the backend's thread; the summary is read again when it ends.
    pub(crate) scanning: bool,
    /// A Keysounds VST3 instrument is loading on a background worker thread.
    loading_vst3: bool,
    /// A direct Generate [Keysounds] bounce is running on a background worker thread.
    generating: bool,
    /// Musical Typing and the keys it holds down.
    pub typing: ks::Typing,
    pub held: Vec<String>,
    /// The chord resolver is open, with the policy picked in it.
    pub chords_open: bool,
    policy: &'static str,
    /// Bounce & Deduplicate… was picked (the app opens the dialog).
    pub bounce: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ramp {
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
        Roll { summary: None, selected: None, selected_notes: Default::default(), clipboard: Vec::new(), ghosts: true, object_lines: true, scale_root: 0, scale: "chromatic", fold: false, scroll_y: None, row_height: 14.0, drag: None, velocity: None, vel_paint: None, ramp: None, vel_handles: Default::default(), last_track_id: None, scanning: false, loading_vst3: false, generating: false, typing: ks::Typing::default(), held: Vec::new(), chords_open: false, policy: "flatten_polyphonic", bounce: false }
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
    /// Polls background Keysounds VST3 load and Generate jobs unconditionally so folding the
    /// Inspector or leaving Keysounds mode cannot strand results or collide with `KeyBounce`.
    pub fn poll_background(&mut self, ctx: &egui::Context, app: &mut Application) {
        if self.loading_vst3 {
            if let Some(result) = app.poll_keysounds_vst3_load() {
                self.loading_vst3 = false;
                match result {
                    Ok(answer) => self.take_answer(answer),
                    Err(error) => app.set_error(Some(format!("Load VST3: {error}"))),
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        if self.generating {
            if let Some(outcome) = app.take_keysounds_bounce_result() {
                self.generating = false;
                match outcome {
                    Ok(answer) => {
                        crate::bounce::tell_generated(app, &answer["generated"]);
                        self.take_answer(answer);
                    }
                    Err(error) => crate::toasts::show(crate::toasts::Input { tone: "error", title: "Generate [Keysounds]".into(), body: error, ..Default::default() }),
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
    }

    /// A ramp or velocity handle drag is active: lock timeline wheel zoom/pan/scroll (M5).
    pub fn wants_wheel(&self) -> bool {
        self.ramp.is_some() || self.vel_handles.is_active()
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
                self.sync_after_summary(&summary);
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
                    let found = ks::find_note_index(self.notes(), start, pitch);
                    self.set_single_selection(found);
                    self.preview(app, pitch, 100);
                }
            }
            Ask::Moved { payload, from_pitch, velocity } => {
                if self.send(app, payload.clone()) && payload["kind"] == "move_note" {
                    let pitch = payload["pitch"].as_u64().unwrap_or(0) as u8;
                    let found = ks::find_note_index(self.notes(), payload["startMs"].as_f64().unwrap_or(0.0), pitch);
                    self.set_single_selection(found);
                    if pitch != from_pitch {
                        self.preview(app, pitch, velocity);
                    }
                }
            }
            Ask::Delete(indices) => {
                let Some(track) = track.filter(|_| !indices.is_empty()) else { return };
                let next = ks::selection_after_delete(self.selected, &indices);
                self.clear_selection();
                if self.send(app, json!({ "kind": "delete_notes", "trackId": track, "noteIndices": indices })) {
                    self.set_single_selection(next);
                }
            }
            Ask::Preview(pitch, velocity) => self.preview(app, pitch, velocity),
            Ask::SelectTrack(id) => {
                if self.send(app, json!({ "kind": "select_track", "trackId": id })) {
                    self.clear_selection();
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

    let painter = ui.painter_at(area.union(frame.side));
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
                if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                    roll.toggle_selection(index);
                } else {
                    roll.set_single_selection(Some(index));
                    roll.drag = Some(Drag::Note { index, resize: edge, x0: q.x, y0: q.y, payload: None });
                }
            } else if tool == "draw" || alt {
                let (start, length, pitch) = placed();
                roll.drag = Some(Drag::Draw { start, length, pitch, x0: q.x, end: start + length, dragged: false });
            } else {
                roll.clear_selection();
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
        let roll_base = match tool {
            "draw" => dawsu_editor::tools::ToolKind::Draw,
            "erase" => dawsu_editor::tools::ToolKind::Erase,
            _ => dawsu_editor::tools::ToolKind::Select,
        };
        let eff = crate::timeline_ux::effective_tool(roll_base, alt && roll_base == dawsu_editor::tools::ToolKind::Select);
        let cursor = if eff == dawsu_editor::tools::ToolKind::Erase || eff == dawsu_editor::tools::ToolKind::Draw || landing.is_some() {
            egui::CursorIcon::Crosshair
        } else if let Some((_, edge)) = hit {
            if edge { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab }
        } else {
            egui::CursorIcon::Default
        };
        if on_roll {
            ui.ctx().set_cursor_icon(cursor);
            crate::timeline_ux::paint_tool_cursor_badge(ui.ctx(), q, eff, alt && roll_base == dawsu_editor::tools::ToolKind::Select, p);
        }
    }
    if let Some(Drag::Draw { start, pitch, end, .. }) = &roll.drag {
        landing = Some((*start, *end, *pitch));
    }

    // The rows: black keys and out-of-scale rows darker, an octave line under each C.
    painter.rect_filled(area, 0.0, p.chrome);
    let (first, last) = ks::visible_rows(&axis);
    for row in first..=last.max(0) as usize {
        let Some(&pitch) = pitches.get(row) else { break };
        let y = area.top() + row as f32 * roll.row_height - axis.scroll_y as f32;
        let outside = !roll.fold && ks::scale_pitch_mask(f64::from(roll.scale_root), roll.scale) >> (pitch % 12) & 1 == 0;
        if outside || ks::is_black_key(pitch) {
            painter.rect_filled(Rect::from_min_size(Pos2::new(area.left(), y), egui::vec2(area.width(), roll.row_height)), 0.0, if outside { p.grid_bg } else { p.panel });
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
    let track_audible = roll.track_id().is_none_or(|tid| ks::is_track_audible(roll.summary.as_ref(), tid));
    for note in order {
        let drawn = shown(note);
        let Some(b) = rect_of(&drawn) else { continue };
        if b.right() < area.left() || b.left() > area.right() || b.bottom() < area.top() || b.top() > area.bottom() {
            continue;
        }
        let state = if !track_audible { 0 } else { note_state(note) };
        let tone = ks::velocity_colour(f64::from(drawn.velocity));
        if state != 1 {
            painter.rect_filled(b, 0.0, if state == 0 { p.disabled } else { tone });
        }
        let edge = if roll.is_selected(note.index) { Color32::WHITE } else if state == 1 { tone } else { Color32::from_black_alpha(115) };
        painter.rect_stroke(b, 0.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        if roll.row_height >= 11.0 && b.width() >= 22.0 {
            painter.text(Pos2::new(b.left() + 3.0, b.center().y), Align2::LEFT_CENTER, ks::pitch_name(drawn.pitch), FontId::proportional(9.0), if state == 1 { tone } else { p.accent_ink });
        }
        if erasing.contains(&note.index) {
            painter.rect_filled(b, 0.0, p.error.gamma_multiply(0.55));
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, p.error), egui::StrokeKind::Inside);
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
            ruler_painter.add(egui::Shape::convex_polygon(shape, p.warning, Stroke::new(1.0, p.ruler)));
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

/// The lane column: the track list (matching `KeysoundTrackList.svelte`), then the 44 px keys.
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
    painter.vline(keys.left() - 0.5, frame.side.top()..=frame.side.bottom(), Stroke::new(1.0, p.canvas));
    let Some(summary) = &roll.summary else { return };
    let painter = ui.painter_at(list);
    let mut y = list.top();
    if summary.tracks.is_empty() {
        let hint = "No keysound tracks yet. Add a track below, then click in the roll to place notes.";
        let inner_w = (list.width() - 40.0).max(40.0);
        let galley = painter.layout(hint.into(), FontId::proportional(12.0), p.secondary, inner_w);
        let box_h = galley.size().y + 24.0;
        let box_rect = Rect::from_min_size(Pos2::new(list.left() + 8.0, y + 10.0), egui::vec2((list.width() - 16.0).max(40.0), box_h));
        painter.rect_filled(box_rect, 8.0, Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 13));
        crate::chrome::dashed_rect(&painter, box_rect, Stroke::new(1.0, p.border), 5.0, 4.0);
        painter.galley(Pos2::new(box_rect.left() + 12.0, box_rect.top() + 12.0), galley, p.secondary);
        y = box_rect.bottom() + 10.0;
    }
    let any_solo = summary.tracks.iter().any(|t| t.solo);
    for (index, track) in summary.tracks.iter().enumerate() {
        let row = Rect::from_min_size(Pos2::new(list.left(), y), egui::vec2(list.width(), TRACK_H));
        if row.top() > list.bottom() {
            break;
        }
        let active = summary.active_track_id == Some(track.id);
        let audible = !track.muted && (!any_solo || track.solo);
        let bg = if active { Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 36) } else { p.panel };
        painter.rect_filled(row, 0.0, bg);

        // Left 24 px full-height number block (`#5ac8fa`/`#000` active, `#3a3a41`/`#c7c7cc` idle).
        let num_rect = Rect::from_min_size(row.min, egui::vec2(24.0, TRACK_H - 1.0));
        let num_fill = if active && audible { p.accent } else if active { p.disabled } else { p.selected };
        painter.rect_filled(num_rect, 0.0, num_fill);
        painter.text(num_rect.center(), Align2::CENTER_CENTER, (index + 1).to_string(), crate::theme::semibold(11.0), if active { Color32::BLACK } else if audible { p.secondary } else { p.muted });

        // Right 24×25 M / S buttons (`gap: 3 px`, right margin `6 px`).
        let s_rect = Rect::from_min_size(Pos2::new(row.right() - 6.0 - 24.0, row.center().y - 12.5), egui::vec2(24.0, 25.0));
        let m_rect = Rect::from_min_size(Pos2::new(s_rect.left() - 3.0 - 24.0, row.center().y - 12.5), egui::vec2(24.0, 25.0));
        for (slot, (btn_rect, label, on, on_fill, kind, tip)) in [
            (m_rect, "M", track.muted, p.accent, "toggle_mute", format!("Mute {}", track.name)),
            (s_rect, "S", track.solo, p.warning, "toggle_solo", format!("Solo {}", track.name)),
        ]
        .into_iter()
        .enumerate()
        {
            let resp = ui.interact(btn_rect, ui.scope_id().with(("ks-ms", track.id, slot)), egui::Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &tip));
            let resp = resp.on_hover_text(tip);
            let fill = if on { on_fill } else if resp.hovered() { p.hover } else { p.control };
            let stroke = if on { Stroke::NONE } else { Stroke::new(1.0, p.border) };
            let ink = if on { Color32::BLACK } else if resp.hovered() { p.text } else { p.secondary };
            painter.rect(btn_rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
            painter.text(btn_rect.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(12.0), ink);
            if resp.clicked() {
                asks.push(Ask::Send(json!({ "kind": kind, "trackId": track.id })));
            }
        }

        // Track name (13 px medium) + caption (11 px muted), truncated clear of M/S.
        let text_left = num_rect.right() + 8.0;
        let text_w = (m_rect.left() - 4.0 - text_left).max(12.0);
        let mut name_job = egui::text::LayoutJob::simple_singleline(track.name.clone(), crate::theme::medium(13.0), if audible { p.text } else { p.muted });
        name_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        let name_g = ui.fonts_mut(|f| f.layout_job(name_job));
        painter.galley(Pos2::new(text_left, row.top() + 8.0), name_g, p.text);

        let mut cap_job = egui::text::LayoutJob::simple_singleline(ks::track_caption(Some(track)), FontId::proportional(11.0), p.muted);
        cap_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        let cap_g = ui.fonts_mut(|f| f.layout_job(cap_job));
        painter.galley(Pos2::new(text_left, row.top() + 26.0), cap_g, p.muted);

        // Select row click area (left of M/S).
        let main_rect = Rect::from_min_max(row.min, Pos2::new(m_rect.left() - 2.0, row.bottom()));
        if ui.interact(main_rect, ui.scope_id().with(("ks-track", track.id)), egui::Sense::click()).on_hover_text(&track.name).clicked() && !active {
            asks.push(Ask::SelectTrack(track.id));
        }

        // Bottom 1 px `#0e0e10` separator and 1 px inset `#5ac8fa` active border.
        painter.hline(row.left()..=row.right(), row.bottom() - 0.5, Stroke::new(1.0, p.canvas));
        if active {
            painter.rect_stroke(Rect::from_min_max(row.min, Pos2::new(row.right(), row.bottom() - 1.0)), 0.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        }
        y += TRACK_H;
    }
    // 34 px full-width Add track / Import .mid… action rows (`14×14` Plus icon + 13 px medium).
    for (id_tag, label, ask) in [("add", "Add track", Ask::AddTrack), ("import", "Import .mid…", Ask::ImportMidi)] {
        let row = Rect::from_min_size(Pos2::new(list.left(), y), egui::vec2(list.width(), 34.0));
        if row.top() > list.bottom() {
            break;
        }
        let resp = ui.interact(row, ui.scope_id().with(("ks-foot-row", id_tag)), egui::Sense::click()).on_hover_text(label);
        painter.rect_filled(row, 0.0, if resp.hovered() { p.hover } else { p.panel });
        let ink = if resp.hovered() { p.text } else { p.secondary };
        if let Some(icon) = crate::chrome::icon(ui.ctx(), "Plus") {
            let ir = Rect::from_center_size(Pos2::new(row.left() + 23.0, row.center().y), egui::vec2(14.0, 14.0));
            painter.image(icon.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), ink);
        }
        painter.text(Pos2::new(row.left() + 38.0, row.center().y), Align2::LEFT_CENTER, label, crate::theme::medium(13.0), ink);
        painter.hline(row.left()..=row.right(), row.bottom() - 0.5, Stroke::new(1.0, p.canvas));
        if resp.clicked() {
            asks.push(ask);
        }
        y += 34.0;
    }
}

/// The velocity lane: a bar per note at its start; a press on a bar drags its velocity.
/// The left header column (`Velocity | Mixer` + ramp tips) is drawn by `timeline.rs`.
fn velocity_lane(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, notes: &[Note], hovered: bool, asks: &mut Vec<Ask>) {
    let p = crate::theme::palette();
    let lane = frame.lower;
    let painter = ui.painter_at(lane);
    painter.rect_filled(lane, 0.0, p.volume);
    for fraction in [0.0, 0.5, 1.0] {
        let y = lane.top() + ((lane.height() - 1.0) * fraction).round();
        painter.line_segment([Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(15)));
    }
    let x_of = |ms: f64| lane.left() + ((ms - frame.start_ms) / frame.ms_per_px) as f32;
    let y_of = |v: f32| lane.top() + (lane.height() - 2.0) * (1.0 - v.clamp(0.0, 127.0) / 127.0) + 1.0;
    let mut vbars = crate::volume_handles::from_keysound_notes(notes, roll);
    let (pos, pressed, released, right_down, any_down, m) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.secondary_pressed(), i.pointer.any_down(), i.modifiers));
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
    let draw_tool = frame.tool == dawsu_editor::tools::ToolKind::Draw;
    let vh_suppressed = m.shift || draw_tool;
    if right_down && (roll.ramp.is_some() || roll.velocity.is_some() || roll.vel_paint.is_some()) {
        (roll.ramp, roll.velocity, roll.vel_paint) = (None, None, None);
    } else if let Some(q) = pos {
        let velocity = ks::velocity_at_y(f64::from(q.y - lane.top()), f64::from(lane.height()));
        let ms = (frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px).max(0.0);
        let ctrl = m.ctrl || m.command;
        let vh_owned = roll.ramp.is_none() && roll.velocity.is_none() && roll.vel_paint.is_none() && roll.vel_handles.owns_pointer(lane, &vbars, x_of, q, m, vh_suppressed, pressed, BAR_REACH_PX);
        let over_handle = !egui::Popup::is_any_open(ui.ctx()) && ui.ctx().layer_id_at(q).is_none_or(|l| l.order == egui::Order::Background) && roll.vel_handles.contains_handle(q);
        let (ramp_hover, bar_hover) = (hovered || (vh_suppressed && over_handle), hovered || (ctrl && over_handle));
        if ramp_hover && pressed && lane.contains(q) && m.shift && roll.ramp.is_none() && !roll.vel_handles.is_active() {
            let curve = ks::ramp_curve(m.alt, m.ctrl, 0.0);
            roll.ramp = Some(Ramp { start_ms: ms, end_ms: ms, start_vel: velocity, end_vel: velocity, curve, keys: curve });
        } else if let Some(ramp) = roll.ramp.as_mut() {
            (ramp.curve, ramp.keys) = ks::ramp_move(ramp.curve, ramp.keys, m.alt, m.ctrl);
            (ramp.end_ms, ramp.end_vel) = (ms, velocity);
        } else if ramp_hover && !vh_owned && pressed && lane.contains(q) && (draw_tool || m.alt) && !ctrl && roll.velocity.is_none() && roll.vel_paint.is_none() {
            roll.vel_paint = Some(crate::keysound_keys::VelPaint::start(notes, ms, velocity, f64::from(BAR_REACH_PX) * frame.ms_per_px));
        } else if let Some(paint) = roll.vel_paint.as_mut() {
            paint.apply(notes, ms, velocity, (3.5 * frame.ms_per_px).max(5.0));
        } else if bar_hover && !vh_owned && pressed && lane.contains(q) && roll.velocity.is_none() {
            let (reach, at) = (f64::from(BAR_REACH_PX) * frame.ms_per_px, frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px);
            if let Some(note) = notes.iter().filter(|n| (n.start_ms - at).abs() <= reach).min_by(|a, b| (a.start_ms - at).abs().total_cmp(&(b.start_ms - at).abs())) {
                if ctrl { roll.toggle_selection(note.index); } else { roll.set_single_selection(Some(note.index)); roll.velocity = Some((note.index, velocity)); }
            }
        } else if let Some((index, _)) = roll.velocity {
            roll.velocity = Some((index, velocity));
        }
        if (released || !any_down) && let Some(ramp) = roll.ramp.take() && ramp.end_ms != ramp.start_ms && let Some(track) = roll.track_id() {
            asks.push(Ask::Send(json!({ "kind": "velocity_ramp", "trackId": track, "startMs": ramp.start_ms.round(), "endMs": ramp.end_ms.round(), "startVelocity": ramp.start_vel, "endVelocity": ramp.end_vel, "curve": ramp.curve.clamp(-4.0, 4.0) })));
        }
        if (released || !any_down) && let Some(paint) = roll.vel_paint.take() && let Some(track) = roll.track_id() {
            let pairs = paint.finish_pairs(notes);
            if !pairs.is_empty() {
                asks.push(Ask::Send(json!({ "kind": "set_velocities", "trackId": track, "updates": pairs })));
            }
        }
        if (released || !any_down) && let Some((index, velocity)) = roll.velocity.take() && let Some(track) = roll.track_id() && notes.iter().any(|n| n.index == index && n.velocity != velocity) {
            asks.push(Ask::Send(json!({ "kind": "set_velocity", "trackId": track, "noteIndex": index, "velocity": velocity })));
        }
    } else if !any_down {
        (roll.ramp, roll.velocity, roll.vel_paint) = (None, None, None);
    }
    crate::volume_handles::paint_ghosts(&painter, &roll.vel_handles, lane, false, x_of, y_of);
    let track_audible = roll.track_id().is_none_or(|tid| ks::is_track_audible(roll.summary.as_ref(), tid));
    for note in notes {
        let x = x_of(note.start_ms).round();
        if x < lane.left() || x > lane.right() { continue; }
        let velocity = roll.ramp.and_then(|r| r.velocity_at(note.start_ms))
            .or_else(|| roll.vel_paint.as_ref().and_then(|p| p.preview(note.index)))
            .or_else(|| roll.vel_handles.preview_value(note.index, dawsu_editor::volume_transform::ValueBounds::KEYSOUNDS).map(|v| v.clamp(1, 127) as u8))
            .unwrap_or_else(|| roll.velocity.filter(|v| v.0 == note.index).map_or(note.velocity, |v| v.1));
        let bar = ((lane.height() - 2.0) * f32::from(velocity) / 127.0).round().max(1.0);
        let (state, selected) = (if !track_audible { 0 } else { note_state(note) }, roll.is_selected(note.index));
        let tone = if state == 0 { p.disabled } else { ks::velocity_colour(f64::from(velocity)) };
        let b = Rect::from_min_size(Pos2::new(x, lane.bottom() - bar), egui::vec2(if state == 1 || selected { 5.0 } else { 3.0 }, bar));
        if state == 1 { painter.rect_stroke(b, 0.0, Stroke::new(1.0, tone), egui::StrokeKind::Inside); } else { painter.rect_filled(b, 0.0, tone); }
        if selected { painter.rect_stroke(b.expand(0.5), 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside); }
    }
    if let Some(ramp) = roll.ramp {
        let points: Vec<Pos2> = (0..=24).map(|i| { let ms = ramp.start_ms + (ramp.end_ms - ramp.start_ms) * f64::from(i) / 24.0; Pos2::new(x_of(ms), y_of(f32::from(ramp.velocity_at(ms).unwrap_or(ramp.start_vel)))) }).collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.5, Color32::from_rgb(0xef, 0xc1, 0x6a))));
    }
    for b in &mut vbars { b.selected = roll.is_selected(b.id); }
    crate::volume_handles::show_keysounds_velocity_overlay(ui, &painter, lane, notes, &vbars, BAR_REACH_PX, vh_suppressed, roll, x_of, y_of, asks);
}

/// The scanned plug-ins a keysound track may use (`instrumentChoices`): instruments only, by name.
fn instrument_choices(summary: &Summary) -> Vec<&ks::Plugin> {
    let mut choices: Vec<&ks::Plugin> = summary.vst3_plugins.iter().filter(|p| p.is_instrument).collect();
    choices.sort_by_key(|p| p.name.to_lowercase());
    choices
}

/// The Inspector in Keysounds mode (Tauri `InspectorKeysounds`): the active track, its instrument
/// slot (the piano button opens the list, the Edit icon the VST3's window), the note tools, and the
/// scale. Uses `inspector::collapsing` + `field_row` + `static_grip` so it matches `Selection`/`Lane`.
/// The chord alert banner and Generate CTA live in [`inspector_footer`], pinned at the Inspector's bottom.
pub fn inspector(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, snap_on: bool) {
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
    let top = ui.cursor().top();
    crate::inspector::collapsing(ui, "Keysounds", true, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        crate::inspector::field_row(ui, "Track", 30.0, |ui| {
            if summary.tracks.is_empty() {
                if crate::inspector::button(ui, true, "New track").clicked() {
                    asks.push(Ask::AddTrack);
                }
                ui.label(RichText::new("No tracks").size(12.0).color(p.muted));
            } else {
                let shown = summary.tracks.iter().position(|t| Some(t.id) == summary.active_track_id).map_or_else(String::new, |i| format!("{} · {}", i + 1, summary.tracks[i].name));
                egui::ComboBox::from_id_salt("ks-track").selected_text(shown).width(128.0).truncate().show_ui(ui, |ui| {
                    for (i, t) in summary.tracks.iter().enumerate() {
                        if ui.selectable_label(Some(t.id) == summary.active_track_id, format!("{} · {}", i + 1, t.name)).clicked() {
                            asks.push(Ask::SelectTrack(t.id));
                        }
                    }
                });
            }
        });
        if let Some(t) = &track {
            crate::inspector::summary(ui, RichText::new(ks::track_caption(Some(t))).size(11.5).color(p.muted));
        }

        ui.add_space(4.0);
        crate::inspector::summary(ui, RichText::new("Track").size(11.0).color(p.muted));
        let choices = instrument_choices(&summary);
        crate::inspector::field_row(ui, "Instrument", 32.0, |ui| {
            let loaded = track.as_ref().is_some_and(|t| t.has_vst3);
            // Right-to-left layout inside `field_row`: Edit icon button sits at right edge, piano picker to its left.
            let edit_resp = ui.add_enabled_ui(loaded, |ui| {
                let (er, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                let fill = if !loaded { p.control.gamma_multiply(0.55) } else if resp.hovered() { p.hover } else { p.control };
                ui.painter().rect(er, 4.0, fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                if let Some(t) = crate::chrome::icon(ui.ctx(), "EditInstrument") {
                    ui.painter().image(t.id(), Rect::from_center_size(er.center(), egui::vec2(15.0, 15.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), if loaded { p.text } else { p.disabled });
                }
                resp
            }).inner.on_hover_text(if loaded { "Open the instrument's window" } else { "Load a VST3 instrument first" });
            if edit_resp.clicked()
                && let Some(t) = &track
            {
                asks.push(Ask::Send(json!({ "kind": "open_editor", "trackId": t.id })));
            }

            let name = track.as_ref().filter(|t| t.has_vst3 || t.is_soundfont).map_or("No instrument".to_string(), |t| match t.instrument.rfind(" (vst3-") {
                Some(at) if t.instrument.ends_with(')') => t.instrument[..at].to_string(),
                _ => t.instrument.clone(),
            });
            let pick_w = (ui.available_width() - 4.0).clamp(84.0, 130.0);
            let menu = ui.add_enabled_ui(track.is_some(), |ui| {
                let (pr, resp) = ui.allocate_exact_size(egui::vec2(pick_w, 26.0), egui::Sense::click());
                let fill = if track.is_none() { p.control.gamma_multiply(0.55) } else if resp.hovered() { p.hover } else { p.control };
                ui.painter().rect(pr, 4.0, fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                let ink = if track.is_some() { p.text } else { p.disabled };
                if let Some(icon) = crate::chrome::icon(ui.ctx(), "Piano") {
                    ui.painter().image(icon.id(), Rect::from_center_size(Pos2::new(pr.left() + 13.0, pr.center().y), egui::vec2(15.0, 15.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), ink);
                }
                let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(11.5), ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width((pr.width() - 36.0).max(20.0));
                let g = ui.fonts_mut(|f| f.layout_job(job));
                ui.painter().galley(Pos2::new(pr.left() + 24.0, pr.center().y - g.size().y / 2.0), g, ink);
                ui.painter().text(Pos2::new(pr.right() - 8.0, pr.center().y), Align2::RIGHT_CENTER, "▾", FontId::proportional(10.0), p.muted);
                resp
            }).inner.on_hover_text(format!("Track instrument: {name}"));
            egui::Popup::menu(&menu).show(|ui| {
                ui.label(RichText::new("VST3 instruments").strong().small());
                if choices.is_empty() {
                    ui.label(RichText::new(if roll.scanning { "Scanning…" } else { "None found: Scan VST3" }).weak());
                }
                egui::ScrollArea::vertical().id_salt("track-instruments").max_height(320.0).show(ui, |ui| {
                    for plugin in &choices {
                        let active = ks::is_track_vst3_active(track.as_ref(), &plugin.id, &plugin.path, "");
                        let label = if plugin.vendor.is_empty() { plugin.name.clone() } else { format!("{} · {}", plugin.name, plugin.vendor) };
                        if ui.add_enabled(summary.sidecar_available, egui::Button::selectable(active, label)).clicked()
                            && let Some(t) = &track
                        {
                            // Re-picking the track's already-loaded VST3 keeps its live instance and patch state (PR #172).
                            if !active && !roll.loading_vst3 {
                                match app.spawn_keysounds_load_vst3(t.id, std::path::PathBuf::from(&plugin.path), Some(plugin.id.clone()), plugin.name.clone()) {
                                    Ok(()) => roll.loading_vst3 = true,
                                    Err(error) => app.set_error(Some(format!("Load VST3: {error}"))),
                                }
                            }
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
            });
        });
        if let Some(t) = track.as_ref().filter(|t| t.is_soundfont && t.soundfont_presets.len() > 1) {
            crate::inspector::field_row(ui, "Preset", 30.0, |ui| {
                let shown = t.soundfont_presets.get(t.soundfont_preset).cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("ks-sf-preset").selected_text(shown).width(128.0).truncate().show_ui(ui, |ui| {
                    for (i, preset) in t.soundfont_presets.iter().enumerate() {
                        if ui.selectable_label(i == t.soundfont_preset, preset).clicked() && i != t.soundfont_preset {
                            asks.push(Ask::Send(json!({ "kind": "set_soundfont_preset", "trackId": t.id, "presetIndex": i })));
                        }
                    }
                });
            });
        }
        if let Some(t) = &track
            && ui.add(egui::Button::new(RichText::new("Delete track").size(12.0).color(p.error)).fill(p.control).corner_radius(4).min_size(egui::vec2(0.0, 26.0))).clicked()
        {
            asks.push(Ask::Send(json!({ "kind": "delete_track", "trackId": t.id })));
        }
        let (status, tone) = ks::keysounds_status(&summary, track.as_ref(), choices.len());
        if !status.is_empty() {
            crate::inspector::summary(ui, RichText::new(status).size(11.5).color(match tone {
                "ready" => p.accent,
                "warning" => p.warning,
                _ => p.secondary,
            }));
        }

        ui.add_space(4.0);
        crate::inspector::summary(ui, RichText::new("Notes").size(11.0).color(p.muted));
        let notes = track.as_ref().map_or(0, |t| t.notes.len());
        let id = track.as_ref().map(|t| t.id);
        ui.horizontal_wrapped(|ui| {
            let mut tool = |ui: &mut egui::Ui, enabled: bool, label: &str, hint: &str, payload: Value| {
                if crate::inspector::button(ui, enabled, label).on_hover_text(hint).clicked() {
                    asks.push(Ask::Send(payload));
                }
            };
            tool(ui, notes > 0 && snap_on, "Snap to grid", if snap_on { "Snap every note start to the editor's snap" } else { "Turn Snap on to snap notes to the grid" }, json!({ "kind": "snap_notes_to_grid", "trackId": id }));
            tool(ui, notes > 0, "Trim overlaps", "Trim each note where the next one starts", json!({ "kind": "trim_overlaps", "trackId": id }));
            tool(ui, notes >= 2, "Strum", "Strum simultaneous chord notes (+20 ms per voice)", json!({ "kind": "strum_notes", "trackId": id, "spreadMs": 20, "direction": "up", "chordToleranceMs": 15 }));
            tool(ui, notes > 0, "Humanise", "Subtly humanise timing (±10 ms) and velocity (±12)", json!({ "kind": "humanise_notes", "trackId": id, "timingMs": 10, "velocityRange": 12 }));
            tool(ui, notes > 0, "Sync to objects", "Move each note onto the nearest hit object (50 ms at most)", json!({ "kind": "sync_to_objects", "trackId": id, "maxShiftMs": 50 }));
        });
        crate::inspector::field_row(ui, "Transpose", 30.0, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (label, semitones) in [("+12", 12), ("+1", 1), ("−1", -1), ("−12", -12)] {
                if ui.add_enabled(notes > 0, egui::Button::new(RichText::new(label).size(10.5)).fill(p.control).corner_radius(3).min_size(egui::vec2(22.0, 22.0))).clicked() {
                    asks.push(Ask::Send(json!({ "kind": "transpose_notes", "trackId": id, "semitones": semitones })));
                }
            }
        });
        if let Some(sync) = &summary.sync_result {
            let synced = sync["syncedCount"].as_u64().unwrap_or(0);
            let unsynced = sync["unsyncedCount"].as_u64().unwrap_or(0);
            let tail = if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() };
            crate::inspector::summary(ui, RichText::new(format!("Synced to beatmap objects: {synced} {}{tail}", if synced == 1 { "note" } else { "notes" })).size(11.5).color(p.accent));
        }

        ui.add_space(4.0);
        crate::inspector::summary(ui, RichText::new("Scale").size(11.0).color(p.muted));
        crate::inspector::field_row(ui, "Root", 30.0, |ui| {
            egui::ComboBox::from_id_salt("ks-root").selected_text(ks::NAMES[usize::from(roll.scale_root)]).width(68.0).show_ui(ui, |ui| {
                for (root, name) in ks::NAMES.iter().enumerate() {
                    ui.selectable_value(&mut roll.scale_root, root as u8, *name);
                }
            });
        });
        crate::inspector::field_row(ui, "Scale", 30.0, |ui| {
            let label = ks::SCALES.iter().find(|s| s.0 == roll.scale).map_or("Chromatic", |s| s.1);
            egui::ComboBox::from_id_salt("ks-scale").selected_text(label).width(128.0).truncate().show_ui(ui, |ui| {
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
        crate::inspector::field_row(ui, "Fold rows to scale", 28.0, |ui| {
            ui.add_enabled_ui(!chromatic, |ui| {
                if crate::chrome::switch(ui, roll.fold && !chromatic).clicked() {
                    roll.fold = !roll.fold;
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if crate::inspector::button(ui, true, if summary.dirty { "Save keysound project •" } else { "Save keysound project" }).clicked() {
                asks.push(Ask::Send(json!({ "kind": "save_dawsuks" })));
            }
            if crate::inspector::button(ui, true, "Open…").clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("Open Keysound project").add_filter("dawsu! Keysound project", &["dawsuks"]).pick_file()
            {
                asks.push(Ask::Send(json!({ "kind": "load_dawsuks", "path": path.to_string_lossy() })));
            }
        });
    });
    crate::inspector::static_grip(ui, top);
    for ask in asks {
        roll.run(app, ask);
    }
}

/// Sticky bottom footer pinned at the bottom of the Inspector in Keysounds mode (`.insp-ks-foot`):
/// yellow-bordered chord alert banner + 32 px split `#efc16a` Generate [Keysounds] | `#d7ae5f` ▾ CTA.
pub fn inspector_footer(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll) {
    let p = &crate::theme::palette();
    let Some(summary) = roll.summary.clone() else { return };
    let any_notes = summary.tracks.iter().any(|t| t.note_count > 0);
    let (chords, disabled) = ks::generate_footer(summary.chord_conflicts.len(), any_notes, roll.generating);
    let mut generate = false;

    let top_rect = ui.available_rect_before_wrap();
    ui.painter().hline(top_rect.left()..=top_rect.right(), top_rect.top() + 0.5, Stroke::new(1.0, p.border));
    egui::Frame::new()
        .fill(p.panel)
        .inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 10 })
        .show(ui, |ui| {
            let full_w = ui.available_width().max(120.0);
            if !chords.is_empty() {
                let (cr, cresp) = ui.allocate_exact_size(egui::vec2(full_w, 30.0), egui::Sense::click());
                let fill = Color32::from_rgba_unmultiplied(255, 214, 10, if cresp.hovered() { 28 } else { 15 });
                let border = Color32::from_rgba_unmultiplied(255, 214, 10, 115);
                ui.painter().rect(cr, 4.0, fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
                ui.painter().text(Pos2::new(cr.left() + 10.0, cr.center().y), Align2::LEFT_CENTER, format!("⚠ {chords}"), crate::theme::semibold(12.0), p.warning);
                ui.painter().text(Pos2::new(cr.right() - 10.0, cr.center().y), Align2::RIGHT_CENTER, "›", crate::theme::semibold(14.0), p.warning);
                if cresp.on_hover_text("Open Chord resolver").clicked() {
                    roll.chords_open = !roll.chords_open;
                }
                ui.add_space(6.0);
            }
            // 32 px split CTA: left flex `#efc16a` (`radius: 5 0 0 5`), right 30 px `#d7ae5f` (`radius: 0 5 5 0`).
            let (cta_r, _) = ui.allocate_exact_size(egui::vec2(full_w, 32.0), egui::Sense::hover());
            let more_w = 30.0;
            let go_r = Rect::from_min_max(cta_r.min, Pos2::new((cta_r.right() - more_w).max(cta_r.left() + 40.0), cta_r.bottom()));
            let more_r = Rect::from_min_max(Pos2::new(go_r.right(), cta_r.top()), cta_r.max);
            let go_sense = if disabled { egui::Sense::hover() } else { egui::Sense::click() };
            let go_resp = ui.interact(go_r, ui.scope_id().with("ks-gen-go"), go_sense);
            go_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, "Generate [Keysounds]"));
            let more_resp = ui.interact(more_r, ui.scope_id().with("ks-gen-more"), go_sense);
            more_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, "More Generate options"));
            let more_resp = more_resp.on_hover_text("More Generate options");

            let gold = Color32::from_rgb(0xef, 0xc1, 0x6a);
            let gold_hover = Color32::from_rgb(0xf5, 0xce, 0x82);
            let gold_more = Color32::from_rgb(0xd7, 0xae, 0x5f);
            let gold_more_hover = Color32::from_rgb(0xe3, 0xbc, 0x70);

            let go_fill = if disabled { p.selected } else if go_resp.hovered() { gold_hover } else { gold };
            let more_fill = if disabled { p.selected } else if more_resp.hovered() { gold_more_hover } else { gold_more };
            let ink = if disabled { p.disabled } else { Color32::BLACK };

            ui.painter().rect_filled(go_r, egui::CornerRadius { nw: 5, ne: 0, sw: 5, se: 0 }, go_fill);
            ui.painter().text(go_r.center(), Align2::CENTER_CENTER, "Generate [Keysounds]", crate::theme::semibold(12.0), ink);
            ui.painter().rect_filled(more_r, egui::CornerRadius { nw: 0, ne: 5, sw: 0, se: 5 }, more_fill);
            ui.painter().vline(more_r.left() + 0.5, more_r.top()..=more_r.bottom(), Stroke::new(1.0, Color32::from_black_alpha(89)));
            ui.painter().text(more_r.center(), Align2::CENTER_CENTER, "▾", crate::theme::semibold(12.0), ink);

            if !disabled && go_resp.clicked() {
                generate = true;
            }
            if !disabled {
                egui::Popup::menu(&more_resp).show(|ui| {
                    ui.set_min_width(180.0);
                    if ui.button("Generate [Keysounds]").clicked() {
                        generate = true;
                        ui.close();
                    }
                    if ui.button("Bounce & Deduplicate…").clicked() {
                        roll.bounce = true;
                        ui.close();
                    }
                });
            }
        });

    if generate && !roll.generating {
        match app.spawn_keysounds_bounce(json!({ "kind": "generate_keysounds" }), false) {
            Ok(()) => {
                roll.generating = true;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
            Err(error) => crate::toasts::show(crate::toasts::Input { tone: "error", title: "Generate [Keysounds]".into(), body: error, ..Default::default() }),
        }
    }
}

/// Tauri's Synced to beatmap objects body: how many notes moved onto an object, and how many had none.
pub fn sync_text(result: &Value) -> String {
    let synced = result["syncedCount"].as_u64().unwrap_or(0);
    let unsynced = result["unsyncedCount"].as_u64().unwrap_or(0);
    format!("{synced} {} synced{}", if synced == 1 { "note" } else { "notes" }, if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() })
}

/// The chord resolver (Tauri `ChordResolverPopover`): 340 px popover, `#151517` + `1 px #2b2b30`,
/// `10 px` radius, `#1c1c1f` `8 px`-radius option cards (`#5ac8fa` border when picked), and primary CTAs.
pub fn chord_window(ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
    let Some(summary) = roll.summary.clone().filter(|s| roll.chords_open && !s.chord_conflicts.is_empty()) else {
        roll.chords_open = false;
        return;
    };
    let p = crate::theme::palette();
    let chord = summary.chord_conflicts[0].clone();
    let total = summary.chord_conflicts.len();
    let mut open = true;
    let mut asks = Vec::new();
    let frame = egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(10)
        .inner_margin(14)
        .shadow(egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(150) });
    egui::Window::new("Chord resolver")
        .id(egui::Id::unique("ks-chord-resolver"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(340.0, 0.0))
        .frame(frame)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Chord: {}", ks::format_chord_pitches(&chord.pitches))).size(13.5).family(crate::theme::semi_family()).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::close_button(ui).clicked() {
                        open = false;
                    }
                });
            });
            ui.label(RichText::new("osu!standard plays one sample per hit circle (storyboard samples are not used so notes never go silent when storyboards are off).").size(11.5).color(p.secondary));
            for (id, label, about) in ks::CHORD_STRATEGIES {
                let picked = roll.policy == id;
                let mut radio_clicked = false;
                let card = egui::Frame::new()
                    .fill(p.chrome)
                    .stroke(Stroke::new(1.0, if picked { p.accent } else { p.border }))
                    .corner_radius(8)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            radio_clicked |= ui.radio(picked, RichText::new(label).size(12.0).family(crate::theme::semi_family()).color(p.text)).clicked();
                        });
                        ui.label(RichText::new(about).size(11.0).color(p.muted));
                    });
                if radio_clicked || card.response.interact(egui::Sense::click()).clicked() {
                    roll.policy = id;
                }
            }
            ui.horizontal(|ui| {
                if crate::chrome::secondary_button(ui, "▶ Audition", true).clicked() {
                    for pitch in &chord.pitches {
                        asks.push(Ask::Preview(*pitch, 100));
                    }
                }
                if crate::chrome::secondary_button(ui, "Apply to This", true).clicked() {
                    asks.push(Ask::Send(json!({ "kind": "resolve_chord", "trackId": chord.track_id, "timeMs": chord.time_ms, "policy": roll.policy })));
                }
                if crate::chrome::primary_button(ui, &format!("Apply All ({total})"), true).clicked() {
                    asks.push(Ask::Send(json!({ "kind": "resolve_all_chords", "policy": roll.policy })));
                    open = false;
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
