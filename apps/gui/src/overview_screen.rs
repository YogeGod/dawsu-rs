//! The Overview screen: the open mapset with its picture, its song and every difficulty as one row
//! of hits, shown in place of the editor body. Opening a mapset lands here (preference
//! `open_mapset_in_overview`); double-click, Enter or "Open in editor" opens a row in the editor.
//!
//! Nothing here edits: the screen has its own key path (`keys`, plan § 8.1 C1) and the rows only
//! select, open and seek. `map_scene::layout` says where everything sits. The ruler, grid lines,
//! playhead, cycle and follow are the editor's own (R-OVX-SHARED-RULER).

mod bar;
pub(crate) mod button;
pub(crate) mod differences;
pub(crate) mod integrity;
mod keys;
pub(crate) mod listen;
pub(crate) mod marks;
mod picture;
pub(crate) mod row;
pub(crate) mod rows;
pub(crate) mod ruler;
pub(crate) mod screen;
pub(crate) mod sections_ui;
pub(crate) mod strip;
pub(crate) mod view;
pub(crate) mod volume_header;
pub(crate) mod volume_lane;

pub(crate) use bar::LEGEND;

use crate::Native;
use crate::map_scene::row::Wave;
use crate::map_scene::scene::Scene;
use crate::map_scene::{background::Background, first_click::FirstClick, hue, paint};
use crate::theme;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus};
use dawsu_application::mapset_peek::MapProgress;
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The free key that goes between the Overview and the editor (no default keymap binding).
pub(crate) const SHORTCUT: egui::Key = egui::Key::F2;
/// The tallest row Ctrl+Shift+wheel makes.
const ROW_TALLEST: f32 = 192.0;
/// The song shown on each side of a difference.
const DIFFERENCE_MS: f64 = 8000.0;
/// How long a row takes to unfold, in seconds.
const UNFOLD_S: f32 = 0.18;
/// How long the rows take to glide to a new order, in seconds.
const SLIDE_S: f64 = 0.25;
/// Frames an armed open origin or a pending open waits with nothing under way before it is dropped.
const IDLE_FRAMES: u8 = 3;

/// Which screen shows under the top bar (the Start screen still wins over both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Screen {
    #[default]
    Editor,
    Overview,
}

/// A row asked to open: switch to the editor at `ms` once `path` is the open document (§ 8.2 M2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PendingOpen {
    pub(crate) path: PathBuf,
    pub(crate) ms: f64,
}

/// What the screen asks of `Native`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    Open {
        path: PathBuf,
        ms: f64,
    },
    /// A volume curve gesture, undo or redo (P3-05 S6); never the document.
    Curve(volume_lane::Act),
    /// Group editing or the reviewed Write (P3-05 S7); never the document.
    Volume(volume_header::Ask),
    /// A click on the Skin sounds only sign. Only what you hear, never the document.
    SkinSoundsOff,
    /// Plays only this difficulty (`None`: the open one again; P3-04 S5). Never the document.
    Solo(Option<PathBuf>),
    /// Back to the songs.
    Songs,
    /// Plays or pauses, as the transport does.
    Listen,
    /// Moves the playhead to a difference and zooms in there.
    ShowTime(f64),
    /// Zooms to a song section; the playhead stays (OD3-A).
    ShowSection {
        start: f64,
        end: f64,
    },
    /// Sets the Cycle region to a song section (session state, never the document).
    SectionCycle {
        start: f64,
        end: f64,
    },
    /// Picks the integrity master (`None`: the automatic pick again; P3-03 S6). Never the document.
    Master(Option<PathBuf>),
    /// Opens Copy hitsounds in import mode, these difficulties ticked (P3-03 OD5). Writes nothing.
    Import(Vec<PathBuf>),
}

/// The screen's state (native only, never in `Application`).
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) screen: Screen,
    pub(crate) selected: Option<PathBuf>,
    pub(crate) pending: Option<PendingOpen>,
    /// The time the editor centres on its next frame.
    pub(crate) centre: Option<f64>,
    /// An open from Start, a drop, an .osz, an osu! link or File › Open is under way.
    origin: bool,
    idle: u8,
    /// The document (path, generation) and its normalised folder last seen.
    seen: Option<(PathBuf, u64)>,
    folder: Option<String>,
    /// Zoom and scroll (P3-02b SCR-1b).
    pub(crate) view: view::View,
    /// A zoom under way to where a click asked.
    glide: Option<view::Glide>,
    row_height: Option<f32>,
    /// The same window as the editor's `timeline::View`, which the editor's ruler, grid, playhead
    /// and cycle code read; it keeps their drags between frames (R-OVX-SHARED-RULER).
    pub(crate) editor_view: crate::timeline::View,
    hits: view::HitIndex,
    /// How many hits the last frame drew (after culling and sharing a mark).
    pub(crate) drawn_hits: usize,
    /// The unfolded row's volume lane and the curve drag (P3-05 S6).
    pub(crate) vol: volume_lane::LaneState,
    /// The differences beside the rows.
    pub(crate) differences: differences::State,
    strip_drag: Option<strip::Drag>,
    /// The song sections, read again only when the view state changes (P3-04 S5).
    sections: sections_ui::Cache,
    /// How far the rows were scrolled last frame.
    scrolled: f32,
    /// The height of the song sections last frame.
    sections_h: f32,
    /// The selection moved without a click: the selected row is scrolled into view until it is unfolded.
    reveal: bool,
    /// The last click on a row. A second one at the same place opens that row, wherever the rows
    /// went in between.
    first_click: Option<FirstClick>,
    /// The song length the last frame was drawn against.
    duration: f64,
    background: Background,
    /// The song as the title shows it, for the open document (its path and generation).
    song: Option<((PathBuf, u64), paint::Song)>,
    /// How far the mapset's hitsounds are, for an Overview revision.
    progress: Option<(u64, MapProgress)>,
    slide: Slide,
    /// The song length of the picture that zoomed in, until the song itself is read: the length
    /// guessed from the last hit would move every mark twice.
    pub(crate) length_hint: Option<paint::Length>,
    /// The rows of the last frame with their lanes' area, the time across them and the screen.
    places: Vec<(PathBuf, egui::Rect)>,
    drawn_at: Option<(view::Mapping, egui::Rect)>,
    /// A difficulty of this mapset opened and the editor shows now.
    pub(crate) opened: Option<PathBuf>,
}

/// The rows' places last frame, and a glide from an old order to a new one.
#[derive(Debug, Default)]
struct Slide {
    order: Vec<PathBuf>,
    tops: HashMap<PathBuf, f32>,
    /// When it started, and how far each row started from its new place.
    from: Option<(f64, HashMap<PathBuf, f32>)>,
}

impl Slide {
    /// Each row's distance from its place in `tops` (in screen order) at `now`.
    fn offsets(&mut self, rows: &[(&Path, f32)], now: f64, still: bool) -> Vec<f32> {
        let same = self.order.len() == rows.len() && self.order.iter().zip(rows).all(|(a, (b, _))| a == b);
        if !same {
            let moved = rows.iter().filter_map(|(path, top)| Some(((*path).to_path_buf(), self.tops.get(*path)? - top))).collect();
            self.from = (!still && !self.order.is_empty()).then_some((now, moved));
            self.order = rows.iter().map(|(path, _)| (*path).to_path_buf()).collect();
        }
        let left = self.from.as_ref().map_or(0.0, |(at, _)| 1.0 - ((now - at) / SLIDE_S).clamp(0.0, 1.0));
        if left <= 0.0 {
            self.from = None;
        }
        let ease = egui::emath::easing::cubic_out(1.0 - left as f32);
        let offsets: Vec<f32> =
            rows.iter().map(|(path, _)| self.from.as_ref().and_then(|(_, moved)| moved.get(*path)).map_or(0.0, |by| by * (1.0 - ease))).collect();
        self.tops = rows.iter().zip(&offsets).map(|((path, top), by)| ((*path).to_path_buf(), top + by)).collect();
        offsets
    }
}

/// Whether motion is off: the preference, or a style without animation.
pub(crate) fn is_still(ui: &egui::Ui, app: &Application) -> bool {
    app.preferences().reduced_motion || ui.style().animation_time == 0.0
}

impl State {
    /// Marks the next document that lands as a new mapset open (§ 8.2 M1).
    pub(crate) fn arm_origin(&mut self) {
        self.origin = true;
        self.idle = 0;
    }

    /// Selects the open difficulty when none is, and scrolls to the selected one.
    pub(crate) fn show_selected(&mut self, open: Option<PathBuf>) {
        self.selected = self.selected.take().or(open);
        self.reveal = true;
    }

    pub(crate) fn is_editor(&self) -> bool {
        self.screen == Screen::Editor
    }

    /// Where the row of `path` stood in the last frame: its lanes, the time across them, and the
    /// whole screen.
    pub(crate) fn row_place(&self, path: &Path) -> Option<(egui::Rect, view::Mapping, egui::Rect)> {
        let (mapping, screen) = self.drawn_at?;
        let (_, rect) = self.places.iter().find(|(p, _)| p == path)?;
        Some((*rect, mapping, screen))
    }

    /// The picture of the last frame, for the way back to the songs.
    pub(crate) fn scene(&self, app: &Application) -> Option<Scene> {
        let ov = app.mapset_overview();
        let main = app.mapset_master().path().map(Path::to_path_buf);
        let (first, others): (Vec<&DiffSummary>, Vec<&DiffSummary>) = ov.rows.iter().partition(|r| Some(&r.path) == main.as_ref());
        let (_, song) = self.song.as_ref().filter(|_| !ov.rows.is_empty())?;
        let bins = app.active_waveform();
        let shape = self.editor_view.cache.wave_mipmap.as_ref().map(|(.., shape)| Arc::new(shape.clone()));
        Some(Scene {
            folder: app.document()?.path.parent()?.to_path_buf(),
            song: song.clone(),
            picture: self.background.last(),
            texture: self.background.texture(),
            rows: Arc::new(first.into_iter().chain(others).cloned().collect()),
            stars: ov.stars.clone(),
            main,
            progress: self.progress.as_ref().map(|(_, progress)| progress.clone()).unwrap_or_default(),
            duration: self.duration,
            kiai: ov.song.kiai.clone(),
            wave: shape.map(|shape| Wave { bins: Arc::new(bins.to_vec()), levels: app.song_wave_levels(), shape }),
            unfolded: self.selected.clone(),
            sections_h: self.sections_h,
            scrolled: self.scrolled,
            ..Scene::default()
        })
    }

    /// Where the view is, or where it is gliding to.
    fn view_target(&self) -> view::View {
        self.glide.map_or(self.view, |glide| glide.target())
    }

    /// Moves the view there over a moment, at once with reduced motion.
    fn glide_to(&mut self, ui: &egui::Ui, to: view::View) {
        self.glide = Some(view::Glide::new(self.view, to, ui.input(|i| i.time)));
        ui.ctx().request_repaint();
    }
}

/// The folder a map is in, without the `\\?\` prefix and case-folded on Windows.
fn folder_of(path: &Path) -> String {
    let folder = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = folder.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(folder);
    if cfg!(windows) { folder.to_lowercase() } else { folder }
}

impl Native {
    /// Runs once per frame after the new-map reset: the entry rule, the pending open and the
    /// Keysounds rule. `showing_start` is the Start screen this frame.
    pub(crate) fn overview_frame(&mut self, showing_start: bool) {
        let doc = self.app.document().map(|d| (d.path.clone(), self.app.document_generation()));
        let in_overview = self.app.preferences().open_mapset_in_overview;
        let st = &mut self.overview;
        // An open that runs while the Start screen shows comes from Start (§ 8.2 M1).
        if showing_start && (self.app.is_busy() || self.app.has_pending_open()) {
            st.arm_origin();
        }
        if let Some((path, generation)) = doc.clone().filter(|d| st.seen.as_ref() != Some(d)) {
            let new_path = st.seen.as_ref().is_none_or(|(p, _)| *p != path);
            let folder = folder_of(&path);
            let new_folder = st.folder.as_ref() != Some(&folder);
            let opened_row = st.pending.as_ref().is_some_and(|p| p.path == path);
            if opened_row {
                st.centre = st.pending.take().map(|p| p.ms);
                st.opened = (st.screen == Screen::Overview && !showing_start).then(|| path.clone());
                st.screen = Screen::Editor;
            } else if new_path {
                st.pending = None;
            }
            if !new_folder {
                // Another difficulty, or this one again: osu! can have given it another background.
                st.background.read(&path);
            }
            // The startup preference does not change a choice made in an already open Overview.
            let from_overview = st.origin && st.screen == Screen::Overview && !showing_start;
            if !opened_row && (from_overview || in_overview && (new_folder || st.origin)) {
                st.screen = Screen::Overview;
                st.selected = Some(path.clone());
                st.reveal = true;
            }
            st.origin = false;
            st.seen = Some((path, generation));
            st.folder = Some(folder);
        } else if st.origin || st.pending.is_some() {
            // A cancelled prompt, a failed or refused open: nothing is under way any more.
            if self.app.is_busy() || self.app.has_pending_open() {
                st.idle = 0;
            } else {
                st.idle += 1;
                if st.idle >= IDLE_FRAMES {
                    st.origin = false;
                    st.pending = None;
                    st.idle = 0;
                }
            }
        }
        // The Overview is hidden in Keysounds mode, and nothing shows it over the Start screen.
        if self.keys_mode && !showing_start {
            st.screen = Screen::Editor;
        }
    }

    /// Opens a row in the editor at `ms` (§ 8.2 M2). Busy: a toast, and the screen stays.
    pub(crate) fn overview_open(&mut self, path: PathBuf, ms: f64) {
        // The open document's path is canonical; compare and wait on the same form.
        let path = path.canonicalize().unwrap_or(path);
        if self.app.document().is_some_and(|d| d.path == path) {
            self.overview.pending = None;
            self.overview.centre = Some(ms);
            self.overview.screen = Screen::Editor;
            self.overview.opened = Some(path);
            return;
        }
        // A second Enter / double-click on the row already opening: keep that open, no toast.
        if self.overview.pending.as_ref().is_some_and(|p| p.path == path) && (self.app.is_busy() || self.app.has_pending_open()) {
            if let Some(p) = self.overview.pending.as_mut() {
                p.ms = ms;
            }
            return;
        }
        if self.app.is_busy() {
            crate::toasts::show(crate::toasts::Input {
                tone: "warning",
                title: "Busy".into(),
                body: "Wait for the current job to finish, then open the difficulty again.".into(),
                ..Default::default()
            });
            // An open already under way keeps its pending entry, so it still goes on to the
            // editor when it lands (a stale one is dropped after IDLE_FRAMES).
            return;
        }
        self.overview.pending = Some(PendingOpen { path: path.clone(), ms });
        self.overview.idle = 0;
        self.app.request_open(path);
    }

    /// Draws the screen in the central panel and runs its asks.
    pub(crate) fn show_overview(&mut self, ui: &mut egui::Ui, keys: Option<Ask>) {
        let jumped_ms = self.transport.take_jumped_ms();
        // No toolbar here to open Lane options: Filter lanes (Ctrl+F) is dropped, not kept for later.
        if self.app.requested_edit() == Some("filter") {
            self.app.cancel_timeline_edit();
        }
        let ruler = &self.overview.editor_view;
        let mut seek = ruler.last_scrub_ms.filter(|_| ruler.ruler_scrubbing);
        let (asked, actions) = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::palette().canvas))
            .show(ui, |ui| {
                crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::OverviewCanvas, ui.max_rect());
                // The picture's color shifts the greys of this screen alone.
                let still = is_still(ui, &self.app);
                let picture = self.overview.background.show(ui.ctx(), self.app.document().map(|d| d.path.as_path()), still);
                let plain = theme::palette();
                let p = picture.tint.map_or(plain, |tint| hue::shifted(&plain, tint, picture.shown));
                theme::with_palette(p, || {
                    ui.style_mut().visuals = theme::visuals_for(&p);
                    screen::show(ui, &mut self.app, &mut self.overview, &mut self.follow, jumped_ms, &picture)
                })
            })
            .inner;
        // The editor's ruler actions, applied as the editor applies them (`editor_screen`).
        for action in actions {
            match action {
                crate::timeline::Action::Seek(ms) => {
                    self.app.seek_timeline(ms);
                    seek = Some(ms);
                }
                crate::timeline::Action::Ruler { gesture, from, to, bypass } => gesture.apply(&mut self.app, from, to, bypass),
                crate::timeline::Action::TimelineInteract => self.follow.suspend_if_playing(self.app.is_playing()),
                _ => {}
            }
        }
        if !self.overview.editor_view.ruler_scrubbing
            && let Some(ms) = seek
        {
            self.app.notify_outbound_seek(ms);
        }
        match asked.or(keys) {
            Some(Ask::Open { path, ms }) => self.overview_open(path, ms),
            Some(Ask::Curve(act)) => {
                volume_lane::apply(&mut self.app, &mut self.overview.vol, act);
            }
            Some(Ask::SkinSoundsOff) => self.app.set_skin_sounds_only(false),
            Some(Ask::Volume(header)) => volume_header::apply(&mut self.app, header),
            Some(Ask::Solo(path)) => {
                if let Err(body) = self.app.set_overview_solo(path) {
                    crate::toasts::show(crate::toasts::Input { tone: "warning", title: "Listen".into(), body, ..Default::default() });
                }
            }
            Some(Ask::ShowSection { start, end }) => {
                let to = view::View::around(start, end, self.overview.duration);
                self.overview.glide_to(ui, to);
                self.follow.suspend_if_playing(self.app.is_playing());
            }
            Some(Ask::ShowTime(ms)) => {
                self.app.seek_timeline(ms);
                self.app.notify_outbound_seek(ms);
                // Close enough to see one hit from the next; closer stays as close as it was.
                let duration = self.overview.duration;
                let (now, close) = (self.overview.view_target(), view::View::around(ms - DIFFERENCE_MS, ms + DIFFERENCE_MS, duration));
                let to = if now.zoom >= close.zoom { now.centred(ms, duration) } else { close };
                self.overview.glide_to(ui, to);
            }
            Some(Ask::Songs) => self.go_to_songs(ui.ctx()),
            Some(Ask::Listen) => self.app.play_pause_from(self.playback_start.position(&self.app)),
            Some(Ask::SectionCycle { start, end }) => {
                if let Err(body) = self.app.set_cycle_to_section(start, end) {
                    crate::toasts::show(crate::toasts::Input { tone: "warning", title: "Cycle".into(), body, ..Default::default() });
                }
            }
            Some(Ask::Master(path)) => self.app.set_mapset_master(path),
            Some(Ask::Import(targets)) => {
                if let Some(scene) = self.scene.as_ref().filter(|s| self.app.mapset_master().path() == Some(s.path.as_path())) {
                    self.copy = crate::copy_dialog::CopyDialog::start_import(scene, &targets);
                }
            }
            None => {}
        }
        // Import master hitsounds… draws its Copy dialog here; the editor draws every Copy dialog.
        if self.copy.import_mode {
            self.copy.show(ui.ctx(), &mut self.app);
        }
    }
}

/// Unreadable rows never open; every other row does (unsupported modes open like the diff strip).
fn openable(row: &DiffSummary) -> bool {
    !matches!(row.status, RowStatus::Unreadable { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_is_normalised() {
        assert_eq!(folder_of(Path::new(r"\\?\C:\Songs\Set\a.osu")), folder_of(Path::new(r"C:\Songs\Set\b.osu")));
        if cfg!(windows) {
            assert_eq!(folder_of(Path::new(r"C:\songs\SET\a.osu")), folder_of(Path::new(r"C:\Songs\Set\b.osu")));
        }
    }

    #[test]
    fn a_background_changed_in_osu_shows_after_the_map_is_read_again() {
        use crate::smoke_tests::{build_harness, open_copied_map_to_overview, step_until};
        let scratch = dawsu_test_support::Scratch::new("overview-new-background");
        let (map, other) = (scratch.path("Song [Hard].osu"), scratch.path("Song [Easy].osu"));
        let write = |map: &Path, picture: &str, width: u32| {
            image::RgbaImage::from_pixel(width, 8, image::Rgba([200, 40, 40, 255])).save(scratch.path(picture)).unwrap();
            let events = format!("[Events]\n0,0,\"{picture}\",0,0\n");
            std::fs::write(
                map,
                format!("osu file format v14\n[General]\nMode:0\n{events}[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"),
            )
            .unwrap();
        };
        let width = |native: &Native| native.overview.background.texture().map(|t| t.size()[0]);
        write(&map, "first.png", 8);
        let mut h = build_harness(&scratch);
        open_copied_map_to_overview(&mut h, map.clone());
        step_until(&mut h, std::time::Duration::from_secs(5), |native| width(native) == Some(8));
        for (map, picture, size) in [(&map, "another.png", 16), (&other, "third.png", 24)] {
            write(map, picture, size);
            h.state_mut().app.request_open(map.clone());
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while width(h.state()) != Some(size as usize) && std::time::Instant::now() < end {
                h.step();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(width(h.state()), Some(size as usize), "the Overview still shows the old picture");
        }
    }
}
