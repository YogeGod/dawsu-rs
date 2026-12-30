//! The keysound piano roll on the timeline: the track list and the keys in the lane column, the roll
//! under the editor's own ruler and time axis, the velocity lane in place of the volume lane.
//! Gestures preview here and send one keysounds action on release.

use crate::keysounds::{self as ks, Note, RollAxis, SnapScene, Summary, TimeAxis};
use crate::theme::RADIUS_SMALL;
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use serde_json::{Value, json};

mod actions;
mod chord_check;
mod inspector;
mod inspector_footer;
mod interaction;
mod live_hold;
mod paint;
mod performance;
mod piano_window;
mod ribbon_instrument;
mod velocity;

pub use inspector::{chord_window, inspector, sync_text};
pub use inspector_footer::inspector_footer;

pub use live_hold::HoldSource;
pub use piano_window::{PianoTab, piano_window_id, show as piano_window};
pub use ribbon_instrument::show_instrument_well;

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
    pub(crate) performance: performance::Panel,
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
            performance: Default::default(),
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
        let start =
            self.notes().iter().find(|n| n.pitch == pitch && (self.selected == Some(n.index) || self.selected_notes.contains(&n.index))).map(|n| n.start_ms);
        let _ = ks::act(
            app,
            json!({ "kind": "preview_note", "startMs":start, "trackId": self.track_id(), "pitch": pitch, "velocity": velocity, "durationMs": 200 }),
        );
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
        self.export_notes(ui, app, false);
    }

    fn export_notes(&mut self, ui: &egui::Ui, app: &mut Application, original: bool) {
        if self.generating {
            return;
        }
        match app.spawn_keysounds_bounce(json!({ "kind": "export_keysounds_to_hitsounds", "originalTimeline":original }), false) {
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
    let style = performance::draw_style(ui, roll, frame, hovered, &mut asks);
    let landing = interaction::handle_input(ui, roll, frame, view, &axis, &pitches, max, notes, hovered && !style, &mut asks);
    let painter = ui.painter_at(area.union(frame.side));
    paint::paint_roll(ui, &painter, roll, frame, view, &axis, &pitches, notes, track, landing, hovered);

    performance::lane(&painter, roll, frame);
    crate::roll_tracks::show_side(ui, roll, frame, &axis, &mut asks);
    if frame.lower.height() > 0.0 {
        velocity::velocity_lane(ui, roll, frame, notes, hovered, &mut asks);
    }
    asks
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
        render();
        let snapshot = roll.summary.clone().unwrap();
        assert!(std::ptr::eq(snapshot.active().unwrap().notes.as_slice(), roll.notes()));
    }

    use super::*;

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

    #[test]
    fn another_track_shows_its_own_sustain_pedal_setting() {
        let scratch = dawsu_test_support::Scratch::new("roll-sustain-per-track");
        let (source, _) = crate::smoke_tests::copy_synthetic_multi_diff(&scratch);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        crate::smoke_tests::open_without_window(&mut app, source);
        let mut roll = Roll::default();
        for name in ["Piano", "Bass"] {
            assert!(roll.send(&mut app, json!({ "kind": "add_track", "name": name })));
        }
        let ids: Vec<u64> = roll.summary.as_ref().unwrap().tracks.iter().map(|t| t.id).collect();
        app.set_keysound_sustain_pedal(ids[0], false).unwrap();
        roll.run(&mut app, Ask::SelectTrack(ids[0]));
        roll.refresh(&mut app);
        assert!(roll.sustain_off, "the pedal is off on the first track");
        // Nothing is drawn here, as with the Inspector hidden.
        roll.run(&mut app, Ask::SelectTrack(ids[1]));
        assert_eq!(roll.track_id(), Some(ids[1]));
        assert!(!roll.sustain_off, "the second track uses its pedal, but its band shows as off");
    }
}
