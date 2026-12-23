//! The keysound piano roll on the timeline (MAP.md W3-2, Tauri `KeysoundRollSurface`,
//! `KeysoundTrackList`, `KeysoundVelocitySurface` and `rollPaint.js`): the track list and the keys
//! in the lane column, the roll under the editor's own ruler and time axis, the velocity lane in
//! place of the volume lane. Gestures preview here and send one keysounds action on release.

use crate::keysounds::{self as ks, Note, RollAxis, SnapScene, Summary, TimeAxis};
use crate::theme::RADIUS_SMALL;
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use serde_json::{Value, json};

mod chord_check;
mod interaction;
mod live_hold;
mod paint;
mod piano_window;
mod ribbon_instrument;

pub use live_hold::HoldSource;
pub use piano_window::{PianoTab, piano_window_id, show as piano_window};
pub use ribbon_instrument::show_instrument_well;

const BAR_REACH_PX: f32 = 6.0;

/// A gesture under way: a note drag, marquee selection, note draw, or erase sweep.
#[derive(Clone, Debug)]
pub(crate) enum Drag {
    Note {
        anchor: usize,
        indices: Vec<usize>,
        resize: bool,
        copy: bool,
        x0: f32,
        y0: f32,
        moves: Vec<(usize, f64, u8)>,
        resize_payload: Option<Value>,
        last_preview_pitch: u8,
        collapse_on_click: bool,
    },
    Velocity {
        anchor: usize,
        notes: Vec<(usize, u8)>,
        y0: f32,
        delta: i32,
    },
    Marquee {
        start: Pos2,
        current: Pos2,
        additive: bool,
        prior: std::collections::BTreeSet<usize>,
    },
    Draw {
        start: f64,
        length: f64,
        pitch: u8,
        x0: f32,
        end: f64,
        dragged: bool,
    },
    Erase {
        indices: Vec<usize>,
        last: (f64, f64),
        right_button: bool,
        start_pos: Pos2,
    },
}

/// Keysounds mode's state between frames: the summary, the selected note, the roll's scroll and
/// row height, its toggles and the gesture under way.
pub struct Roll {
    pub summary: Option<std::sync::Arc<Summary>>,
    pub selected: Option<usize>,
    pub selected_notes: std::collections::BTreeSet<usize>,
    pub clipboard: Vec<crate::keysound_keys::ClipboardNote>,
    pub ghosts: bool,
    pub object_lines: bool,
    pub scale_root: u8,
    pub scale: &'static str,
    pub custom_scale_mask: Option<u16>,
    pub fold: bool,
    pub tool: crate::tools::KeysoundTool,
    pub piano_tab: PianoTab,
    pub(crate) piano_mouse_pitch: Option<u8>,
    pub(crate) sidebar_mouse_pitch: Option<u8>,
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
    /// A direct Generate [Keysounds] / Export to Hitsounds bounce is running on a background worker thread.
    generating: bool,
    /// Title used if the active background bounce fails.
    generating_title: &'static str,
    /// Musical Typing and the keys it holds down.
    pub typing: ks::Typing,
    pub held: Vec<String>,
    pub(crate) live_holds: std::collections::BTreeMap<live_hold::HoldSource, live_hold::ActiveHold>,
    /// The chord check list popover is open.
    pub chords_open: bool,
    /// Bounce & Deduplicate… was picked (the app opens the dialog).
    pub bounce: bool,
    /// The active track's sustain pedal holds, `(start ms, end ms)`, from the last answer.
    sustain: Vec<(f64, f64)>,
    /// The active track's 'Use sustain pedal' switch is off (the band is drawn faint).
    sustain_off: bool,
    /// The chord check's findings for the chord resolver (report only).
    checks: chord_check::Checks,
    /// A pitch a check row jumped to: the next frame scrolls its row into view.
    reveal: Option<u8>,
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
        Roll {
            summary: None,
            selected: None,
            selected_notes: Default::default(),
            clipboard: Vec::new(),
            ghosts: true,
            object_lines: true,
            scale_root: 0,
            scale: "chromatic",
            custom_scale_mask: None,
            fold: false,
            tool: crate::tools::KeysoundTool::Select,
            piano_tab: PianoTab::Play,
            piano_mouse_pitch: None,
            sidebar_mouse_pitch: None,
            scroll_y: None,
            row_height: 14.0,
            drag: None,
            velocity: None,
            vel_paint: None,
            ramp: None,
            vel_handles: Default::default(),
            last_track_id: None,
            scanning: false,
            loading_vst3: false,
            generating: false,
            generating_title: "Export to Hitsounds",
            typing: ks::Typing::default(),
            held: Vec::new(),
            live_holds: Default::default(),
            chords_open: false,
            bounce: false,
            sustain: Vec::new(),
            sustain_off: false,
            checks: Default::default(),
            reveal: None,
        }
    }
}

/// What the roll asks for; `run` does it with the application.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Send(Value),
    Add { start: f64, length: f64, pitch: u8 },
    Moved { payload: Value, from_pitch: u8, velocity: u8 },
    MovedMany { track_id: u64, moves: Vec<(usize, f64, u8)> },
    CopyMany { track_id: u64, notes: Vec<Value>, select: Vec<(f64, u8)> },
    SplitAt { track_id: u64, note_indices: Vec<usize>, cut_ms: f64, repeated_step_ms: Option<f64> },
    AdjustVelocities { track_id: u64, note_indices: Vec<usize>, delta: i32 },
    Delete(Vec<usize>),
    Preview(u8, u8),
    SidebarPress(u8),
    SidebarRelease,
    SelectPitch { pitch: u8, additive: bool },
    SelectLaterPitch { pitch: u8, from_ms: f64, additive: bool },
    SelectTrack(u64),
    AddTrack,
    ImportMidi,
    TrackColor { track_id: u64, label: String, current: Option<String>, at: Pos2 },
    ToolPicker(Pos2),
}

impl Roll {
    /// Polls background Keysounds VST3 scan/load and Generate jobs unconditionally so folding the
    /// Inspector or leaving Keysounds mode cannot strand results or collide with `KeyBounce`.
    pub fn poll_background(&mut self, ctx: &egui::Context, app: &mut Application) {
        if self.scanning
            && let Some(result) = app.poll_vst3_scan()
        {
            self.scanning = false;
            if let Err(error) = result {
                app.set_error(Some(format!("Scan VST3: {error}")));
            }
            self.refresh(app);
        }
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
        ribbon_instrument::poll_free_soundfont(ctx, app, self);
        if self.generating {
            if let Some(outcome) = app.take_keysounds_bounce_result() {
                self.generating = false;
                match outcome {
                    Ok(answer) => {
                        if answer["exportedHitsounds"].is_object() {
                            crate::bounce::tell_exported_hitsounds(app, &answer["exportedHitsounds"]);
                        } else {
                            crate::bounce::tell_generated(app, &answer["generated"]);
                        }
                        self.take_answer(answer);
                    }
                    Err(error) => {
                        crate::toasts::show(crate::toasts::Input { tone: "error", title: self.generating_title.into(), body: error, ..Default::default() })
                    }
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

    #[cfg(test)]
    pub fn has_background_bounce(&self) -> bool {
        self.generating
    }

    pub fn track_id(&self) -> Option<u64> {
        self.summary.as_ref().and_then(|s| s.active_track_id)
    }

    pub(crate) fn row_height(&self) -> f32 {
        self.row_height
    }

    pub fn selected_note_indices(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self.selected_notes.iter().copied().collect();
        if let Some(i) = self.selected
            && !out.contains(&i)
        {
            out.push(i);
        }
        out.sort_unstable();
        out
    }

    pub fn selected_note_color(&self) -> Option<Option<String>> {
        let indices = self.selected_note_indices();
        if indices.is_empty() {
            return None;
        }
        let notes = self.notes();
        let mut iter = indices.iter().filter_map(|&i| notes.iter().find(|n| n.index == i)).map(|n| n.color.clone());
        let first = iter.next()?;
        Some(if iter.all(|c| c == first) { first } else { None })
    }

    fn notes(&self) -> &[Note] {
        self.summary.as_deref().and_then(Summary::active).map_or(&[], |t| t.notes.as_slice())
    }

    pub fn active_scale_mask(&self) -> u16 {
        self.custom_scale_mask.unwrap_or_else(|| ks::scale_pitch_mask(f64::from(self.scale_root), self.scale)) & 0x0FFF
    }

    pub fn is_chromatic_scale(&self) -> bool {
        self.active_scale_mask() == 0x0FFF
    }

    pub fn scale_display_name(&self) -> &'static str {
        if self.custom_scale_mask.is_some() { "Custom" } else { ks::SCALES.iter().find(|s| s.0 == self.scale).map_or("Chromatic", |s| s.1) }
    }

    pub fn toggle_scale_pitch_class(&mut self, pc: u8) {
        let next = self.active_scale_mask() ^ (1u16 << (pc % 12));
        if next == 0 {
            return;
        }
        if let Some((id, _, _)) = ks::SCALES.iter().find(|(id, _, _)| ks::scale_pitch_mask(f64::from(self.scale_root), id) == next) {
            self.scale = id;
            self.custom_scale_mask = None;
            if *id == "chromatic" {
                self.fold = false;
            }
        } else {
            self.custom_scale_mask = Some(next);
        }
    }

    pub fn set_scale_root_pitch_class(&mut self, pc: u8) {
        self.scale_root = pc % 12;
        if let Some(mask) = self.custom_scale_mask {
            let next = (mask | (1u16 << self.scale_root)) & 0x0FFF;
            if let Some((id, _, _)) = ks::SCALES.iter().find(|(id, _, _)| ks::scale_pitch_mask(f64::from(self.scale_root), id) == next) {
                self.scale = id;
                self.custom_scale_mask = None;
                if *id == "chromatic" {
                    self.fold = false;
                }
            } else {
                self.custom_scale_mask = Some(next);
            }
        }
    }

    pub fn pitches(&self) -> Vec<u8> {
        let base: Vec<u8> = (ks::ROLL_LOW..=ks::ROLL_HIGH).rev().collect();
        if !self.fold || self.is_chromatic_scale() {
            return base;
        }
        let mask = self.active_scale_mask();
        base.into_iter().filter(|p| (mask >> (p % 12)) & 1 == 1).collect()
    }

    /// Takes an action's answer: the new summary, or the error on the status line.
    fn take(&mut self, answer: Result<Value, String>) -> bool {
        let sustain = answer.as_ref().map(sustain_spans_of).unwrap_or_default();
        let answer = answer.and_then(|value| serde_json::from_value::<Summary>(value).map_err(|e| format!("Keysounds: {e}")));
        match answer {
            Ok(summary) => {
                self.sustain = sustain;
                self.sync_after_summary(&summary);
                self.summary = Some(summary.into());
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
        self.take(Ok(answer));
    }

    /// Reads the summary again (entering the mode, another map).
    pub fn refresh(&mut self, app: &mut Application) {
        let answer = app.keysounds_action(&json!({ "kind": "view" }));
        self.take(answer);
        self.sustain_off = self.track_id().and_then(|id| app.keysound_sustain_pedal(id)) == Some(false);
    }

    pub fn send(&mut self, app: &mut Application, payload: Value) -> bool {
        let answer = app.keysounds_action(&payload);
        self.take(answer)
    }

    pub fn preview(&mut self, app: &mut Application, pitch: u8, velocity: u8) {
        let _ = ks::act(app, json!({ "kind": "preview_note", "trackId": self.track_id(), "pitch": pitch, "velocity": velocity, "durationMs": 200 }));
    }

    pub fn is_pitch_held(&self, pitch: u8) -> bool {
        live_hold::is_pitch_held(&self.live_holds, pitch)
    }

    pub fn active_tap_notes(&self, live_pos_ms: f64) -> Vec<(f64, f64, u8, u8)> {
        live_hold::active_tap_notes(&self.live_holds, self.track_id(), live_pos_ms)
    }

    fn take_tap_commits(&mut self, commits: Vec<(Result<Value, String>, live_hold::CommitNote)>) {
        for (answer, (tid, start_ms, pitch)) in commits {
            if self.take(answer) && Some(tid) == self.track_id() {
                let found = ks::find_note_index(self.notes(), start_ms, pitch);
                self.set_single_selection(found);
            }
        }
    }

    pub fn press_live_note(&mut self, app: &mut Application, source: HoldSource, pitch: u8, velocity: u8) {
        let Some(track_id) = self.track_id() else { return };
        live_hold::press(app, &mut self.live_holds, source, track_id, pitch, velocity);
    }

    pub fn release_live_source(&mut self, app: &mut Application, source: HoldSource) {
        if let Some(commit) = live_hold::release_source(app, &mut self.live_holds, source) {
            self.take_tap_commits(vec![commit]);
        }
    }

    pub fn release_typing_holds(&mut self, app: &mut Application) {
        let commits = live_hold::release_matching(app, &mut self.live_holds, |s, _| matches!(s, HoldSource::Typing(_)));
        self.take_tap_commits(commits);
        self.held.clear();
    }

    pub fn toggle_typing(&mut self, app: &mut Application) {
        self.typing.enabled = !self.typing.enabled;
        if !self.typing.enabled {
            self.release_typing_holds(app);
            if let Some(pitch) = self.piano_mouse_pitch.take() {
                self.release_live_source(app, HoldSource::PianoWindow(pitch));
            }
        }
    }

    pub fn sync_live_taps_guard(&mut self, app: &mut Application, keys_mode: bool, focused: bool) {
        let (clear_ui, commits) = live_hold::sync_guard(app, &mut self.live_holds, keys_mode, focused);
        if clear_ui {
            self.held.clear();
            self.piano_mouse_pitch = None;
            self.sidebar_mouse_pitch = None;
        }
        self.take_tap_commits(commits);
    }

    pub fn zoom_rows(&mut self, delta: f32) {
        self.row_height = (self.row_height + delta).clamp(ks::ROLL_ROW_MIN, ks::ROLL_ROW_MAX);
    }

    pub fn spawn_hitsound_export(&mut self, ui: &egui::Ui, app: &mut Application) {
        if self.generating {
            return;
        }
        match app.spawn_keysounds_bounce(json!({ "kind": "export_keysounds_to_hitsounds" }), false) {
            Ok(()) => {
                self.generating = true;
                self.generating_title = "Export to Hitsounds";
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
            Err(error) => crate::toasts::show(crate::toasts::Input { tone: "error", title: "Export to Hitsounds".into(), body: error, ..Default::default() }),
        }
    }

    pub fn spawn_generate_diff(&mut self, ui: &egui::Ui, app: &mut Application) {
        if self.generating {
            return;
        }
        match app.spawn_keysounds_bounce(json!({ "kind": "generate_keysounds" }), false) {
            Ok(()) => {
                self.generating = true;
                self.generating_title = "Generate [Keysounds]";
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
            Err(error) => crate::toasts::show(crate::toasts::Input { tone: "error", title: "Generate [Keysounds]".into(), body: error, ..Default::default() }),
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
                        Some("sync_to_objects") => {
                            self.summary.as_ref().and_then(|s| s.sync_result.as_ref()).map(|r| ("Synced to beatmap objects", sync_text(r)))
                        }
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
                    if app.preferences().audition {
                        self.preview(app, pitch, 100);
                    }
                }
            }
            Ask::Moved { payload, from_pitch, velocity } => {
                if self.send(app, payload.clone()) && payload["kind"] == "move_note" {
                    let pitch = payload["pitch"].as_u64().unwrap_or(0) as u8;
                    let found = ks::find_note_index(self.notes(), payload["startMs"].as_f64().unwrap_or(0.0), pitch);
                    self.set_single_selection(found);
                    if pitch != from_pitch && app.preferences().audition {
                        self.preview(app, pitch, velocity);
                    }
                }
            }
            Ask::MovedMany { track_id, moves } => {
                let targets: Vec<(f64, u8)> = moves.iter().map(|&(_, s, p)| (s, p)).collect();
                let moves_json: Vec<Value> =
                    moves.into_iter().map(|(idx, start, pitch)| json!({ "noteIndex": idx, "startMs": start, "pitch": pitch })).collect();
                if self.send(app, json!({ "kind": "move_notes", "trackId": track_id, "moves": moves_json })) {
                    self.clear_selection();
                    let notes = self.summary.as_deref().and_then(Summary::active).map_or(&[][..], |track| track.notes.as_slice());
                    let mut used = std::collections::BTreeSet::new();
                    for (start_ms, pitch) in targets {
                        if let Some(note) = notes.iter().find(|n| !used.contains(&n.index) && n.pitch == pitch && (n.start_ms - start_ms).abs() < 1.0) {
                            used.insert(note.index);
                            self.selected_notes.insert(note.index);
                        }
                    }
                    self.selected = self.selected_notes.iter().next().copied();
                }
            }
            Ask::CopyMany { track_id, notes, select } => {
                if self.send(app, json!({ "kind": "add_notes", "trackId": track_id, "notes": notes })) {
                    crate::keysound_keys::select_matching_notes(self, &select);
                    if app.preferences().audition
                        && let Some(((_, pitch), vel)) = select.first().zip(self.notes().iter().find(|n| self.is_selected(n.index)).map(|n| n.velocity))
                    {
                        self.preview(app, *pitch, vel);
                    }
                }
            }
            Ask::SplitAt { track_id, note_indices, cut_ms, repeated_step_ms } => {
                let before_selected: std::collections::BTreeSet<usize> = self.selected_note_indices().into_iter().collect();
                let mut select_pairs: Vec<(f64, u8)> =
                    self.notes().iter().filter(|n| before_selected.contains(&n.index)).map(|n| (n.start_ms, n.pitch)).collect();
                let payload = if let Some(step) = repeated_step_ms {
                    for idx in &note_indices {
                        if let Some(n) = self.notes().iter().find(|n| n.index == *idx) {
                            for c in ks::repeated_split_cuts(n.start_ms, n.end_ms, step) {
                                if before_selected.contains(idx) {
                                    select_pairs.push((c, n.pitch));
                                }
                            }
                        }
                    }
                    json!({ "kind": "split_notes", "trackId": track_id, "noteIndices": note_indices, "repeatedStepMs": step })
                } else {
                    for idx in &note_indices {
                        if before_selected.contains(idx)
                            && let Some(n) = self.notes().iter().find(|n| n.index == *idx)
                            && cut_ms > n.start_ms + ks::NOTE_FLOOR_MS - 1e-6
                            && cut_ms < n.end_ms - ks::NOTE_FLOOR_MS + 1e-6
                        {
                            select_pairs.push((cut_ms, n.pitch));
                        }
                    }
                    json!({ "kind": "split_notes", "trackId": track_id, "noteIndices": note_indices, "splitMs": cut_ms })
                };
                if self.send(app, payload) && !before_selected.is_empty() {
                    crate::keysound_keys::select_matching_notes(self, &select_pairs);
                }
            }
            Ask::AdjustVelocities { track_id, note_indices, delta } => {
                let selected_pairs: Vec<(f64, u8)> = self.notes().iter().filter(|n| note_indices.contains(&n.index)).map(|n| (n.start_ms, n.pitch)).collect();
                if self.send(app, json!({ "kind": "adjust_velocities", "trackId": track_id, "noteIndices": note_indices, "delta": delta })) {
                    crate::keysound_keys::select_matching_notes(self, &selected_pairs);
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
            Ask::SidebarPress(pitch) => {
                if let Some(prev) = self.sidebar_mouse_pitch.take()
                    && prev != pitch
                {
                    self.release_live_source(app, HoldSource::SidebarKey(prev));
                }
                self.sidebar_mouse_pitch = Some(pitch);
                self.press_live_note(app, HoldSource::SidebarKey(pitch), pitch, self.typing.velocity);
            }
            Ask::SidebarRelease => {
                if let Some(prev) = self.sidebar_mouse_pitch.take() {
                    self.release_live_source(app, HoldSource::SidebarKey(prev));
                }
            }
            Ask::SelectPitch { pitch, additive } => {
                let matching: Vec<(usize, u8)> = self.notes().iter().filter(|n| n.pitch == pitch).map(|n| (n.index, n.velocity)).collect();
                if !additive {
                    self.clear_selection();
                    for &(idx, _) in &matching {
                        self.selected_notes.insert(idx);
                    }
                    self.selected = self.selected_notes.iter().next().copied();
                } else {
                    let all_already = !matching.is_empty() && matching.iter().all(|(idx, _)| self.is_selected(*idx));
                    for &(idx, _) in &matching {
                        if all_already {
                            self.selected_notes.remove(&idx);
                            if self.selected == Some(idx) {
                                self.selected = None;
                            }
                        } else {
                            self.selected_notes.insert(idx);
                        }
                    }
                    self.selected = self.selected.or_else(|| self.selected_notes.iter().next().copied());
                }
                if app.preferences().audition
                    && let Some(&(_, vel)) = matching.first()
                {
                    self.preview(app, pitch, vel);
                }
            }
            Ask::SelectLaterPitch { pitch, from_ms, additive } => {
                let matching: Vec<(usize, u8)> =
                    self.notes().iter().filter(|n| n.pitch == pitch && n.start_ms >= from_ms - 0.5).map(|n| (n.index, n.velocity)).collect();
                if !additive {
                    self.clear_selection();
                }
                for &(idx, _) in &matching {
                    self.selected_notes.insert(idx);
                }
                self.selected = self.selected_notes.iter().next().copied();
                if app.preferences().audition
                    && let Some(&(_, vel)) = matching.first()
                {
                    self.preview(app, pitch, vel);
                }
            }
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
                if let Some(paths) = rfd::FileDialog::new().set_title("Import MIDI").add_filter("MIDI", &["mid", "midi"]).pick_files() {
                    for path in paths {
                        self.send(app, json!({ "kind": "import_midi", "path": path.to_string_lossy() }));
                    }
                }
            }
            Ask::TrackColor { .. } | Ask::ToolPicker(_) => {}
        }
    }
}

/// The frame the timeline gives the roll: where its parts are and the time axis.
pub struct Frame<'a> {
    pub side: Rect,
    pub area: Rect,
    pub lower: Rect,
    pub start_ms: f64,
    pub ms_per_px: f64,
    pub marks: &'a [crate::grid::Mark],
    pub objects: &'a [f64],
    pub snap: &'a SnapScene,
    pub playhead_ms: f64,
    pub playing: bool,
    pub reduced_motion: bool,
    pub draw_key: Option<&'a str>,
    pub roll_tool: crate::tools::KeysoundTool,
    pub audition: bool,
}

/// Draws the track list, the keys, the roll and the velocity lane, and turns the pointer into asks.
pub fn show(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, hovered: bool) -> Vec<Ask> {
    let mut asks = Vec::new();
    let view = TimeAxis { start: frame.start_ms, zoom: 1.0 / frame.ms_per_px };
    let pitches = roll.pitches();
    let area = frame.area;
    if let Some(row) = roll.reveal.take().and_then(|pitch| pitches.iter().position(|p| *p == pitch)) {
        roll.scroll_y = Some((row as f32 * roll.row_height - area.height() / 2.0).max(0.0));
    }
    // First sight: the octave around middle C in the middle.
    let scroll = *roll.scroll_y.get_or_insert_with(|| {
        let middle = pitches.iter().position(|p| *p <= 66).unwrap_or(0) as f32;
        (middle * roll.row_height - area.height() / 2.0).max(0.0)
    });
    let mut axis = RollAxis {
        top: f64::from(area.top()),
        height: f64::from(area.height()),
        row_height: f64::from(roll.row_height),
        scroll_y: f64::from(scroll),
        pitches: pitches.clone(),
    };
    let max = ks::max_scroll_y(&axis) as f32;
    roll.scroll_y = Some(scroll.min(max));
    axis.scroll_y = f64::from(scroll.min(max));

    let snapshot = roll.summary.clone();
    let (track, notes) = paint::active_notes(snapshot.as_deref());
    let landing = interaction::handle_input(ui, roll, frame, view, &axis, &pitches, max, notes, hovered, &mut asks);
    let painter = ui.painter_at(area.union(frame.side));
    paint::paint_roll(ui, &painter, roll, frame, view, &axis, &pitches, notes, track, landing, hovered);

    crate::roll_tracks::show_side(ui, roll, frame, &axis, &mut asks);
    if frame.lower.height() > 0.0 {
        velocity_lane(ui, roll, frame, notes, hovered, &mut asks);
    }
    asks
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
    let (pos, pressed, released, right_down, any_down, m) = ui.input(|i| {
        (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.secondary_pressed(), i.pointer.any_down(), i.modifiers)
    });
    // The wheel bends a ramp while it is drawn (Shift may turn it sideways).
    if let Some(ramp) = roll.ramp.as_mut() {
        let turn = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MouseWheel { delta, .. } => Some(if delta.y != 0.0 { -delta.y } else { -delta.x }),
                _ => None,
            })
        });
        if let Some(turn) = turn {
            ramp.curve = ks::ramp_bend(ramp.curve, f64::from(turn));
        }
    }
    let draw_tool = frame.roll_tool == crate::tools::KeysoundTool::Draw;
    let vh_suppressed = m.shift || draw_tool;
    if right_down && (roll.ramp.is_some() || roll.velocity.is_some() || roll.vel_paint.is_some()) {
        (roll.ramp, roll.velocity, roll.vel_paint) = (None, None, None);
    } else if let Some(q) = pos {
        let velocity = ks::velocity_at_y(f64::from(q.y - lane.top()), f64::from(lane.height()));
        let ms = (frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px).max(0.0);
        let ctrl = m.ctrl || m.command;
        let vh_owned = roll.ramp.is_none()
            && roll.velocity.is_none()
            && roll.vel_paint.is_none()
            && roll.vel_handles.owns_pointer(lane, &vbars, x_of, q, m, vh_suppressed, pressed, BAR_REACH_PX);
        let over_handle = !egui::Popup::is_any_open(ui.ctx())
            && ui.ctx().layer_id_at(q).is_none_or(|l| l.order == egui::Order::Background)
            && roll.vel_handles.contains_handle(q);
        let (ramp_hover, bar_hover) = (hovered || (vh_suppressed && over_handle), hovered || (ctrl && over_handle));
        if ramp_hover && pressed && lane.contains(q) && m.shift && roll.ramp.is_none() && !roll.vel_handles.is_active() {
            let curve = ks::ramp_curve(m.alt, m.ctrl, 0.0);
            roll.ramp = Some(Ramp { start_ms: ms, end_ms: ms, start_vel: velocity, end_vel: velocity, curve, keys: curve });
        } else if let Some(ramp) = roll.ramp.as_mut() {
            (ramp.curve, ramp.keys) = ks::ramp_move(ramp.curve, ramp.keys, m.alt, m.ctrl);
            (ramp.end_ms, ramp.end_vel) = (ms, velocity);
        } else if ramp_hover && !vh_owned && pressed && lane.contains(q) && (draw_tool || m.alt) && !ctrl && roll.velocity.is_none() && roll.vel_paint.is_none()
        {
            roll.vel_paint = Some(crate::keysound_keys::VelPaint::start(notes, ms, velocity, f64::from(BAR_REACH_PX) * frame.ms_per_px));
        } else if let Some(paint) = roll.vel_paint.as_mut() {
            paint.apply(notes, ms, velocity, (3.5 * frame.ms_per_px).max(5.0));
        } else if bar_hover && !vh_owned && pressed && lane.contains(q) && roll.velocity.is_none() {
            let (reach, at) = (f64::from(BAR_REACH_PX) * frame.ms_per_px, frame.start_ms + f64::from(q.x - lane.left()) * frame.ms_per_px);
            if let Some(note) =
                notes.iter().filter(|n| (n.start_ms - at).abs() <= reach).min_by(|a, b| (a.start_ms - at).abs().total_cmp(&(b.start_ms - at).abs()))
            {
                if ctrl {
                    roll.toggle_selection(note.index);
                } else {
                    roll.set_single_selection(Some(note.index));
                    roll.velocity = Some((note.index, velocity));
                }
            }
        } else if let Some((index, _)) = roll.velocity {
            roll.velocity = Some((index, velocity));
        }
        if (released || !any_down)
            && let Some(ramp) = roll.ramp.take()
            && ramp.end_ms != ramp.start_ms
            && let Some(track) = roll.track_id()
        {
            asks.push(Ask::Send(json!({ "kind": "velocity_ramp", "trackId": track, "startMs": ramp.start_ms.round(), "endMs": ramp.end_ms.round(), "startVelocity": ramp.start_vel, "endVelocity": ramp.end_vel, "curve": ramp.curve.clamp(-4.0, 4.0) })));
        }
        if (released || !any_down)
            && let Some(paint) = roll.vel_paint.take()
            && let Some(track) = roll.track_id()
        {
            let pairs = paint.finish_pairs(notes);
            if !pairs.is_empty() {
                asks.push(Ask::Send(json!({ "kind": "set_velocities", "trackId": track, "updates": pairs })));
            }
        }
        if (released || !any_down)
            && let Some((index, velocity)) = roll.velocity.take()
            && let Some(track) = roll.track_id()
            && notes.iter().any(|n| n.index == index && n.velocity != velocity)
        {
            asks.push(Ask::Send(json!({ "kind": "set_velocity", "trackId": track, "noteIndex": index, "velocity": velocity })));
        }
    } else if !any_down {
        (roll.ramp, roll.velocity, roll.vel_paint) = (None, None, None);
    }
    crate::volume_handles::paint_ghosts(&painter, &roll.vel_handles, lane, false, x_of, y_of);
    let track_audible = roll.track_id().is_none_or(|tid| ks::is_track_audible(roll.summary.as_deref(), tid));
    let track_color = roll.summary.as_deref().and_then(Summary::active).and_then(|t| t.color.as_deref());
    for note in notes {
        let x = x_of(note.start_ms).round();
        if x < lane.left() || x > lane.right() {
            continue;
        }
        let velocity = roll
            .ramp
            .and_then(|r| r.velocity_at(note.start_ms))
            .or_else(|| roll.vel_paint.as_ref().and_then(|p| p.preview(note.index)))
            .or_else(|| roll.vel_handles.preview_value(note.index, dawsu_editor::volume_transform::ValueBounds::KEYSOUNDS).map(|v| v.clamp(1, 127) as u8))
            .unwrap_or_else(|| roll.velocity.filter(|v| v.0 == note.index).map_or(note.velocity, |v| v.1));
        let bar = ((lane.height() - 2.0) * f32::from(velocity) / 127.0).round().max(1.0);
        let (state, selected) = (if !track_audible { 0 } else { paint::note_state(note) }, roll.is_selected(note.index));
        let (tone, _) = crate::event_color::resolve_keysound_fill(state, velocity, track_color, note.color.as_deref());
        let b = Rect::from_min_size(Pos2::new(x, lane.bottom() - bar), egui::vec2(if state == 1 || selected { 5.0 } else { 3.0 }, bar));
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
        let points: Vec<Pos2> = (0..=24)
            .map(|i| {
                let ms = ramp.start_ms + (ramp.end_ms - ramp.start_ms) * f64::from(i) / 24.0;
                Pos2::new(x_of(ms), y_of(f32::from(ramp.velocity_at(ms).unwrap_or(ramp.start_vel))))
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.5, Color32::from_rgb(0xef, 0xc1, 0x6a))));
    }
    for b in &mut vbars {
        b.selected = roll.is_selected(b.id);
    }
    crate::volume_handles::show_keysounds_velocity_overlay(ui, &painter, lane, notes, &vbars, BAR_REACH_PX, vh_suppressed, roll, x_of, y_of, asks);
}

/// The Inspector in Keysounds mode (Tauri `InspectorKeysounds`): the active track, its instrument
/// slot (the piano button opens the list, the Edit icon the VST3's window), the note tools, and the
/// scale. Uses `inspector::collapsing` + `field_row` + `static_grip` so it matches `Selection`/`Lane`.
/// The chord alert banner and Generate CTA live in [`inspector_footer`], pinned at the Inspector's bottom.
pub fn inspector(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, snap_on: bool) {
    let p = &crate::theme::palette();
    let Some(summary) = roll.summary.clone() else { return };
    let track = summary.active();
    let mut asks = Vec::new();
    let top = ui.cursor().top();
    crate::inspector::collapsing(ui, "Keysounds", true, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        crate::inspector::field_row(ui, "Track", 30.0, |ui| {
            if summary.tracks.is_empty() {
                if crate::inspector::button(ui, true, "New track").clicked() {
                    asks.push(Ask::AddTrack);
                }
            } else {
                let shown = summary
                    .tracks
                    .iter()
                    .position(|t| Some(t.id) == summary.active_track_id)
                    .map_or_else(String::new, |i| format!("{} · {}", i + 1, summary.tracks[i].name));
                let w = ui.available_width().clamp(64.0, 128.0);
                egui::ComboBox::from_id_salt("ks-track").selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                    for (i, t) in summary.tracks.iter().enumerate() {
                        if ui.selectable_label(Some(t.id) == summary.active_track_id, format!("{} · {}", i + 1, t.name)).clicked() {
                            asks.push(Ask::SelectTrack(t.id));
                        }
                    }
                });
            }
        });
        if let Some(t) = track {
            crate::inspector::summary(ui, RichText::new(ks::track_caption(Some(t))).size(11.5).color(p.muted));
        }

        ui.add_space(4.0);
        crate::inspector::summary(ui, RichText::new("Track").size(11.0).color(p.muted));
        let choices_len = ribbon_instrument::instrument_choices(&summary).len();
        egui::Frame::new()
            .fill(p.inspector_card_bg())
            .stroke(Stroke::new(1.0, p.inspector_card_border()))
            .corner_radius(RADIUS_SMALL)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(RichText::new("Instrument").size(11.0).color(p.secondary));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let loaded = track.is_some_and(|t| t.has_vst3);
                    let name = ribbon_instrument::clean_instrument_name(track);
                    let pick_w = (ui.available_width() - 32.0).max(72.0);
                    let menu = ui
                        .add_enabled_ui(track.is_some(), |ui| {
                            let (pr, resp) = ui.allocate_exact_size(egui::vec2(pick_w, 26.0), egui::Sense::click());
                            let fill = if track.is_none() {
                                p.control.gamma_multiply(0.55)
                            } else if resp.hovered() {
                                p.hover
                            } else {
                                p.control
                            };
                            ui.painter().rect(pr, RADIUS_SMALL, fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                            let ink = if track.is_some() { p.text } else { p.disabled };
                            if let Some(icon) = crate::chrome::icon(ui.ctx(), "Piano") {
                                ui.painter().image(
                                    icon.id(),
                                    Rect::from_center_size(Pos2::new(pr.left() + 13.0, pr.center().y), egui::vec2(15.0, 15.0)),
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    ink,
                                );
                            }
                            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(11.5), ink);
                            job.wrap = egui::text::TextWrapping::truncate_at_width((pr.width() - 36.0).max(20.0));
                            let g = ui.fonts_mut(|f| f.layout_job(job));
                            ui.painter().galley(Pos2::new(pr.left() + 24.0, pr.center().y - g.size().y / 2.0), g, ink);
                            ui.painter().text(Pos2::new(pr.right() - 8.0, pr.center().y), Align2::RIGHT_CENTER, "▾", FontId::proportional(10.0), p.muted);
                            resp
                        })
                        .inner
                        .on_hover_text(format!("Track instrument: {name}"));
                    egui::Popup::menu(&menu).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        crate::theme::menu(ui);
                        ribbon_instrument::show_instrument_picker_menu(ui, app, roll, &summary, track, "track-instruments", &mut asks);
                    });
                    let edit_resp = ui
                        .add_enabled_ui(loaded, |ui| {
                            let (er, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                            let fill = if !loaded {
                                p.control.gamma_multiply(0.55)
                            } else if resp.hovered() {
                                p.hover
                            } else {
                                p.control
                            };
                            ui.painter().rect(er, RADIUS_SMALL, fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                            if let Some(t) = crate::chrome::icon(ui.ctx(), "EditInstrument") {
                                ui.painter().image(
                                    t.id(),
                                    Rect::from_center_size(er.center(), egui::vec2(15.0, 15.0)),
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    if loaded { p.text } else { p.disabled },
                                );
                            }
                            resp
                        })
                        .inner
                        .on_hover_text(if loaded { "Open the instrument's window" } else { "Load a VST3 instrument first" });
                    if edit_resp.clicked()
                        && let Some(t) = track
                    {
                        asks.push(Ask::Send(json!({ "kind": "open_editor", "trackId": t.id })));
                    }
                });
            });
        if let Some(t) = track.filter(|t| t.is_soundfont && t.soundfont_presets.len() > 1) {
            crate::inspector::field_row(ui, "Preset", 30.0, |ui| {
                let shown = t.soundfont_presets.get(t.soundfont_preset).cloned().unwrap_or_default();
                let w = ui.available_width().clamp(64.0, 128.0);
                egui::ComboBox::from_id_salt("ks-sf-preset").selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                    let query =
                        if t.soundfont_presets.len() > 6 { crate::list_filter::chip(ui, "ks-sf-preset-filter", "Type to filter…") } else { String::new() };
                    let matches = crate::list_filter::filter_indices(&t.soundfont_presets, &query, Clone::clone);
                    if matches.is_empty() {
                        crate::list_filter::empty_notice(ui, &query);
                    }
                    for i in matches {
                        let preset = &t.soundfont_presets[i];
                        if ui.selectable_label(i == t.soundfont_preset, preset).clicked() && i != t.soundfont_preset {
                            asks.push(Ask::Send(json!({ "kind": "set_soundfont_preset", "trackId": t.id, "presetIndex": i })));
                        }
                    }
                });
            });
        }
        // Imported sustain pedal: on by default; off lets every note stop at its own end.
        roll.sustain_off = track.and_then(|t| app.keysound_sustain_pedal(t.id)) == Some(false);
        if let Some(t) = track.filter(|_| !roll.sustain.is_empty()) {
            let mut on = !roll.sustain_off;
            if ui.checkbox(&mut on, "Use sustain pedal").on_hover_text("Off: each note stops at its own end in playback and the bounce").changed() {
                // Refresh the summary so the unsaved dot and Edit > Undo update at once.
                match app.set_keysound_sustain_pedal(t.id, on) {
                    Ok(()) => roll.refresh(app),
                    Err(error) => app.set_error(Some(format!("Sustain pedal: {error}"))),
                }
            }
        }
        let delete = RichText::new("Delete track").size(12.0).color(p.error);
        let delete = egui::Button::new(delete).fill(p.control).corner_radius(RADIUS_SMALL).min_size(egui::vec2(0.0, 26.0));
        if let Some(t) = track
            && ui.add(delete).clicked()
        {
            asks.push(Ask::Send(json!({ "kind": "delete_track", "trackId": t.id })));
        }
        let (status, tone) = ks::keysounds_status(&summary, track, choices_len);
        if !status.is_empty() {
            crate::inspector::summary(
                ui,
                RichText::new(status).size(11.5).color(match tone {
                    "ready" => p.accent_text(),
                    "warning" => p.warning,
                    _ => p.secondary,
                }),
            );
        }

        ui.add_space(4.0);
        crate::inspector::summary(ui, RichText::new("Notes").size(11.0).color(p.muted));
        let notes = track.map_or(0, |t| t.notes.len());
        let id = track.map(|t| t.id);
        ui.horizontal_wrapped(|ui| {
            let mut tool = |ui: &mut egui::Ui, enabled: bool, label: &str, hint: &str, payload: Value| {
                if crate::inspector::button(ui, enabled, label).on_hover_text(hint).clicked() {
                    asks.push(Ask::Send(payload));
                }
            };
            tool(
                ui,
                notes > 0 && snap_on,
                "Snap to grid",
                if snap_on { "Snap every note start to the editor's snap" } else { "Turn Snap on to snap notes to the grid" },
                json!({ "kind": "snap_notes_to_grid", "trackId": id }),
            );
            tool(ui, notes > 0, "Trim overlaps", "Trim each note where the next one starts", json!({ "kind": "trim_overlaps", "trackId": id }));
            tool(
                ui,
                notes >= 2,
                "Strum",
                "Strum simultaneous chord notes (+20 ms per voice)",
                json!({ "kind": "strum_notes", "trackId": id, "spreadMs": 20, "direction": "up", "chordToleranceMs": 15 }),
            );
            tool(
                ui,
                notes > 0,
                "Humanize",
                "Subtly humanize timing (±10 ms) and velocity (±12)",
                json!({ "kind": "humanise_notes", "trackId": id, "timingMs": 10, "velocityRange": 12 }),
            );
            tool(
                ui,
                notes > 0,
                "Sync to objects",
                "Move each note onto the nearest hit object (50 ms at most)",
                json!({ "kind": "sync_to_objects", "trackId": id, "maxShiftMs": 50 }),
            );
        });
        egui::Frame::new()
            .fill(p.inspector_card_bg())
            .stroke(Stroke::new(1.0, p.inspector_card_border()))
            .corner_radius(RADIUS_SMALL)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(RichText::new("Transpose").size(11.0).color(p.secondary));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let btn_w = ((ui.available_width() - 12.0) / 4.0).max(26.0);
                    for (label, semitones) in [("−12", -12), ("−1", -1), ("+1", 1), ("+12", 12)] {
                        if ui
                            .add_enabled(
                                notes > 0,
                                egui::Button::new(RichText::new(label).size(11.0))
                                    .fill(p.control)
                                    .corner_radius(RADIUS_SMALL)
                                    .min_size(egui::vec2(btn_w, 24.0)),
                            )
                            .clicked()
                        {
                            asks.push(Ask::Send(json!({ "kind": "transpose_notes", "trackId": id, "semitones": semitones })));
                        }
                    }
                });
            });
        if let Some(sync) = &summary.sync_result {
            let synced = sync["syncedCount"].as_u64().unwrap_or(0);
            let unsynced = sync["unsyncedCount"].as_u64().unwrap_or(0);
            let tail = if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() };
            crate::inspector::summary(
                ui,
                RichText::new(format!("Synced to beatmap objects: {synced} {}{tail}", if synced == 1 { "note" } else { "notes" }))
                    .size(11.5)
                    .color(p.accent_text()),
            );
        }

        ui.add_space(4.0);
        crate::inspector::summary(ui, RichText::new("Scale").size(11.0).color(p.muted));
        crate::inspector::field_row(ui, "Root", 30.0, |ui| {
            egui::ComboBox::from_id_salt("ks-root").selected_text(ks::NAMES[usize::from(roll.scale_root % 12)]).width(68.0).show_ui(ui, |ui| {
                for (root, name) in ks::NAMES.iter().enumerate() {
                    if ui.selectable_label(usize::from(roll.scale_root) == root, *name).clicked() {
                        roll.set_scale_root_pitch_class(root as u8);
                    }
                }
            });
        });
        crate::inspector::field_row(ui, "Scale", 30.0, |ui| {
            let label = roll.scale_display_name();
            let w = ui.available_width().clamp(64.0, 128.0);
            egui::ComboBox::from_id_salt("ks-scale").selected_text(label).width(w).truncate().show_ui(ui, |ui| {
                let query = if ks::SCALES.len() > 6 { crate::list_filter::chip(ui, "ks-scale-filter", "Type to filter scales…") } else { String::new() };
                let matches = crate::list_filter::filter_indices(ks::SCALES.as_slice(), &query, |entry| entry.1.to_string());
                if matches.is_empty() {
                    crate::list_filter::empty_notice(ui, &query);
                }
                for idx in matches {
                    let &(id, name, _) = &ks::SCALES[idx];
                    if ui.selectable_label(roll.custom_scale_mask.is_none() && roll.scale == id, name).clicked() {
                        roll.scale = id;
                        roll.custom_scale_mask = None;
                        if id == "chromatic" {
                            roll.fold = false;
                        }
                    }
                }
            });
        });
        let chromatic = roll.is_chromatic_scale();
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
    let (_, disabled) = ks::generate_footer(0, any_notes, roll.generating);
    roll.checks.update(app, summary.revision);
    let checks_banner = chord_check::banner("", roll.checks.rows.len());
    let mut export_to_hitsounds = false;
    let mut generate_diff = false;

    let top_rect = ui.available_rect_before_wrap();
    ui.painter().hline(top_rect.left()..=top_rect.right(), top_rect.top() + 0.5, Stroke::new(1.0, p.border));
    egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 10 }).show(ui, |ui| {
        let full_w = ui.available_width().max(120.0);
        if !checks_banner.is_empty() {
            let (cr, cresp) = ui.allocate_exact_size(egui::vec2(full_w, 30.0), egui::Sense::click());
            let fill = Color32::from_rgba_unmultiplied(255, 214, 10, if cresp.hovered() { 28 } else { 15 });
            let border = Color32::from_rgba_unmultiplied(255, 214, 10, 115);
            ui.painter().rect(cr, RADIUS_SMALL, fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
            ui.painter().text(
                Pos2::new(cr.left() + 10.0, cr.center().y),
                Align2::LEFT_CENTER,
                format!("⚠ {checks_banner}"),
                crate::theme::semibold(12.0),
                p.warning,
            );
            ui.painter().text(Pos2::new(cr.right() - 10.0, cr.center().y), Align2::RIGHT_CENTER, "›", crate::theme::semibold(14.0), p.warning);
            if cresp.on_hover_text("Open timing & duplicate checks").clicked() {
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
        go_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, "Export to Hitsounds"));
        let more_resp = ui.interact(more_r, ui.scope_id().with("ks-gen-more"), go_sense);
        more_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, "More Export options"));
        let more_resp = more_resp.on_hover_text("More Export options");

        let gold = Color32::from_rgb(0xef, 0xc1, 0x6a);
        let gold_hover = Color32::from_rgb(0xf5, 0xce, 0x82);
        let gold_more = Color32::from_rgb(0xd7, 0xae, 0x5f);
        let gold_more_hover = Color32::from_rgb(0xe3, 0xbc, 0x70);

        let go_fill = if disabled {
            p.selected
        } else if go_resp.hovered() {
            gold_hover
        } else {
            gold
        };
        let more_fill = if disabled {
            p.selected
        } else if more_resp.hovered() {
            gold_more_hover
        } else {
            gold_more
        };
        let ink = if disabled { p.disabled } else { Color32::BLACK };

        ui.painter().rect_filled(go_r, egui::CornerRadius { nw: RADIUS_SMALL, ne: 0, sw: RADIUS_SMALL, se: 0 }, go_fill);
        ui.painter().text(go_r.center(), Align2::CENTER_CENTER, "Export to Hitsounds", crate::theme::semibold(12.0), ink);
        ui.painter().rect_filled(more_r, egui::CornerRadius { nw: 0, ne: RADIUS_SMALL, sw: 0, se: RADIUS_SMALL }, more_fill);
        ui.painter().vline(more_r.left() + 0.5, more_r.top()..=more_r.bottom(), Stroke::new(1.0, Color32::from_black_alpha(89)));
        ui.painter().text(more_r.center(), Align2::CENTER_CENTER, "▾", crate::theme::semibold(12.0), ink);

        if !disabled && go_resp.clicked() {
            export_to_hitsounds = true;
        }
        if !disabled {
            egui::Popup::menu(&more_resp).show(|ui| {
                crate::theme::menu(ui);
                ui.set_min_width(180.0);
                if ui.button("Export to Hitsounds").clicked() {
                    export_to_hitsounds = true;
                    ui.close();
                }
                if ui.button("Generate [Keysounds]").clicked() {
                    generate_diff = true;
                    ui.close();
                }
                if ui.button("Bounce & Deduplicate…").clicked() {
                    roll.bounce = true;
                    ui.close();
                }
            });
        }
    });

    if export_to_hitsounds {
        roll.spawn_hitsound_export(ui, app);
    }
    if generate_diff {
        roll.spawn_generate_diff(ui, app);
    }
}

/// Tauri's Synced to beatmap objects body: how many notes moved onto an object, and how many had none.
pub fn sync_text(result: &Value) -> String {
    let synced = result["syncedCount"].as_u64().unwrap_or(0);
    let unsynced = result["unsyncedCount"].as_u64().unwrap_or(0);
    format!(
        "{synced} {} synced{}",
        if synced == 1 { "note" } else { "notes" },
        if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() }
    )
}

/// Non-blocking timing/duplicate-pitch check list popover (polyphonic chords auto-flatten on Generate).
pub fn chord_window(ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
    if let Some(summary) = roll.summary.as_ref() {
        roll.checks.update(app, summary.revision);
    }
    if !roll.chords_open || roll.checks.rows.is_empty() {
        roll.chords_open = false;
        return;
    }
    let p = crate::theme::palette();
    let rows = roll.checks.rows.clone();
    let mut open = true;
    let mut jump = None;
    let frame = crate::theme::surface().inner_margin(14);
    egui::Window::new("Things to check")
        .id(egui::Id::unique("ks-chord-resolver"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(340.0, 0.0))
        .frame(frame)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(chord_check::heading(rows.len())).size(13.5).family(crate::theme::semi_family()).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::close_button(ui).clicked() {
                        open = false;
                    }
                });
            });
            jump = chord_check::list(ui, &rows);
        });
    if let Some(row) = jump {
        chord_check::jump(roll, app, &row);
    }
    if !open {
        roll.chords_open = false;
    }
}

/// The active track's sustain pedal holds `(start ms, end ms)` in a keysounds answer.
fn sustain_spans_of(answer: &Value) -> Vec<(f64, f64)> {
    let Some(active) = answer["activeTrackId"].as_u64() else { return Vec::new() };
    let track = answer["tracks"].as_array().and_then(|tracks| tracks.iter().find(|t| t["id"].as_u64() == Some(active)));
    track
        .and_then(|t| t["sustainSpans"].as_array())
        .map(|spans| spans.iter().filter_map(|s| Some((s["start_ms"].as_f64()?, s["end_ms"].as_f64()?))).filter(|(start, end)| end > start).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn large_roll_frame_shares_notes() {
        use crate::keysounds::{Note, Summary, Track};
        let notes = (0..5000)
            .map(|index| Note { index, start_ms: index as f64 * 50., end_ms: index as f64 * 50. + 40., pitch: 65, velocity: 80, ..Default::default() })
            .collect();
        let summary = Summary { active_track_id: Some(1), tracks: vec![Track { id: 1, notes, ..Default::default() }], ..Default::default() };
        let mut roll = super::Roll { summary: Some(summary.into()), ..Default::default() };
        let ctx = egui::Context::default();
        let rect = |x, y, w, h| Rect::from_min_size(Pos2::new(x, y), egui::vec2(w, h));
        let frame = Frame {
            side: rect(0., 0., 180., 450.),
            area: rect(180., 0., 1000., 450.),
            lower: rect(180., 450., 1000., 100.),
            start_ms: 0.,
            ms_per_px: 5.,
            marks: &[],
            objects: &[],
            snap: &SnapScene::default(),
            playhead_ms: 0.,
            playing: false,
            reduced_motion: true,
            draw_key: None,
            roll_tool: roll.tool,
            audition: false,
        };
        let mut render = || {
            let input = egui::RawInput { screen_rect: Some(rect(0., 0., 1180., 550.)), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                assert!(show(ui, &mut roll, &frame, false).is_empty());
            });
            output.textures_delta.clear();
        };
        render();
        let begin = std::time::Instant::now();
        for _ in 0..20 {
            render();
        }
        eprintln!("5000 notes per headless frame {:?}", begin.elapsed() / 20);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            let frame = std::hint::black_box(roll.summary.clone().unwrap());
            assert!(std::ptr::eq(frame.active().unwrap().notes.as_slice(), roll.notes()));
        }
        eprintln!("100 shared roll snapshots {:?}", start.elapsed());
    }

    use super::*;

    /// UI text in the roll uses US spelling; the `humanise_notes` command id stays as it is.
    #[test]
    fn the_roll_tools_use_us_spelling() {
        let source = include_str!("roll.rs");
        for uk in [concat!("\"Human", "ise\""), concat!("human", "ise timing")] {
            assert!(!source.contains(uk), "{uk} in roll.rs");
        }
    }

    /// Tauri `syncToObjects`' toast body.
    #[test]
    fn sync_says_how_many_notes_moved() {
        assert_eq!(sync_text(&json!({ "syncedCount": 1, "unsyncedCount": 0 })), "1 note synced.");
        assert_eq!(sync_text(&json!({ "syncedCount": 4, "unsyncedCount": 2 })), "4 notes synced (2 not near an object).");
    }

    /// The session sends the active track's pedal holds with `start_ms` / `end_ms` keys.
    #[test]
    fn the_active_tracks_sustain_spans_are_read_from_the_answer() {
        let answer = json!({
            "activeTrackId": 2,
            "tracks": [
                { "id": 1, "sustainSpans": [{ "start_ms": 0.0, "end_ms": 100.0 }] },
                { "id": 2, "sustainSpans": [{ "start_ms": 500.0, "end_ms": 1500.0 }, { "start_ms": 9.0, "end_ms": 9.0 }] },
            ],
        });
        assert_eq!(sustain_spans_of(&answer), vec![(500.0, 1500.0)]);
        assert!(sustain_spans_of(&json!({ "tracks": [] })).is_empty());
    }

    #[test]
    fn the_sustain_band_is_clipped_to_the_visible_roll() {
        let spans = [(0.0, 1000.0), (1500.0, 2000.0), (5000.0, 6000.0)];
        // 10 ms per pixel, the roll starts at 500 ms and spans x = 50..150 (500..1500 ms).
        assert_eq!(paint::sustain_band(&spans, 500.0, 10.0, 50.0, 150.0), vec![(50.0, 100.0)]);
        assert_eq!(paint::sustain_band(&spans, 0.0, 10.0, 0.0, 400.0), vec![(0.0, 100.0), (150.0, 200.0)]);
        assert!(paint::sustain_band(&spans, 500.0, 0.0, 50.0, 150.0).is_empty());
    }
}
