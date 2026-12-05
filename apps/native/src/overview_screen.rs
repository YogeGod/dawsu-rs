//! The Overview screen (P3-02b SCR-1a): every difficulty of the open mapset as one read-only row,
//! shown in place of the editor body. Opening a mapset lands here (preference
//! `open_mapset_in_overview`); double-click, Enter or "Open in editor" opens a row in the editor.
//!
//! Nothing here edits: the screen has its own key path (plan § 8.1 C1) and the rows only select,
//! open and seek. The row textures are in `rows`.

pub(crate) mod rows;

use crate::Native;
use rows::{paint_texture, status_note, tier_colors};
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, rounded_stars, sr_tier};
use eframe::egui::{self, Rect, Sense, pos2, vec2};
use std::path::{Path, PathBuf};

/// The free key that goes between the Overview and the editor (no default keymap binding).
pub(crate) const SHORTCUT: egui::Key = egui::Key::F2;
/// Fixed header column (plan § 3.2).
const HEADER_W: f32 = 220.0;
const SONG_H: f32 = 40.0;
const ROW_H: f32 = 32.0;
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
    Open { path: PathBuf, ms: f64 },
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
            crate::toasts::show(crate::toasts::Input { tone: "warning", title: "Busy".into(), body: "Wait for the current job to finish, then open the difficulty again.".into(), ..Default::default() });
            self.overview.pending = None;
            return;
        }
        self.overview.pending = Some(PendingOpen { path: path.clone(), ms });
        self.overview.idle = 0;
        self.app.request_open(path);
    }

    /// The Overview's keys (§ 8.1 C1): Up/Down select, Enter opens, and only the Space, Save,
    /// Open and Help commands of the keymap run. Nothing else reaches the editor's keymap.
    pub(crate) fn overview_keys(&mut self, ctx: &egui::Context) -> Option<Ask> {
        let ov = self.app.mapset_overview();
        let paths: Vec<PathBuf> = ov.rows.iter().map(|r| r.path.clone()).collect();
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
        }
        let mut ask = None;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            && let Some(row) = self.overview.selected.as_ref().and_then(|s| ov.rows.iter().find(|r| &r.path == s)).filter(|r| openable(r))
        {
            ask = Some(Ask::Open { path: row.path.clone(), ms: self.app.visual_position_ms() });
        }
        let presses: Vec<_> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => crate::input::chord(*key, *modifiers),
            _ => None,
        }).collect());
        for chord in presses {
            let safe = self.app.keymap().commands_for(chord.combination()).any(|id| matches!(id, "play" | "stop" | "save" | "open" | "help" | "importOsz"));
            if safe {
                self.app.key(chord);
            }
        }
        ask
    }

    /// Draws the screen in the central panel and runs its asks.
    pub(crate) fn show_overview(&mut self, ui: &mut egui::Ui, keys: Option<Ask>) {
        let asked = egui::CentralPanel::default().frame(egui::Frame::new().fill(crate::theme::palette().canvas)).show(ui, |ui| show(ui, &self.app, &mut self.overview)).inner;
        if let Some(Ask::Open { path, ms }) = asked.or(keys) {
            self.overview_open(path, ms);
        }
    }
}

/// Unreadable rows never open; every other row does (unsupported modes open like the diff strip).
fn openable(row: &DiffSummary) -> bool {
    !matches!(row.status, RowStatus::Unreadable { .. })
}

/// The screen: header (Listening to, legend, Open in editor), Song row, Master row, difficulty rows.
pub(crate) fn show(ui: &mut egui::Ui, app: &Application, st: &mut State) -> Option<Ask> {
    let ctx = ui.ctx().clone();
    let shared = rows::state(&ctx);
    let mut tex = shared.lock().unwrap_or_else(|e| e.into_inner());
    tex.schedule_repaints(&ctx, app);
    let p = crate::theme::palette();
    let ov = app.mapset_overview().clone();
    tex.prune(&ov);
    let anchor = app.document().map(|d| d.path.clone());
    let anchor_name = ov.rows.iter().find(|r| Some(&r.path) == anchor.as_ref()).map_or_else(|| anchor.as_ref().and_then(|a| a.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), |r| r.version.clone());
    let selected = st.selected.as_ref().and_then(|s| ov.rows.iter().find(|r| &r.path == s));
    let mut ask = None;
    ui.horizontal(|ui| {
        ui.set_height(32.0);
        ui.add_space(8.0);
        ui.label(egui::RichText::new(format!("Listening to: All: {anchor_name}")).size(12.0).color(p.text));
        ui.add_space(16.0);
        ui.label(egui::RichText::new("Read-only: hits can't be placed here").size(11.0).color(p.muted));
        for (volume, text) in [(20, "Soft < 45"), (60, "45-74"), (100, "Loud 75+")] {
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, crate::timeline::overview_colour(volume));
            ui.label(egui::RichText::new(text).size(11.0).color(p.secondary));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgba_unmultiplied(0xff, 0xaa, 0x28, 96));
        ui.label(egui::RichText::new("Kiai").size(11.0).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let can = selected.is_some_and(openable);
            if ui.add_enabled(can, egui::Button::new("Open in editor")).on_hover_text("Open the selected difficulty in the editor (Enter)").on_disabled_hover_text("Select a difficulty first").clicked()
                && let Some(row) = selected
            {
                ask = Some(Ask::Open { path: row.path.clone(), ms: app.visual_position_ms() });
            }
        });
    });
    if ov.rows.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if app.mapset_overview_in_flight() {
                ui.spinner();
            }
            ui.label(egui::RichText::new("Reading difficulties…").color(p.muted));
        });
        return ask;
    }
    let duration = tex.duration(app, ov.revision);
    let playhead = app.visual_position_ms();
    let master = ov.rows.iter().position(|r| r.is_hs);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let song = tex.song_texture(&ctx, app, &ov.song, duration);
        let (rect, _) = row(ui, SONG_H, "Overview: Song", Sense::hover());
        let painter = ui.painter_at(rect);
        painter.text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, "Song", egui::FontId::proportional(12.0), p.text);
        paint_texture(&painter, rect, HEADER_W, song);
        paint_playhead(&painter, rect, playhead, duration);
        for (i, diff) in ov.rows.iter().enumerate() {
            // Not focusable: a focused row draws no ring and would block the screen's keys.
            let (rect, response) = row(ui, ROW_H, &format!("Overview: {}", diff.version), Sense::CLICK);
            let painter = ui.painter_at(rect);
            let is_master = master == Some(i);
            if is_master {
                painter.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, p.warning);
            }
            let stars = rounded_stars(ov.stars.get(&diff.path).copied().flatten());
            let badge = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), vec2(46.0, rect.height() - 12.0));
            let (fill, ink) = tier_colors(sr_tier(stars));
            painter.rect_filled(badge, 3.0, fill);
            painter.text(badge.center(), egui::Align2::CENTER_CENTER, stars.map_or_else(|| "–".to_string(), |s| format!("{s:.2}★")), egui::FontId::proportional(11.0), ink);
            let header = painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.left() + HEADER_W, rect.bottom())).intersect(painter.clip_rect()));
            let name = if is_master { format!("{} · Master", diff.version) } else { diff.version.clone() };
            header.text(pos2(badge.right() + 6.0, rect.top() + 9.0), egui::Align2::LEFT_CENTER, name, crate::theme::semibold(12.0), p.text);
            header.text(pos2(badge.right() + 6.0, rect.bottom() - 9.0), egui::Align2::LEFT_CENTER, format!("Mapper: {} · {} hits", diff.creator, diff.hits.len()), egui::FontId::proportional(11.0), p.secondary);
            match &diff.status {
                RowStatus::Ready => {
                    let id = tex.textures.sync_row(&ctx, diff, duration);
                    paint_texture(&painter, rect, HEADER_W, id);
                }
                status => {
                    painter.text(pos2(rect.left() + HEADER_W + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, status_note(status), egui::FontId::proportional(11.0), p.muted);
                }
            }
            paint_playhead(&painter, rect, playhead, duration);
            if anchor.as_ref() == Some(&diff.path) {
                painter.rect_stroke(rect.shrink(0.5), 0.0, egui::Stroke::new(1.0, p.secondary), egui::StrokeKind::Inside);
            }
            if st.selected.as_ref() == Some(&diff.path) {
                painter.rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
            }
            let response = if openable(diff) {
                response.on_hover_text("Double-click to open at this time")
            } else {
                response.on_hover_text("Could not read this difficulty, so it can't be opened")
            };
            if response.clicked() || response.double_clicked() {
                st.selected = Some(diff.path.clone());
            }
            if response.double_clicked() && openable(diff) {
                let lane = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top()), rect.max);
                let ms = response.interact_pointer_pos().filter(|at| lane.contains(*at) && lane.width() > 0.0).map_or(playhead, |at| f64::from((at.x - lane.left()) / lane.width()) * duration);
                ask = Some(Ask::Open { path: diff.path.clone(), ms });
            }
        }
    });
    ask
}

/// Allocates one full-width row and names it for screen readers.
fn row(ui: &mut egui::Ui, height: f32, label: &str, sense: Sense) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    (rect, response)
}

/// The 1 px playhead over a row's time area.
fn paint_playhead(painter: &egui::Painter, rect: Rect, playhead: f64, duration: f64) {
    let lane = Rect::from_min_max(pos2(rect.left() + HEADER_W, rect.top()), rect.max);
    if duration > 0.0 && lane.width() > 0.0 {
        let x = lane.left() + (playhead / duration).clamp(0.0, 1.0) as f32 * lane.width();
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], egui::Stroke::new(1.0, crate::theme::palette().playhead));
    }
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
