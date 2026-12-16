//! The Overview screen (P3-02b SCR-1a): every difficulty of the open mapset as one read-only row,
//! shown in place of the editor body. Opening a mapset lands here (preference
//! `open_mapset_in_overview`); double-click, Enter or "Open in editor" opens a row in the editor.
//!
//! Nothing here edits: the screen has its own key path (plan § 8.1 C1) and the rows only select,
//! open and seek. The row marks are in `rows`, the ruler in `ruler`, and the zoom, scroll and
//! time mapping in `view` (P3-02b SCR-1b). The ruler, grid lines, playhead, cycle and follow are
//! the editor's own (R-OVX-SHARED-RULER).

pub(crate) mod integrity;
pub(crate) mod listen;
pub(crate) mod rows;
pub(crate) mod ruler;
pub(crate) mod sections_ui;
pub(crate) mod view;
pub(crate) mod volume_header;
pub(crate) mod volume_lane;

use crate::Native;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, rounded_stars, sr_tier};
use eframe::egui::{self, Rect, Sense, pos2, vec2};
use rows::{region_colors, status_note, tier_colors};
use std::path::{Path, PathBuf};

/// The free key that goes between the Overview and the editor (no default keymap binding).
pub(crate) const SHORTCUT: egui::Key = egui::Key::F2;
/// Fixed header column (plan § 3.2).
pub(crate) const HEADER_W: f32 = 220.0;
/// The info strip under the rows (plan § 3.2).
const INFO_H: f32 = 28.0;
/// A difficulty row: the region's 40 px of lanes plus its inset and border.
const ROW_H: f32 = 48.0;
/// Space between difficulty rows.
const ROW_GAP: f32 = 2.0;
/// The region's inset from the row's top and bottom.
const REGION_INSET: f32 = 3.0;
/// The divider under the pinned hitsound row: thickness and the gap below it.
pub(crate) const DIVIDER_H: f32 = 3.0;
const DIVIDER_GAP: f32 = 6.0;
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
    /// Plays only this difficulty (`None`: the open one again; P3-04 S5). Never the document.
    Solo(Option<PathBuf>),
    /// Puts a song section's start 10 % in from the left; the playhead stays (OD3-A).
    SectionScroll {
        start: f64,
        duration: f64,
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
    row_height: Option<f32>,
    /// The same window as the editor's `timeline::View`, which the editor's ruler, grid, playhead
    /// and cycle code read; it keeps their drags between frames (R-OVX-SHARED-RULER).
    pub(crate) editor_view: crate::timeline::View,
    hits: view::HitIndex,
    /// How many hit marks the last frame drew (after culling and merging per pixel column).
    pub(crate) drawn_hits: usize,
    /// The unfolded `Vol` lanes and the curve drag (P3-05 S6).
    pub(crate) vol: volume_lane::LaneState,
    /// The width the volume curve controls took last frame (P3-05 S7).
    vol_controls_w: f32,
    /// The song sections, read again only when the view state changes (P3-04 S5).
    sections: sections_ui::Cache,
    /// Up/Down moved the selection: the next frame scrolls the selected row into view.
    reveal: bool,
}

impl State {
    /// Marks the next document that lands as a new mapset open (§ 8.2 M1).
    pub(crate) fn arm_origin(&mut self) {
        self.origin = true;
        self.idle = 0;
    }

    pub(crate) fn is_editor(&self) -> bool {
        self.screen == Screen::Editor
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
                st.screen = Screen::Editor;
            } else if new_path {
                st.pending = None;
            }
            if !opened_row && in_overview && (new_folder || st.origin) {
                st.screen = Screen::Overview;
                st.selected = Some(path.clone());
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

    /// The Overview's keys (§ 8.1 C1): Up/Down select, Enter opens, the editor's zoom keys zoom,
    /// and only the Space, Save, Open, Help and Group editing commands of the keymap run. Nothing else reaches the editor's keymap.
    pub(crate) fn overview_keys(&mut self, ctx: &egui::Context) -> Option<Ask> {
        let ov = self.app.mapset_overview();
        // In screen order: the pinned master pick first (P3-03 S6).
        let pick = self.app.mapset_master();
        let pinned = ov.rows.iter().filter(|r| Some(r.path.as_path()) == pick.path());
        let paths: Vec<PathBuf> = pinned.chain(ov.rows.iter().filter(|r| Some(r.path.as_path()) != pick.path())).map(|r| r.path.clone()).collect();
        let step = ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                -1
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                1
            } else {
                0
            }
        });
        if step != 0 && !paths.is_empty() {
            let at = self.overview.selected.as_ref().and_then(|s| paths.iter().position(|p| p == s));
            let next = match at {
                Some(i) => i.saturating_add_signed(step).min(paths.len() - 1),
                None => 0,
            };
            self.overview.selected = Some(paths[next].clone());
            self.overview.reveal = true;
        }
        // S, A and L listen and cycle (P3-04 S5); taken before the keymap below sees them.
        let mut ask = listen::keys(ctx, &self.app, self.overview.selected.as_deref(), &mut self.overview.sections);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            && let Some(row) = self.overview.selected.as_ref().and_then(|s| ov.rows.iter().find(|r| &r.path == s)).filter(|r| openable(r))
        {
            ask = Some(Ask::Open { path: row.path.clone(), ms: self.app.visual_position_ms() });
        }
        let presses: Vec<_> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => crate::input::chord(*key, *modifiers),
                    _ => None,
                })
                .collect()
        });
        for chord in presses {
            // The editor's zoom keys (keymap `zoomIn` / `zoomOut`) zoom the Overview here.
            // Undo and Redo reach only the volume curves here (P3-05 S6), never the document.
            let curve = self.app.keymap().commands_for(chord.combination()).find_map(|id| match id {
                "undo" => Some(volume_lane::Act::Undo),
                "redo" => Some(volume_lane::Act::Redo),
                _ => None,
            });
            if let Some(act) = curve {
                ask = ask.or(Some(Ask::Curve(act)));
                continue;
            }
            let zoom = self.app.keymap().commands_for(chord.combination()).find_map(|id| match id {
                "zoomIn" => Some(view::ZOOM_STEP),
                "zoomOut" => Some(1.0 / view::ZOOM_STEP),
                _ => None,
            });
            if let Some(factor) = zoom {
                let v = &mut self.overview.view;
                v.set_zoom(v.zoom * factor);
                continue;
            }
            let safe = self.app.keymap().commands_for(chord.combination()).any(|id| {
                matches!(id, "play" | "stop" | "save" | "open" | "help" | "importOsz" | "exportOsz" | "toggleGroupEditing" | "jumpToTime" | "copyOsuTimestamp")
            });
            if safe {
                self.app.key(chord);
            }
        }
        ask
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
            .frame(egui::Frame::new().fill(crate::theme::palette().canvas))
            .show(ui, |ui| {
                crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::OverviewCanvas, ui.max_rect());
                show(ui, &mut self.app, &mut self.overview, &mut self.follow, jumped_ms)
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
            Some(Ask::Volume(header)) => volume_header::apply(&mut self.app, header),
            Some(Ask::Solo(path)) => {
                if let Err(body) = self.app.set_overview_solo(path) {
                    crate::toasts::show(crate::toasts::Input { tone: "warning", title: "Listen".into(), body, ..Default::default() });
                }
            }
            Some(Ask::SectionScroll { start, duration }) => {
                sections_ui::align(&mut self.overview.view, start, duration);
                self.follow.suspend_if_playing(self.app.is_playing());
            }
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

/// The screen: header (Listening to, legend, zoom, Open in editor), ruler, the pinned Master row
/// and its divider, the difficulty rows and the info strip. Returns its ask and the editor's ruler
/// actions; `follow` is the editor's playhead follow, with the editor's own Follow, Centre and
/// Return on stop buttons in the header (they only change preferences, never the map).
pub(crate) fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    st: &mut State,
    follow: &mut crate::follow_ui::FollowState,
    jumped_ms: Option<f64>,
) -> (Option<Ask>, Vec<crate::timeline::Action>) {
    let ctx = ui.ctx().clone();
    let shared = rows::state(&ctx);
    let mut tex = shared.lock().unwrap_or_else(|e| e.into_inner());
    tex.schedule_repaints(&ctx, app);
    let p = crate::theme::palette();
    let ov = app.mapset_overview();
    tex.prune(ov);
    st.hits.retain(|path| ov.rows.iter().any(|r| &r.path == path));
    volume_lane::retain(&mut st.vol, |path| ov.rows.iter().any(|r| r.path == path));
    let anchor = app.document().map(|d| d.path.clone());
    let anchor_name = ov
        .rows
        .iter()
        .find(|r| Some(&r.path) == anchor.as_ref())
        .map_or_else(|| anchor.as_ref().and_then(|a| a.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), |r| r.version.clone());
    let mut ask = None;
    let mut inline = true;
    ui.horizontal(|ui| {
        ui.set_height(32.0);
        ui.add_space(8.0);
        ask = listen::header(ui, app, &app.mapset_overview().rows, anchor.as_deref(), &anchor_name);
        ui.add_space(12.0);
        // The editor ribbon's own playhead group: Follow (amber while suspended), Centre, Return
        // on stop, on the shared preferences.
        crate::transport::playhead_group_compact(ui, app, follow, true);
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Read-only: hits can't be placed here").size(11.0).color(p.muted));
        for (volume, text) in LEGEND {
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(rect, crate::theme::RADIUS_MARK, crate::timeline::overview_colour(volume));
            ui.label(egui::RichText::new(text).size(11.0).color(p.secondary));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(rect, crate::theme::RADIUS_MARK, rows::KIAI);
        ui.label(egui::RichText::new("Kiai").size(11.0).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let selected = st.selected.as_ref().and_then(|s| app.mapset_overview().rows.iter().find(|r| &r.path == s));
            let can = selected.is_some_and(openable);
            if ui
                .add_enabled(can, egui::Button::new("Open in editor"))
                .on_hover_text("Open the selected difficulty in the editor (Enter)")
                .on_disabled_hover_text(if selected.is_some() {
                    "This difficulty could not be read, so it can't be opened"
                } else {
                    "Select a difficulty first"
                })
                .clicked()
                && let Some(row) = selected
            {
                ask = Some(Ask::Open { path: row.path.clone(), ms: app.visual_position_ms() });
            }
            let mut zoom = st.view.zoom;
            ui.spacing_mut().slider_width = 80.0;
            ui.label(egui::RichText::new(format!("{zoom:.1}×")).size(11.0).color(p.secondary));
            let slider = ui.add(egui::Slider::new(&mut zoom, view::MIN_ZOOM..=view::MAX_ZOOM).text("Zoom").show_value(false));
            if slider.changed() {
                st.view.set_zoom(zoom);
            }
            // A focused slider would take Up/Down/Enter from the screen's own keys (§ 8.1 C1).
            if slider.has_focus() {
                slider.surrender_focus();
            }
            // The volume curve controls stay on this row only when they clear the legend.
            inline = ui.available_width() >= st.vol_controls_w + ui.spacing().item_spacing.x;
            if inline && let Some(a) = volume_controls(ui, app, st) {
                ask = Some(a);
            }
        });
    });
    let app: &Application = app;
    let ov = app.mapset_overview();
    let selected = st.selected.as_ref().and_then(|s| ov.rows.iter().find(|r| &r.path == s));
    if !inline {
        ui.horizontal(|ui| {
            ui.set_height(28.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(a) = volume_controls(ui, app, st) {
                    ask = Some(a);
                }
            });
        });
    }
    if ov.rows.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if app.mapset_overview_in_flight() {
                ui.spinner();
            }
            ui.label(egui::RichText::new("Reading difficulties…").color(p.muted));
        });
        return (ask, Vec::new());
    }
    let duration = tex.duration(app, ov.revision);
    let playhead = app.visual_position_ms();
    egui::Panel::bottom("overview-info").exact_size(INFO_H).frame(egui::Frame::new().fill(p.hover).inner_margin(egui::Margin::symmetric(12, 0))).show(
        ui,
        |ui| {
            ui.horizontal_centered(|ui| {
                let text =
                    selected.map_or_else(|| "Select a difficulty to see its hits and volume".to_string(), |row| info_text(row, st.hits.sorted(row), playhead));
                ui.label(egui::RichText::new(text).size(11.0).color(p.secondary));
            });
        },
    );
    ask = integrity::findings_panel(ui, app, selected).or(ask);
    // Shift + wheel over the ruler and lanes scrolls the view sideways.
    let lanes = Rect::from_min_max(pos2(ui.max_rect().left() + HEADER_W, ui.cursor().top()), ui.max_rect().max);
    let lane_w = (ui.available_width() - HEADER_W).max(0.0);
    let mut actions = Vec::new();
    // The editor's follow, in the Overview's window (`editor_screen` does the same for the editor).
    let window = st.view.mapping(0.0, lane_w, duration);
    if window.valid() {
        let (start, end) = window.window();
        if let Some(ms) = follow.sync_and_scroll(
            app.preferences().follow,
            app.is_playing(),
            app.playhead_seek_revision(),
            start,
            end - start,
            playhead,
            app.preferences().key_preset == "osu!",
        ) {
            st.view.scroll_to_ms(ms, duration);
        }
    }
    if let Some(ms) = jumped_ms {
        let span_ms = st.view.span() * duration;
        st.view.scroll_to_ms(ms - span_ms / 2.0, duration);
    }
    if ui.rect_contains_pointer(lanes) {
        let vertical = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::MouseWheel { delta, modifiers, .. } if (modifiers.ctrl || modifiers.command) && modifiers.shift => Some(delta.y + delta.x),
                _ => None,
            })
        });
        let wheel: f32 = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, modifiers, .. } if modifiers.shift || i.modifiers.shift => Some(match unit {
                        egui::MouseWheelUnit::Point => delta.x + delta.y,
                        egui::MouseWheelUnit::Line => (delta.x + delta.y) * 40.0,
                        egui::MouseWheelUnit::Page => (delta.x + delta.y) * lane_w,
                    }),
                    _ => None,
                })
                .sum()
        });
        if let Some(delta) = vertical {
            st.row_height = Some((st.row_height.unwrap_or(ROW_H) + 12. * delta.signum()).clamp(ROW_H, 192.));
            ctx.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        } else if wheel != 0.0 {
            st.view.scroll_by(-wheel, lane_w);
            actions.push(crate::timeline::Action::TimelineInteract);
            ctx.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
    }
    let stale = app.mapset_integrity_stale();
    ask = integrity::master_line(ui, app, &ov.rows, stale).or(ask);
    ui.spacing_mut().item_spacing.y = 0.0;
    let ruler = ruler::show(ui, app, &mut st.view, &mut st.editor_view, &mut st.sections, duration);
    // The empty corner above the lane names stays reachable at narrow widths.
    let area = Rect::from_min_max(pos2(ruler.ruler_band.left() - HEADER_W + 48., ruler.ruler_band.top()), ruler.ruler_band.left_bottom());
    let mut height = st.row_height.unwrap_or(ROW_H);
    {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
        ui.spacing_mut().item_spacing.x = 3.;
        for (dir, label, icon) in [(-1., "Shorter rows", "−"), (1., "Taller rows", "+")] {
            let next = (height + 12. * dir).clamp(ROW_H, 192.);
            let b = ui.add_enabled(next != height, egui::Button::new(icon).min_size(vec2(24., 22.)));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, b.enabled(), label));
            if b.on_hover_text(label).clicked() {
                height = next;
            }
        }
        let reset = ui.button(format!("Rows {height:.0}")).on_hover_text("Reset row height • Ctrl+Shift+wheel to resize");
        if reset.clicked() {
            height = ROW_H;
        }
    }
    st.row_height = Some(height);
    ask = ruler.ask.or(ask);
    actions.extend(ruler.actions);
    let rows_top = ui.cursor().top();
    let grid = ruler::grid_marks(app, &st.editor_view, lane_w);
    let cx = RowCx { app, duration, playhead, anchor: anchor.as_ref(), stars: &ov.stars, grid: &grid, stale };
    st.drawn_hits = 0;
    // The hitsound difficulty stays pinned under the ruler, in the top bar's color, and a thicker
    // divider closes the top bar under it (R-OVX-REGIONS).
    // The pinned row is the integrity master pick (P3-03 S6, M2); Ambiguous or None pins nothing.
    let pick = app.mapset_master();
    let master = ov.rows.iter().find(|r| Some(r.path.as_path()) == pick.path());
    if let Some(diff) = master {
        ask = diff_row(ui, &cx, st, &mut tex, diff, true).or(ask);
        ask = volume_lane::under_row(ui, app, &st.view, &mut st.vol, diff, duration).or(ask);
        let (gap, _) = ui.allocate_exact_size(vec2(ui.available_width(), DIVIDER_H + DIVIDER_GAP), Sense::hover());
        ui.painter().rect_filled(Rect::from_min_size(gap.min, vec2(gap.width(), DIVIDER_H)), 0.0, p.border);
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        for diff in ov.rows.iter().filter(|r| Some(r.path.as_path()) != pick.path()) {
            ask = diff_row(ui, &cx, st, &mut tex, diff, false).or(ask.take());
            ask = volume_lane::under_row(ui, app, &st.view, &mut st.vol, diff, duration).or(ask.take());
        }
    });
    if let Some(band) = ruler.band {
        sections_ui::paint_row_band(ui, band, rows_top, &st.view.mapping(lanes.left(), lane_w, duration));
    }
    let rows = Rect::from_min_max(pos2(ruler.ruler_band.left(), rows_top), pos2(ruler.ruler_band.right(), ui.min_rect().bottom()));
    ruler::paint_over(ui, app, &st.editor_view, ruler.ruler_band, rows, playhead);
    (ask, actions)
}

/// The volume curve controls, right to left: one Undo and Redo pair while any Vol lane is open
/// (P3-05 S6), then Group, Absolute | Relative and "Write volume curves…" (P3-05 S7). Their width
/// is kept so a narrow window puts them on a row of their own, never over the legend.
fn volume_controls(ui: &mut egui::Ui, app: &Application, st: &mut State) -> Option<Ask> {
    let mut ask = None;
    st.vol_controls_w = ui
        .scope(|ui| {
            if let Some(act) = volume_lane::header_buttons(ui, app.volume_curves(), &mut st.vol) {
                ask = Some(Ask::Curve(act));
            }
            ask = volume_header::show(ui, app, !st.vol.open.is_empty()).map(Ask::Volume).or(ask.take());
        })
        .response
        .rect
        .width();
    ask
}

/// What every row of one frame shares.
struct RowCx<'a> {
    app: &'a Application,
    duration: f64,
    playhead: f64,
    anchor: Option<&'a PathBuf>,
    stars: &'a std::collections::HashMap<PathBuf, Option<f64>>,
    /// The editor's lane grid marks for this frame (x from the lane's left).
    grid: &'a [crate::grid::Mark],
    /// The integrity results are being made again (P3-03 S6).
    stale: bool,
}

/// One difficulty row: the header (star badge, name, hit count and mapper, the Master tag) and the
/// region with the difficulty's lanes in miniature. Returns an open.
fn diff_row(ui: &mut egui::Ui, cx: &RowCx<'_>, st: &mut State, tex: &mut rows::State, diff: &DiffSummary, is_master: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    // Not focusable: a focused row draws no ring and would block the screen's keys.
    let (rect, response) = row(ui, st.row_height.unwrap_or(ROW_H), &format!("Overview: {}", diff.version), Sense::CLICK);
    let lane = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top()), rect.max);
    let m = st.view.mapping(lane.left(), lane.width(), cx.duration);
    let painter = ui.painter_at(rect);
    let stars = rounded_stars(cx.stars.get(&diff.path).copied().flatten());
    let (fill, ink) = tier_colors(sr_tier(stars));
    if is_master {
        painter.rect_filled(rect, 0.0, p.ruler);
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, p.warning);
    }
    // The `S` button sits left of the star badge (P3-04 S5).
    let solo = listen::s_button(ui, cx.app, rect, diff, cx.anchor == Some(&diff.path));
    let badge = Rect::from_min_size(pos2(rect.left() + 12.0 + listen::S_SIZE, rect.center().y - 10.0), vec2(46.0, 20.0));
    painter.rect_filled(badge, crate::theme::RADIUS_SMALL, fill);
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        stars.map_or_else(|| "–".to_string(), |s| format!("{s:.2}★")),
        egui::FontId::proportional(11.0),
        ink,
    );
    let text_right = rect.left() + HEADER_W - 8.0;
    let mut name_right = text_right;
    let tag = Rect::from_min_size(pos2(text_right - integrity::BADGE.x, rect.top() + 6.0), integrity::BADGE);
    let checked = cx.app.mapset_row_integrity(&diff.path);
    if is_master {
        painter.rect_filled(tag, crate::theme::RADIUS_SMALL, p.warning);
        painter.text(tag.center(), egui::Align2::CENTER_CENTER, MASTER, crate::theme::semibold(10.0), p.accent_ink);
        name_right = tag.left() - 4.0;
    } else if let Some(badge) = integrity::show_badge(ui, tag, diff, &checked, cx.stale) {
        name_right = tag.left() - 4.0;
        if badge.clicked() {
            st.selected = Some(diff.path.clone());
        }
    }
    let clip = |right: f32| painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(right, rect.bottom())).intersect(painter.clip_rect()));
    clip(name_right).text(pos2(badge.right() + 6.0, rect.top() + 14.0), egui::Align2::LEFT_CENTER, diff.version.clone(), crate::theme::semibold(12.0), p.text);
    // The `Vol` toggle (P3-05 S6) at the header's bottom right; the detail line stops before it.
    let detail_right = if volume_lane::supported(diff) { volume_lane::toggle(ui, rect, diff, &mut st.vol).left() - 4.0 } else { text_right };
    // The hit count first, so a long mapper name never hides it (the Master row too).
    clip(detail_right).text(
        pos2(badge.right() + 6.0, rect.bottom() - 14.0),
        egui::Align2::LEFT_CENTER,
        header_detail(diff),
        egui::FontId::proportional(11.0),
        p.secondary,
    );
    let hits = st.hits.sorted(diff);
    match &diff.status {
        RowStatus::Ready => {
            let (region_fill, rim) = if is_master { rows::master_region_colors(&p) } else { region_colors(sr_tier(stars), &p) };
            let rim = egui::Stroke::new(if is_master { rows::MASTER_RIM_W } else { 1.0 }, rim);
            let lane_painter = painter.with_clip_rect(lane.intersect(painter.clip_rect()));
            let inside = paint_region(&lane_painter, lane, &m, region_fill, rim);
            // The editor's grid lines through the row, under the hits.
            crate::grid::paint_lines(&lane_painter, lane, cx.grid, lane.left(), &p);
            // Geometry is independent of the live playhead and the integrity overlay.
            let (mesh, drawn) = tex.mesh(diff, inside, &m, ui.ctx().pixels_per_point(), st.view.zoom, rows::guide_color(&p));
            if !mesh.is_empty() {
                lane_painter.add(egui::Shape::mesh(mesh));
            }
            st.drawn_hits += drawn;
            integrity::paint_markers(&lane_painter, &mut tex.markers, cx.app, diff, &checked, (inside, &m), cx.stale);
        }
        status => {
            crate::grid::paint_lines(&painter, lane, cx.grid, lane.left(), &p);
            painter.text(
                pos2(rect.left() + HEADER_W + 8.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                status_note(status),
                egui::FontId::proportional(11.0),
                p.muted,
            );
        }
    }
    if cx.anchor == Some(&diff.path) {
        painter.rect_stroke(rect.shrink(0.5), 0.0, egui::Stroke::new(1.0, p.secondary), egui::StrokeKind::Inside);
    }
    if st.selected.as_ref() == Some(&diff.path) {
        painter.rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
        if std::mem::take(&mut st.reveal) {
            response.scroll_to_me(None);
        }
    }
    // Hover inspect: the nearest hit within 6 px names its time and volume.
    let near = response
        .hover_pos()
        .filter(|at| at.x >= lane.left() && m.valid())
        .and_then(|at| view::nearest(hits, m.ms_at(at.x), f64::from(view::HOVER_PX) * m.ms_per_px()));
    let response = match near {
        Some(hit) if openable(diff) => {
            response.show_tooltip_text(hover_text(hit));
            response
        }
        _ if openable(diff) => response.on_hover_text(OPEN_HINT),
        _ => response.on_hover_text("Could not read this difficulty, so it can't be opened"),
    };
    if response.clicked() || response.double_clicked() {
        st.selected = Some(diff.path.clone());
    }
    if response.double_clicked() && openable(diff) {
        let ms = response.interact_pointer_pos().filter(|at| lane.contains(*at) && m.valid()).map_or(cx.playhead, |at| m.ms_at(at.x));
        return Some(Ask::Open { path: diff.path.clone(), ms });
    }
    solo
}

/// "1 moment" or "N moments": a time with one or more sounds (build 3 finding 35).
fn moments(count: usize) -> String {
    format!("{count} {}", if count == 1 { "moment" } else { "moments" })
}

/// The header's second line: the moment count, then the mapper.
pub(crate) fn header_detail(diff: &DiffSummary) -> String {
    format!("{} · Mapper: {}", moments(diff.hits.len()), diff.creator)
}

/// The row's region (R-OVX-REGIONS): the song from start to end as a rounded block, `fill` with a
/// `rim` (`region_colors`, `master_region_colors`). Returns the region's inside (the lanes' height).
fn paint_region(painter: &egui::Painter, lane: Rect, m: &view::Mapping, fill: egui::Color32, rim: egui::Stroke) -> Rect {
    let top = lane.top() + REGION_INSET;
    let bottom = lane.bottom() - REGION_INSET;
    // The lanes stay off the rim, so no mark sits on it (the Master rim is 2 px).
    let inside = Rect::from_min_max(pos2(lane.left(), top + rim.width), pos2(lane.right(), bottom - rim.width));
    if !m.valid() {
        return inside;
    }
    let region = Rect::from_min_max(pos2(m.x_of(0.0), top), pos2(m.x_of(m.duration), bottom));
    painter.rect(region, crate::theme::RADIUS_SMALL, fill, rim, egui::StrokeKind::Inside);
    inside
}

/// The header legend: the three `overview_colour` bands (OD3, SD4).
pub(crate) const LEGEND: [(i32, &str); 3] = [(20, "Soft < 45"), (60, "45-74"), (100, "Loud 75+")];
/// The Master row's badge text.
pub(crate) const MASTER: &str = "Master";
const OPEN_HINT: &str = "Double-click to open at this time";

/// The hover readout for one hit: its time, its volume and the open hint.
pub(crate) fn hover_text((ms, volume): (f64, u8)) -> String {
    format!("{} · Volume {volume}%\n{OPEN_HINT}", crate::transport::clock(ms))
}

/// The info strip for the selected row (no HS coverage yet): moment count, average volume, and the
/// volume of the last hit at or before the playhead (plan § 8.3 m1).
pub(crate) fn info_text(row: &DiffSummary, hits: &[(f64, u8)], playhead: f64) -> String {
    let percent = |v: Option<u32>| v.map_or_else(|| "–".to_string(), |v| format!("{v}%"));
    format!(
        "{}: {} · Average volume {} · Volume at playhead {}",
        row.version,
        moments(hits.len()),
        percent(view::average_volume(hits)),
        percent(view::volume_at(hits, playhead).map(u32::from)),
    )
}

/// Allocates one full-width row and names it for screen readers.
fn row(ui: &mut egui::Ui, height: f32, label: &str, sense: Sense) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    (rect, response)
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
}
