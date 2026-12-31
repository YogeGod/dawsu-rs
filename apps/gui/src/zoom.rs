//! The zoom between the song list, the Mapset Overview and the editor. The three screens draw
//! themselves; while the zoom runs, one picture of the mapset (`map_scene::scene`) goes over them.
//!
//! ```text
//! list -> asked ("Save changes?") -> going in -> landing -> Overview -> editor
//!          cancelled: list            failed: back out      Songs: back out
//! ```
//!
//! While the picture goes in or out, dawsu! counts as being on the start screen: the map that is
//! still open gets no keys and shows nowhere. Reduced motion goes straight from screen to screen.

use crate::Native;
use crate::map_scene::background::Picture;
use crate::map_scene::clock::Clock;
use crate::map_scene::hue;
use crate::map_scene::layout::{HEADING_ABOVE_LIST, Window};
use crate::map_scene::scene::{self, EditorPlace, Ends, Scene, Travel, same_folder};
use crate::overview_screen::view::Mapping;
use crate::theme;
use dawsu_application::mapset_overview::DiffSummary;
use eframe::egui::{self, Rect, Sense, vec2};
use std::path::{Path, PathBuf};

/// How long the picture takes to give way to the real Overview, in seconds.
const FADE_S: f64 = 0.14;
/// How long the picture waits for the Overview's rows after the map is open, in seconds.
const ROWS_WAIT_S: f64 = 1.5;
/// How often it looks again while nothing moves.
const WAIT: std::time::Duration = std::time::Duration::from_millis(50);
/// Frames without anything under way before an open counts as cancelled or failed.
const IDLE_FRAMES: u8 = 3;

/// An open from the song list without a zoom: the list stays until the map is there, also when it
/// never comes.
pub(crate) struct Leaving {
    path: PathBuf,
    /// The last document generation that was looked at.
    generation: u64,
    idle: u8,
}

pub(crate) struct Zoom {
    scene: Scene,
    clock: Clock,
    way: Way,
    /// The part of the song the Overview shows.
    window: Window,
}

enum Way {
    /// `path` is being opened.
    In {
        path: PathBuf,
        /// The document generation before it.
        generation: u64,
        /// The open runs, after a question about unsaved changes if there was one.
        began: bool,
        idle: u8,
        landed: Option<f64>,
    },
    /// The real Overview shows; the picture fades off it.
    Fade {
        since: f64,
    },
    Out,
    /// Into the editor, from the difficulty's row.
    Editor {
        diff: Box<DiffSummary>,
        row: Rect,
        mapping: Mapping,
        overview: Rect,
    },
}

impl Zoom {
    /// The map is open and its Overview must be read, though it does not show yet.
    pub(crate) fn needs_overview(&self) -> bool {
        matches!(self.way, Way::In { landed: Some(_), .. })
    }

    /// The picture covers the list, which takes no clicks and keys.
    pub(crate) fn covers_list(&self) -> bool {
        match self.way {
            Way::In { began, .. } => began,
            Way::Out => true,
            Way::Fade { .. } | Way::Editor { .. } => false,
        }
    }
}

impl Native {
    fn is_still(&self, ctx: &egui::Context) -> bool {
        self.app.preferences().reduced_motion || ctx.global_style().animation_time == 0.0
    }

    /// A map was picked in the song list. Zooms into it when that song is unfolded and read, and
    /// mapsets open in the Overview; else it opens as any other.
    pub(crate) fn open_from_list(&mut self, ctx: &egui::Context, path: PathBuf) {
        let zooms = !self.is_still(ctx) && !self.keys_mode && self.app.preferences().open_mapset_in_overview;
        let scene = if zooms { self.start.scene(&self.app, &path) } else { None };
        let generation = self.app.document_generation();
        // The open map's path is the real one. A linked Songs folder gives another.
        let path = path.canonicalize().map_or(path, |real| dawsu_foundation::path::plain_os_path(&real));
        let busy = self.app.is_busy();
        let error = self.app.error().map(str::to_owned);
        if !busy {
            self.app.request_open(path.clone());
        }
        if busy || !(self.app.is_busy() || self.app.has_pending_open()) {
            // An error of its own already says why.
            if self.app.error() == error.as_deref() {
                crate::toasts::show(crate::toasts::Input {
                    tone: "warning",
                    title: "Busy".into(),
                    body: "Wait for the current job to finish, then open the mapset again.".into(),
                    ..Default::default()
                });
            }
            return;
        }
        match scene {
            Some(scene) => {
                // The list stays until the picture has grown over it.
                self.start.home = true;
                let window = Window { start_ms: 0.0, span_ms: scene.duration };
                let way = Way::In { path, generation, began: false, idle: 0, landed: None };
                self.zoom = Some(Zoom { scene, clock: Clock::new(true, now(ctx)), way, window });
            }
            None => self.start.leaving = Some(Leaving { path, generation, idle: 0 }),
        }
    }

    /// Back to the songs, from the Overview with a zoom.
    pub(crate) fn go_to_songs(&mut self, ctx: &egui::Context) {
        let was_overview = !self.start.home && self.app.document().is_some() && !self.overview.is_editor() && !self.keys_mode;
        self.start.home = true;
        self.zoom = None;
        if was_overview
            && !self.is_still(ctx)
            && let Some(scene) = self.overview.scene(&self.app)
        {
            let window = self.overview.view.window(scene.duration);
            self.start.show_mapset(ctx, &scene.folder);
            self.zoom = Some(Zoom { scene, clock: Clock::new(false, now(ctx)), way: Way::Out, window });
        }
    }

    /// The editor takes over from the Overview at the row of `path`.
    pub(crate) fn zoom_into_editor(&mut self, ctx: &egui::Context, path: &Path) {
        self.zoom = None;
        if self.is_still(ctx) || self.keys_mode {
            return;
        }
        let Some((row, mapping, overview)) = self.overview.row_place(path) else { return };
        let Some(diff) = self.app.mapset_overview().rows.iter().find(|r| r.path == path).cloned() else { return };
        let way = Way::Editor { diff: Box::new(diff), row, mapping, overview };
        let window = Window { start_ms: 0.0, span_ms: 1.0 };
        self.zoom = Some(Zoom { scene: Scene::default(), clock: Clock::new(true, now(ctx)), way, window });
    }

    fn follow_open(&mut self, ctx: &egui::Context) {
        let Some(leaving) = &mut self.start.leaving else { return };
        // A Save before the open is a new generation of the old map.
        let generation = self.app.document_generation();
        let is_new = std::mem::replace(&mut leaving.generation, generation) != generation;
        if is_new && crate::start::is_open_map(&self.app, &leaving.path) {
            self.start.home = false;
            self.start.leaving = None;
        } else if self.app.is_busy() || self.app.has_pending_open() || self.app.project_question().is_some() || self.app.moved_question().is_some() {
            leaving.idle = 0;
        } else {
            leaving.idle += 1;
            if leaving.idle >= IDLE_FRAMES {
                self.start.leaving = None;
            }
            ctx.request_repaint();
        }
    }

    /// Once per frame, before the screens: follows the open that is under way and ends the zoom.
    pub(crate) fn zoom_frame(&mut self, ctx: &egui::Context) {
        self.follow_open(ctx);
        let Some(mut zoom) = self.zoom.take() else { return };
        if self.keys_mode && !zoom.covers_list() {
            return;
        }
        let at = now(ctx);
        let under_way = self.app.is_busy() || self.app.has_pending_open() || self.app.project_question().is_some() || self.app.moved_question().is_some();
        let on = match &mut zoom.way {
            Way::In { path, generation, began, idle, landed } => {
                let open = self.app.document().filter(|_| self.app.document_generation() != *generation);
                let is_open = !self.app.is_busy() && open.is_some_and(|d| d.path.file_name() == path.file_name() && same_folder(&d.path, path));
                *idle = if under_way || is_open { 0 } else { *idle + 1 };
                if !*began && (self.app.is_busy() || is_open) {
                    *began = true;
                    zoom.clock = Clock::new(true, at);
                }
                if is_open {
                    let since = *landed.get_or_insert(at);
                    // In its first frame the rows are still the last mapset's.
                    let overview = self.app.mapset_overview();
                    let read = at > since && !overview.rows.is_empty() && !self.app.mapset_overview_in_flight();
                    if zoom.clock.is_done(at) && (read || at - since > ROWS_WAIT_S) {
                        self.start.home = false;
                        self.overview.length_hint = Some(zoom.scene.song.length);
                        zoom.way = Way::Fade { since: at };
                    }
                    true
                } else if *idle < IDLE_FRAMES {
                    true
                } else if *began {
                    // It could not be opened: its error shows, and the picture goes back.
                    zoom.clock.turn(false, at);
                    zoom.way = Way::Out;
                    true
                } else {
                    // Cancelled at "Save changes?".
                    false
                }
            }
            Way::Fade { since } => at - *since < FADE_S && !self.start.home && !self.overview.is_editor(),
            Way::Out => !zoom.clock.is_done(at) && self.start.home,
            Way::Editor { .. } => !zoom.clock.is_done(at) && self.overview.is_editor() && !self.start.home,
        };
        if on {
            match &zoom.way {
                // "Save changes?" waits for an answer, or the map is still being read.
                Way::In { began: false, idle: 0, .. } => ctx.request_repaint_after(WAIT),
                Way::In { began: true, landed: None, idle: 0, .. } if zoom.clock.is_done(at) => ctx.request_repaint_after(WAIT),
                _ => ctx.request_repaint(),
            }
            self.zoom = Some(zoom);
        } else {
            // Without an open map the list shows anyway, and the next map that opens takes its place.
            self.start.home &= self.app.document().is_some();
        }
    }

    /// Paints the zoom over the screen that was just drawn in `ui`.
    pub(crate) fn paint_zoom(&mut self, ui: &mut egui::Ui, screen: Rect) {
        let Some(zoom) = self.zoom.as_mut() else { return };
        let at = now(ui.ctx());
        let q = zoom.clock.at(at);
        match &zoom.way {
            Way::In { began: false, .. } => {}
            Way::In { .. } | Way::Out => {
                // Nothing of the list can be clicked under it.
                ui.interact(screen, egui::Id::unique("mapset-zoom"), Sense::click_and_drag());
                let view = self.start.list_view().unwrap_or(screen);
                let first = || Rect::from_min_size(view.min + vec2(0.0, HEADING_ABOVE_LIST), vec2(view.width(), view.height() * 0.5));
                let ends = Ends { list: self.start.open_rect().unwrap_or_else(first), list_view: view, overview: screen, window: zoom.window };
                zoom.scene.waits = matches!(zoom.way, Way::In { .. }) && q >= 1.0;
                paint(ui, &mut zoom.scene, &ends, q, 1.0);
            }
            Way::Fade { since } => {
                let ends = Ends { list: screen, list_view: screen, overview: screen, window: zoom.window };
                let left = 1.0 - ((at - since) / FADE_S).clamp(0.0, 1.0);
                paint(ui, &mut zoom.scene, &ends, 1.0, left as f32);
            }
            Way::Editor { diff, row, mapping, overview } => {
                let to = editor_place(&self.app, &self.view, &self.lanes, diff);
                let travels: Vec<Travel> = scene::travels(diff, *row, mapping, &to);
                // A layer of its own above the editor's panels, without anything to click.
                let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("mapset-zoom-editor"));
                let painter = ui.ctx().layer_painter(layer).with_clip_rect(screen);
                scene::paint_into_editor(&painter, *overview, *row, &travels, &to, q, &theme::palette());
            }
        }
    }
}

fn now(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

fn paint(ui: &mut egui::Ui, scene: &mut Scene, ends: &Ends, q: f32, opacity: f32) {
    let plain = theme::palette();
    let Picture { tint, .. } = scene.picture;
    let p = tint.map_or(plain, |tint| hue::shifted(&plain, tint, 1.0));
    let mut layer = ui.new_child(egui::UiBuilder::new().id_salt("mapset-zoom-picture").max_rect(ends.overview));
    layer.set_clip_rect(ends.overview);
    layer.set_opacity(opacity);
    theme::with_palette(p, || scene.paint(&layer, ends, q, &p));
}

/// Where the editor draws each sound of `diff`, from the frame it has just drawn.
pub(crate) fn editor_place(
    app: &dawsu_application::Application,
    view: &crate::timeline::View,
    lanes: &crate::timeline::Lanes,
    diff: &DiffSummary,
) -> EditorPlace {
    let geom = &view.drop_geom;
    let known = app.document().map(|d| &d.composer.lanes);
    let middle = |sound: &dawsu_foundation::SampleIdentity| {
        let scene_row = known?.iter().position(|lane| lane == sound)?;
        let slot = lanes
            .header
            .iter()
            .position(|h| matches!(h, crate::lanes::HeaderRow::Lane(i) if lanes.rows.get(*i).is_some_and(|r| r.members.contains(&scene_row))))?;
        let y = geom.rows_top + (slot as f32 + 0.5) * geom.row_h;
        (geom.outer.top()..=geom.outer.bottom()).contains(&y).then_some(y)
    };
    EditorPlace {
        lanes: Rect::from_min_max(egui::pos2(geom.time_left, geom.outer.top()), geom.outer.max),
        start_ms: view.start_ms,
        ms_per_px: view.ms_per_px,
        middles: diff.sounds.lanes.iter().map(middle).collect(),
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/zoom/tests.rs"]
mod tests;
