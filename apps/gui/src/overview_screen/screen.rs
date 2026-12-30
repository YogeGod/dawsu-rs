//! One frame of the Overview: `map_scene::layout` places the parts, this file fills them.

use super::row::{self, Cx, Place, info_text};
use super::{Ask, ROW_TALLEST, State, UNFOLD_S, bar, differences, integrity, is_still, openable, picture, rows, ruler, sections_ui, strip, view, volume_lane};
use crate::map_scene::background::Picture;
use crate::map_scene::first_click::FirstClick;
use crate::map_scene::layout::{self, Inputs, Layout, RowIn};
use crate::map_scene::paint::{self, INSET};
use crate::theme::{self, Palette};
use crate::timeline::Action;
use dawsu_application::Application;
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_peek::map_progress;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, pos2, vec2};
use std::path::PathBuf;

/// The main row stays at the top while the others scroll, unless it takes more of the list than
/// this.
const PINNED_SHARE: f32 = 0.45;

/// Draws the screen. Returns its ask and the editor's ruler actions; `follow` is the editor's
/// playhead follow, with the editor's own buttons in the bar (they only change preferences, never
/// the map).
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    st: &mut State,
    follow: &mut crate::follow_ui::FollowState,
    jumped_ms: Option<f64>,
    background: &Picture,
) -> (Option<Ask>, Vec<Action>) {
    let ctx = ui.ctx().clone();
    let p = theme::palette();
    let shared = rows::state(&ctx);
    let mut tex = shared.lock().unwrap_or_else(|e| e.into_inner());
    tex.schedule_repaints(&ctx, app);
    let ov = app.mapset_overview();
    tex.prune(ov);
    st.hits.retain(|path| ov.rows.iter().any(|r| &r.path == path));
    volume_lane::retain(&mut st.vol, |path| ov.rows.iter().any(|r| r.path == path));
    st.read_song(app);
    let anchor = app.document().map(|d| d.path.clone());
    let title = st.song.as_ref().map(|(_, song)| song.title.clone()).unwrap_or_default();
    let area = ui.max_rect();
    if ov.rows.is_empty() {
        let bar_rect = Rect::from_min_size(area.min, vec2(area.width(), layout::BAR_H));
        let ask = bar::show(&mut part(ui, "bar", bar_rect), app, st, follow, &title, anchor.as_deref());
        let mut below = part(ui, "reading", Rect::from_min_max(pos2(area.left() + INSET, bar_rect.bottom() + INSET), area.max));
        below.horizontal(|ui| {
            if app.mapset_overview_in_flight() {
                ui.spinner();
            }
            ui.label(egui::RichText::new("Reading difficulties…").color(p.muted));
        });
        return (ask, Vec::new());
    }
    let still = is_still(ui, app);
    let length = song_length(st, app, tex.duration(app, ov.revision));
    let duration = eased_length(&ctx, app, length.ms, still);
    st.duration = duration;
    if st.progress.as_ref().is_none_or(|(revision, _)| *revision != ov.revision) {
        st.progress = Some((ov.revision, map_progress(&ov.rows)));
    }
    let glided = st.play_glide(ui, still);
    // The rows in screen order: the main difficulty first (P3-03 S6), as the keys go through them.
    let pick = app.mapset_master();
    let is_main = |row: &DiffSummary| Some(row.path.as_path()) == pick.path();
    let order: Vec<usize> = {
        let (main, others): (Vec<usize>, Vec<usize>) = (0..ov.rows.len()).partition(|&i| is_main(&ov.rows[i]));
        main.into_iter().chain(others).collect()
    };
    let selected = st.selected.as_ref().and_then(|s| ov.rows.iter().find(|r| &r.path == s)).cloned();
    let listed = selected.as_ref().filter(|row| st.differences.open && !is_main(row));
    let motion = |id: &str, on: bool| ease(ctx.animate_bool_with_time(egui::Id::unique(("overview", id)), on, if still { 0.0 } else { UNFOLD_S }));
    let volume = motion("volume", st.vol.on);
    let (side, strip_out) = (motion("side", listed.is_some()), motion("strip", st.view_target().zoom > 1.001 || st.strip_drag.is_some()));
    let unfolds: Vec<RowIn> = order
        .iter()
        .map(|&i| {
            let row = &ov.rows[i];
            let id = egui::Id::unique(("overview-unfold", &row.path));
            let on = st.selected.as_ref() == Some(&row.path);
            let open = ease(ctx.animate_bool_with_time(id, on, if still { 0.0 } else { UNFOLD_S }));
            let integrity = app.mapset_row_integrity(&row.path);
            let compared = integrity.report().map(|r| (r, app.mapset_row_integrity_rev(&row.path)));
            let lanes = if open > 0.0 { tex.marks(row, compared).names.len() } else { 0 };
            RowIn { lanes, open, volume: if volume_lane::supported(row) { volume } else { 0.0 } }
        })
        .collect();
    let names_w = layout::names_width(area.width());
    st.sections_h = ruler::sections_h(app, &mut st.sections);
    let l = layout::layout(
        1.0,
        &Inputs {
            list: area,
            overview: area,
            names_w: [names_w; 2],
            list_picture_h: layout::PICTURE_H,
            rows: &unfolds,
            row_height: st.row_height,
            sections_h: st.sections_h,
            strip: strip_out,
            side_w: side * differences::WIDTH,
            slot_h: 0.0,
        },
    );
    let tops: Vec<(&std::path::Path, f32)> = order.iter().zip(&l.rows).map(|(&i, row)| (ov.rows[i].path.as_path(), row.y)).collect();
    let offsets = st.slide.offsets(&tops, ui.input(|i| i.time), still);
    let sliding = offsets.iter().any(|o| *o != 0.0);
    if sliding {
        ctx.request_repaint();
    }
    let between = |v: f32| v > 0.0 && v < 1.0;
    let moving = glided || sliding || between(side) || between(strip_out) || between(volume) || unfolds.iter().any(|r| between(r.open));

    let mut ask = bar::show(&mut part(ui, "bar", l.bar), app, st, follow, &title, anchor.as_deref());
    let app: &Application = app;
    let ov = app.mapset_overview();
    let stale = app.mapset_integrity_stale();
    let playhead = app.visual_position_ms();
    let progress = st.progress.as_ref().map(|(_, progress)| progress.clone()).unwrap_or_default();
    if let Some((key, mut song)) = st.song.take() {
        song.length = length;
        ask = picture::show(ui, app, l.picture, &song, background, &progress, (playhead, stale, st.selected.as_deref()), &p).or(ask);
        st.song = Some((key, song));
    }
    let mut actions = Vec::new();
    move_view(ui, app, st, follow, jumped_ms, &l, playhead, &mut actions);
    if l.strip.height() > 1.0 {
        let row = ov.rows.iter().find(|r| is_main(r)).or(selected.as_ref()).unwrap_or(&ov.rows[0]);
        if strip::show(ui, l.strip, l.names_w, (st.hits.sorted(row), duration), &mut st.view, &mut st.strip_drag, &p) {
            st.glide = None;
            actions.push(Action::TimelineInteract);
        }
    }
    // The ruler, with the row count and the main difficulty beside it.
    let before = st.view;
    let mut ruler_ui = part(ui, "ruler", l.ruler);
    let ruler = ruler::show(&mut ruler_ui, l.names_w, app, &mut st.view, &mut st.editor_view, &mut st.sections, duration);
    if st.view != before {
        st.glide = None;
    }
    ask = ruler.ask.or(ask);
    actions.extend(ruler.actions);
    ask = ruler_names(ui, app, &ov.rows, &l, &p).or(ask);
    let m = st.view.mapping(l.time_left(), l.rows_view.right() - l.time_left(), duration);
    let grid = ruler::grid_marks(app, &st.editor_view, m.width);
    if let Some(ms) = song_row(ui, app, st, &l, &m, &grid, &p) {
        actions.push(Action::Seek(ms));
    }

    // The difficulties. The last one drawn is on top: the main one, which the others scroll under.
    st.drawn_hits = 0;
    st.places.clear();
    st.drawn_at = Some((m, area));
    ui.painter().rect_filled(Rect::from_min_max(l.rows_view.min, pos2(l.time_left(), l.rows_view.bottom())), 0.0, p.panel);
    let cx = Cx { app, p, names_w: l.names_w, duration, playhead, anchor, stars: &ov.stars, grid: &grid, progress: &progress, stale, still: !moving };
    let mut list = egui::ScrollArea::vertical().id_salt("overview-rows").auto_shrink(false);
    let is_pinned = |row: &DiffSummary, h: f32| is_main(row) && h < l.rows_view.height() * PINNED_SHARE;
    let mut reveal_at = None;
    if st.reveal
        && let Some(i) = order.iter().position(|&i| st.selected.as_ref() == Some(&ov.rows[i].path))
    {
        let pinned = if i > 0 && is_pinned(&ov.rows[order[0]], l.rows[0].h) { l.rows[0].h } else { 0.0 };
        let (top, bottom, height) = (l.rows[i].y - pinned, l.rows[i].y + l.rows[i].h, l.rows_view.height());
        // A row that does not fit under the main one shows its top.
        let offset = if top < st.scrolled { top } else { st.scrolled.max(bottom - height).min(top) };
        let offset = offset.clamp(0.0, (l.rows_h - height).max(0.0));
        reveal_at = Some(offset);
        list = list.vertical_scroll_offset(offset);
    }
    let unfolding = order.iter().zip(&unfolds).any(|(&i, r)| r.open != f32::from(u8::from(st.selected.as_ref() == Some(&ov.rows[i].path))));
    let second = FirstClick::second(ui, &mut st.first_click);
    let shown = (st.vol.on, st.differences.open, st.differences.chosen.clone(), st.selected.clone());
    let mut scrolled = 0.0;
    list.show_viewport(&mut part(ui, "rows", l.rows_view), |ui, viewport| {
        scrolled = viewport.min.y;
        ui.set_height(l.rows_h);
        ui.set_width(ui.available_width());
        for i in (0..order.len()).rev() {
            let row = &ov.rows[order[i]];
            let mut rect = l.row(i, viewport.min.y).translate(vec2(0.0, offsets[i]));
            if is_pinned(row, rect.height()) {
                rect = rect.translate(vec2(0.0, (l.rows_view.top() - rect.top()).max(0.0)));
            }
            if rect.intersects(l.rows_view) {
                let place = Place { rect, volume_h: l.rows[i].volume_h, open: unfolds[i].open };
                let lanes = pos2(l.time_left(), rect.top() + 3.0)..=pos2(rect.right(), rect.bottom() - place.volume_h - 3.0);
                st.places.push((row.path.clone(), Rect::from_min_max(*lanes.start(), *lanes.end())));
                ask = row::show(ui, &cx, st, &mut tex, row, place, is_main(row)).or(ask.take());
            }
        }
    });
    st.scrolled = scrolled;
    // The rows can still move while the mapset is read. The wheel ends it.
    let on_its_way = unfolding || app.mapset_overview_in_flight() || reveal_at.is_some_and(|at| (at - scrolled).abs() > 1.0);
    st.reveal &= on_its_way && ui.input(|i| i.smooth_scroll_delta.y == 0.0);
    if !ui.input(|i| i.pointer.any_down()) {
        // A drag whose lane went away never saw the button come up.
        st.vol.drag = None;
    }

    // Over the rows: the hovered section, the editor's cycle and playhead, and where you stopped.
    let rows_bottom = (l.rows_view.top() + l.rows_h - st.scrolled).min(l.rows_view.bottom());
    if let Some(band) = ruler.band {
        sections_ui::paint_row_band(ui.painter(), band, (l.song.top(), rows_bottom), &m);
    }
    let lanes = Rect::from_min_max(pos2(l.time_left(), l.song.top()), pos2(l.rows_view.right(), rows_bottom));
    let over = part(ui, "over", Rect::from_min_max(pos2(l.time_left(), l.ruler.top()), lanes.max));
    if let Some(ms) = cx.anchor.is_some().then(|| ov.rows.iter().find_map(|row| row::stopped_at(&progress, row))).flatten() {
        stopped_flag(&over, ruler.ruler_band, lanes, m.x_of(ms), &p);
    }
    ruler::paint_over(&over, app, &st.editor_view, ruler.ruler_band, lanes, playhead);
    if let Some(row) = listed.filter(|_| l.side.width() > 40.0) {
        let sections = st.sections.get(app).to_vec();
        ask = differences::show(ui, l.side, app, &mut st.differences, &sections, row, playhead).or(ask);
    }
    if let Some(first) = second {
        // Nothing that slid under the pointer takes this click, and it opens the time first clicked.
        (st.vol.on, st.differences.open, st.differences.chosen, st.selected) = shown;
        let row = ov.rows.iter().find(|row| row.path == first.path);
        ask = row.filter(|row| openable(row)).map(|row| Ask::Open { path: row.path.clone(), ms: first.ms.unwrap_or(playhead) });
        st.selected = row.map(|row| row.path.clone()).or(st.selected.take());
    }
    let sign = info(ui, app, st, selected.as_ref(), l.info, playhead, &p);
    (sign.or(ask), actions)
}

/// How long the song is: what the song list had read while it loads, then the song itself. Without
/// either it is a guess from the last hitsound.
fn song_length(st: &mut State, app: &Application, known: f64) -> paint::Length {
    st.length_hint = st.length_hint.filter(|_| app.is_song_loading());
    st.length_hint.unwrap_or(paint::Length { ms: known, guessed: app.is_song_loading() || app.active_waveform().is_empty() })
}

/// The song length the rows are drawn against. A new one eases in, so the marks glide to their new
/// places instead of jumping (the song is read after the difficulties).
fn eased_length(ctx: &egui::Context, app: &Application, to: f64, still: bool) -> f64 {
    let id = egui::Id::unique(("overview-song-length", app.document().map(|d| &d.path)));
    let now = f64::from(ctx.animate_value_with_time(id, to as f32, if still { 0.0 } else { UNFOLD_S }));
    if (now - to).abs() < 1.0 { to } else { now }
}

/// A child `Ui` for one part of the screen, cut to it.
fn part(ui: &mut egui::Ui, id: &str, rect: Rect) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("overview-part", id)).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

fn ease(t: f32) -> f32 {
    egui::emath::easing::cubic_out(t)
}

/// Moves the view with the playhead (the editor's follow), a jump, and the wheel: Shift scrolls
/// along the song, Ctrl zooms at the pointer, Ctrl+Shift makes the rows taller or shorter.
#[expect(clippy::too_many_arguments, reason = "everything that moves the view in one frame")]
fn move_view(
    ui: &egui::Ui,
    app: &Application,
    st: &mut State,
    follow: &mut crate::follow_ui::FollowState,
    jumped_ms: Option<f64>,
    l: &Layout,
    playhead: f64,
    actions: &mut Vec<Action>,
) {
    let (duration, width) = (st.duration, l.rows_view.right() - l.time_left());
    let window = st.view.mapping(0.0, width, duration);
    if window.valid() {
        let (start, end) = window.window();
        let osu = app.preferences().key_preset == "osu!";
        let follows = app.preferences().follow;
        if let Some(ms) = follow.sync_and_scroll(follows, app.is_playing(), app.playhead_seek_revision(), start, end - start, playhead, osu) {
            st.view.scroll_to_ms(ms, duration);
        }
    }
    if let Some(ms) = jumped_ms {
        st.glide = None;
        st.view.scroll_to_ms(ms - st.view.span() * duration / 2.0, duration);
    }
    let lanes = Rect::from_min_max(pos2(l.time_left(), l.strip.top()), l.rows_view.max);
    let Some(at) = ui.ctx().pointer_latest_pos().filter(|at| lanes.contains(*at) && ui.rect_contains_pointer(lanes)) else { return };
    let mut used = false;
    let events = ui.input(|i| i.events.clone());
    for event in &events {
        let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
        let modifiers = *modifiers | ui.input(|i| i.modifiers);
        let (turn, page) = (delta.x + delta.y, crate::timeline::wheel_px(*unit, width).0);
        if turn == 0.0 {
            continue;
        }
        match (modifiers.ctrl || modifiers.command, modifiers.shift) {
            (true, true) => {
                let height = st.row_height.unwrap_or_else(|| l.rows.iter().map(|r| r.h).fold(layout::ROW_MAX, f32::min));
                st.row_height = Some((height + 12.0 * turn.signum()).clamp(layout::ROW_MIN, ROW_TALLEST));
            }
            (true, false) => {
                st.glide = None;
                st.view.zoom_at((turn * page / 200.0).clamp(-1.0, 1.0).exp(), f64::from((at.x - l.time_left()) / width));
                actions.push(Action::TimelineInteract);
            }
            (false, true) => {
                st.glide = None;
                st.view.scroll_by(-turn * page, width);
                actions.push(Action::TimelineInteract);
            }
            (false, false) => continue,
        }
        used = true;
    }
    if used {
        // The list under the pointer must not scroll too.
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
}

/// Beside the ruler: how many difficulties there are, and which one is the main one.
fn ruler_names(ui: &mut egui::Ui, app: &Application, all: &[DiffSummary], l: &Layout, p: &Palette) -> Option<Ask> {
    let rect = Rect::from_min_size(l.ruler.min, vec2(l.names_w, crate::timeline::RULER_H));
    let count = if all.len() == 1 { "1 difficulty".to_string() } else { format!("{} difficulties", all.len()) };
    ui.painter().text(pos2(rect.left() + INSET, rect.center().y), Align2::LEFT_CENTER, count, theme::semibold(13.0), p.text);
    if l.ruler.height() > rect.height() + 4.0 {
        let y = (rect.bottom() + l.ruler.bottom()) * 0.5;
        ui.painter().text(pos2(rect.left() + INSET, y), Align2::LEFT_CENTER, "Sections", FontId::proportional(12.0), p.muted);
    }
    let picker = Rect::from_min_max(pos2(rect.left() + 118.0, rect.top()), rect.max - vec2(10.0, 0.0));
    let mut ui = part(ui, "main-picker", picker);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| integrity::main_picker(ui, app, all)).inner
}

/// The song's waveform. A click moves the playhead there.
fn song_row(ui: &egui::Ui, app: &Application, st: &mut State, l: &Layout, m: &view::Mapping, grid: &[crate::grid::Mark], p: &Palette) -> Option<f64> {
    let rect = l.song;
    let response = ui.interact(rect, egui::Id::unique("overview-song"), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, SONG));
    let painter = ui.painter_at(rect);
    let lane = Rect::from_min_max(pos2(l.time_left(), rect.top()), rect.max);
    painter.rect_filled(rect, 0.0, p.panel);
    painter.rect_filled(lane, 0.0, p.canvas.lerp_to_gamma(p.teal, 0.09));
    crate::chrome::draw(ui, "AudioWaveform", pos2(rect.left() + INSET + 8.0, rect.center().y), 16.0, p.teal);
    painter.text(pos2(rect.left() + INSET + 25.0, rect.center().y), Align2::LEFT_CENTER, SONG, theme::semibold(14.0), p.text);
    crate::grid::paint_lines(&painter, lane, grid, lane.left(), p);
    if !m.valid() {
        return None;
    }
    if app.active_waveform().is_empty() {
        let text = if app.is_song_loading() { "Reading the song…" } else { "The song could not be read" };
        painter.text(pos2(lane.left() + 12.0, lane.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.0), p.muted);
    } else {
        let wave = lane.shrink2(vec2(0.0, 4.0));
        let slot = &mut st.editor_view.cache.wave_mipmap;
        crate::timeline_paint::paint_song_row_wave(
            &painter,
            wave,
            (lane.left(), lane.width()),
            (m.window().0, m.ms_per_px(), m.duration),
            true,
            app,
            slot,
            p.error,
        );
    }
    let clicked = response.clicked();
    let at = response.interact_pointer_pos().filter(|at| clicked && lane.contains(*at));
    response.on_hover_text("Click to move the playhead");
    at.map(|at| m.ms_at(at.x))
}

pub(crate) const SONG: &str = "Song";
/// The flag at the last hitsound of an unfinished mapset.
pub(crate) const STOPPED: &str = "You stopped here";

pub(crate) fn stopped_flag(ui: &egui::Ui, band: Rect, lanes: Rect, x: f32, p: &Palette) {
    if x < band.left() || x > band.right() {
        return;
    }
    let painter = ui.painter();
    painter.vline(x, band.bottom()..=lanes.bottom(), Stroke::new(1.0, p.accent.gamma_multiply(0.55)));
    let text = painter.layout_no_wrap(STOPPED.to_owned(), FontId::proportional(12.0), p.accent_ink);
    let size = text.size() + vec2(12.0, 3.0);
    let left = if x + size.x <= band.right() { x } else { x - size.x };
    let flag = Rect::from_min_size(pos2(left, lanes.top()), size);
    painter.rect_filled(flag, theme::RADIUS_MARK, p.accent);
    painter.galley(flag.min + vec2(6.0, 1.5), text, p.accent_ink);
}

/// The line under the rows: the Skin sounds only sign, the selected difficulty's numbers, and the keys.
fn info(ui: &mut egui::Ui, app: &Application, st: &mut State, selected: Option<&DiffSummary>, rect: Rect, playhead: f64, p: &Palette) -> Option<Ask> {
    ui.painter().rect_filled(rect, 0.0, p.chrome);
    let mut ui = part(ui, "info", rect.shrink2(vec2(INSET, 0.0)));
    ui.horizontal_centered(|ui| {
        // First, so that a long difficulty name never pushes it off the screen.
        let off = crate::status::skin_sounds_sign(ui, app);
        let nothing = || "Select a difficulty to see its hits and volume".to_string();
        let text = selected.map_or_else(nothing, |row| info_text(row, st.hits.sorted(row), playhead));
        ui.label(egui::RichText::new(text).size(12.0).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let keys = if st.vol.on { volume_lane::HINT } else { "↑↓ Difficulty · Ctrl+wheel Zoom · Enter Edit · Esc Songs" };
            let width = ui.painter().layout_no_wrap(keys.to_owned(), FontId::proportional(12.0), p.muted).size().x;
            if width + 24.0 < ui.available_width() {
                ui.label(egui::RichText::new(keys).size(12.0).color(p.muted));
            }
        });
        off.then_some(Ask::SkinSoundsOff)
    })
    .inner
}

impl State {
    /// The open document's title line, read again when another map or version of it is open.
    fn read_song(&mut self, app: &Application) {
        let key = app.document().map(|d| (d.path.clone(), app.document_generation()));
        if self.song.as_ref().map(|(k, _)| k) == key.as_ref() {
            return;
        }
        self.song = key.zip(app.document()).map(|(key, d): ((PathBuf, u64), _)| {
            let value = |name: &str| d.file.value("Metadata", name).map(|v| v.trim().to_string()).unwrap_or_default();
            let (title, artist, creator) = (value("Title"), value("Artist"), value("Creator"));
            (key, paint::Song { title, artist, creator, bpm: picture::bpm(app), length: paint::Length::default() })
        });
    }

    /// Moves the view along its glide. `true` while it is under way.
    fn play_glide(&mut self, ui: &egui::Ui, still: bool) -> bool {
        let Some(glide) = self.glide else { return false };
        let now = if still { f64::INFINITY } else { ui.input(|i| i.time) };
        let (view, done) = glide.at(now, self.duration);
        self.view = view;
        if done {
            self.glide = None;
        } else {
            ui.ctx().request_repaint();
        }
        !done
    }
}
