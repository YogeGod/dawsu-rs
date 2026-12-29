//! One difficulty of the Overview: its name and rating with how it compares to the main
//! difficulty, and its hits beside them. The selected row is unfolded: it is taller, names its
//! lanes and has the buttons for that difficulty.

use super::button::{Button, Style};
use super::marks::{Look, lane_centres};
use super::rows::{self, region_colors, status_note};
use super::{Ask, State, integrity, listen, openable, view, volume_header, volume_lane};
use crate::map_scene::first_click::{self, FirstClick};
use crate::map_scene::paint::{self, INSET, Names};
use crate::theme::Palette;
use dawsu_application::Application;
use dawsu_application::mapset_overview::integrity::RowIntegrity;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, rounded_stars, sr_tier};
use dawsu_application::mapset_peek::{MapProgress, MapState};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;

/// The space between a row's edge and its song.
const REGION_INSET: f32 = 3.0;
/// The height of the buttons in the unfolded row.
const BUTTON_H: f32 = 26.0;
const OPEN_HINT: &str = "Double-click to open at this time";

/// What every row of one frame shares.
pub(super) struct Cx<'a> {
    pub(super) app: &'a Application,
    pub(super) p: Palette,
    pub(super) names_w: f32,
    pub(super) duration: f64,
    pub(super) playhead: f64,
    pub(super) anchor: Option<PathBuf>,
    pub(super) stars: &'a HashMap<PathBuf, Option<f64>>,
    /// The editor's lane grid marks for this frame (x from the lane's left).
    pub(super) grid: &'a [crate::grid::Mark],
    pub(super) progress: &'a MapProgress,
    /// The comparison is being made again (P3-03 S6).
    pub(super) stale: bool,
    /// Nothing moves this frame, so marks sit on whole pixels.
    pub(super) still: bool,
}

/// Where a row stands.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// The whole row, its volume curve included.
    pub(super) rect: Rect,
    pub(super) volume_h: f32,
    /// How far it is unfolded, 0 to 1.
    pub(super) open: f32,
}

/// Draws one row and takes its clicks.
pub(super) fn show(ui: &mut egui::Ui, cx: &Cx<'_>, st: &mut State, tex: &mut rows::State, diff: &DiffSummary, place: Place, is_main: bool) -> Option<Ask> {
    let p = &cx.p;
    let rect = Rect::from_min_max(place.rect.min, pos2(place.rect.right(), place.rect.bottom() - place.volume_h));
    // Not focusable: a focused row draws no ring and would block the screen's keys.
    let response = ui.interact(rect, egui::Id::unique(("overview-row", &diff.path)), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Overview: {}", diff.version)));
    let lane = Rect::from_min_max(pos2(rect.left() + cx.names_w, rect.top()), rect.max);
    let m = st.view.mapping(lane.left(), lane.width(), cx.duration);
    let painter = ui.painter_at(place.rect);
    let is_open = cx.anchor.as_ref() == Some(&diff.path);
    let stars = rounded_stars(cx.stars.get(&diff.path).copied().flatten());
    let tier = sr_tier(stars);
    let integrity = cx.app.mapset_row_integrity(&diff.path);
    let compared = integrity.report().map(|r| (r, cx.app.mapset_row_integrity_rev(&diff.path)));
    let verdict = integrity::verdict(&integrity, cx.stale, p);
    // The names beside the lanes.
    let names = Rect::from_min_max(rect.min, pos2(lane.left(), rect.bottom()));
    let lanes = if place.open > 0.0 { tex.marks(diff, compared).names.clone() } else { Vec::new() };
    let detail = detail(diff, is_main, is_open);
    let note = match &verdict {
        Some(v) => Some((v.text.clone(), crate::schemes::text_on(v.ink, p.control))),
        None => stopped_at(cx.progress, diff).map(|ms| (format!("Up to {}", paint::minutes(ms)), p.secondary)),
    };
    let look = Names { name: &diff.version, detail: &detail, stars, tier, main: is_main, note, lanes: &lanes, open: place.open };
    let places = paint::names(&painter.with_clip_rect(names.intersect(painter.clip_rect())), names, &look, p);
    let mut ask = listen::button(ui, cx.app, places.listen, diff, is_open);
    if let Some(verdict) = &verdict
        && integrity::verdict_response(ui, places.note, diff, verdict).clicked()
    {
        st.selected = Some(diff.path.clone());
        st.differences.open = compared.is_some();
        // The rows move after this click too. A second one here does nothing.
        st.first_click = ui.input(|i| i.pointer.interact_pos()).map(|at| FirstClick::new(ui, PathBuf::new(), at, None));
    }
    // The hits.
    let lane_painter = painter.with_clip_rect(lane.intersect(painter.clip_rect()));
    match &diff.status {
        RowStatus::Ready => {
            let (fill, rim) = if is_main { rows::master_region_colors(p) } else { region_colors(tier, p) };
            let stroke = if is_main { Stroke::new(rows::MASTER_RIM_W, rim) } else { Stroke::new(1.0, rim.gamma_multiply(place.open)) };
            let inside = region(&lane_painter, lane, &m, fill, stroke);
            crate::grid::paint_lines(&lane_painter, lane, cx.grid, lane.left(), p);
            let folded = (2.2 + (st.view.zoom - 1.0) * 0.26).clamp(2.2, 4.0);
            let look = Look {
                pixels_per_point: ui.ctx().pixels_per_point(),
                radius: egui::lerp(folded..=4.4, place.open),
                guide: rows::guide_color(p),
                missing: integrity::faded(rows::mark_on(p.error, fill, p), cx.stale),
                different: integrity::faded(rows::mark_on(p.warning, fill, p), cx.stale),
                dot: p.muted,
                snap: cx.still,
            };
            let curve = st.vol.on.then(|| volume_lane::curve_now(cx.app.volume_curves(), &st.vol, &diff.path)).filter(|c| !c.is_empty());
            let (mesh, drawn) = tex.mesh(diff, compared, inside, &m, &look, curve.as_ref());
            if !mesh.is_empty() {
                lane_painter.add(egui::Shape::mesh(mesh));
            }
            st.drawn_hits += drawn;
            if let Some(curve) = curve.filter(|_| place.open < 0.5 && m.valid()) {
                volume_lane::paint_curve(&lane_painter, &curve, &m, &volume_lane::Axis::of(inside), Stroke::new(1.3, p.secondary.gamma_multiply(0.7)), false);
            }
            if place.open > 0.5 {
                let (lane_h, centre) = lane_centres(inside, lanes.len());
                let fade = (place.open * 2.0 - 1.0).clamp(0.0, 1.0);
                let width = names.right() - places.lanes_left - 12.0;
                paint::lane_names(&painter, names.right(), &lanes, lane_h, width, centre, p.secondary.gamma_multiply(fade));
            }
        }
        status => {
            painter.rect_filled(lane, 0.0, p.canvas);
            crate::grid::paint_lines(&lane_painter, lane, cx.grid, lane.left(), p);
            painter.text(pos2(lane.left() + 12.0, lane.center().y), egui::Align2::LEFT_CENTER, status_note(status), FontId::proportional(12.0), p.muted);
        }
    }
    if place.open > 0.5 {
        let area = Rect::from_min_max(pos2(names.left(), places.names_bottom), pos2(places.lanes_left, names.bottom()));
        if st.selected.as_ref() == Some(&diff.path) {
            // The first step points at the name. Keep the buttons below it dim until their own step.
            let shown = Rect::from_min_max(names.min, pos2(area.right(), area.top() - 4.0)).intersect(ui.clip_rect());
            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::OverviewSelected, shown);
        }
        ask = buttons(ui, cx, st, diff, &integrity, area).or(ask);
    }
    if place.volume_h > 1.0 && volume_lane::supported(diff) {
        ask = volume(ui, cx, st, diff, Rect::from_min_max(pos2(rect.left(), rect.bottom()), place.rect.max), is_main).or(ask);
    }
    let no_stars = stars.is_none() && places.badge.zip(response.hover_pos()).is_some_and(|(badge, at)| badge.contains(at));
    // Hover: the nearest hit within 6 px names its time and volume.
    let near = response
        .hover_pos()
        .filter(|at| at.x >= lane.left() && m.valid())
        .and_then(|at| view::nearest(st.hits.sorted(diff), m.ms_at(at.x), f64::from(view::HOVER_PX) * m.ms_per_px()));
    let response = match near {
        _ if no_stars => response.on_hover_text(paint::no_stars(cx.stars.contains_key(&diff.path))),
        Some(hit) if openable(diff) => {
            response.show_tooltip_text(hover_text(hit));
            response
        }
        _ if openable(diff) => response.on_hover_text(OPEN_HINT),
        _ => response.on_hover_text("Could not read this difficulty, so it can't be opened"),
    };
    if response.clicked() {
        st.selected = Some(diff.path.clone());
        // The rows move after this click: `screen::show` gives the second one to this row.
        let at = response.interact_pointer_pos();
        let ms = at.filter(|at| lane.contains(*at) && m.valid()).map(|at| m.ms_at(at.x));
        if response.double_clicked() && first_click::both_now(ui) && openable(diff) {
            return Some(Ask::Open { path: diff.path.clone(), ms: ms.unwrap_or(cx.playhead) });
        }
        st.first_click = at.map(|at| FirstClick::new(ui, diff.path.clone(), at, ms));
    }
    ask
}

/// "Open in editor" under the name of the unfolded row, "Volume" and "Differences" at its bottom.
/// `area` starts under the name.
fn buttons(ui: &egui::Ui, cx: &Cx<'_>, st: &mut State, diff: &DiffSummary, integrity: &RowIntegrity, area: Rect) -> Option<Ask> {
    let p = &cx.p;
    let id = |what: &str| egui::Id::unique(("overview-row-button", what));
    let mut ask = None;
    let label = format!("Vol: {}", diff.version);
    let on = |on: bool| if on { Style::On } else { Style::Plain };
    let open = Button { enabled: openable(diff), style: Style::Primary, height: BUTTON_H, ..Button::new(OPEN) };
    let volume = Button { label: Some(&label), style: on(st.vol.on), height: BUTTON_H, ..Button::new("Volume") };
    let differences = Button { style: on(st.differences.open), enabled: integrity.report().is_some(), height: BUTTON_H, ..Button::new("Differences") };
    let compared = !matches!(integrity, RowIntegrity::Master);
    let bottom = area.bottom() - 12.0 - BUTTON_H;
    let response = open.show(ui, id("open"), pos2(area.left() + INSET, area.top() + 2.0), p);
    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::OverviewOpen, response.rect.intersect(ui.clip_rect()));
    if response.on_hover_text("Open this difficulty in the editor (Enter)").clicked() {
        ask = Some(Ask::Open { path: diff.path.clone(), ms: cx.playhead });
    }
    let mut x = area.left() + INSET;
    if volume_lane::supported(diff) {
        let tip = if st.vol.on { "Hide the volume curves" } else { "Draw this difficulty's volume" };
        let response = volume.show(ui, id("volume"), pos2(x, bottom), p);
        x = response.rect.right() + 8.0;
        if response.on_hover_text(tip).clicked() {
            st.vol.on = !st.vol.on;
        }
    }
    if compared {
        let tip = match integrity {
            RowIntegrity::Report(_) => "List where this difficulty differs from the main one".to_string(),
            RowIntegrity::NotChecked(why) => format!("Not compared: {why}"),
            RowIntegrity::NoMaster => "Pick a main difficulty first".to_string(),
            _ => integrity::CHECKING.to_string(),
        };
        if differences.show(ui, id("differences"), pos2(x, bottom), p).on_hover_text(tip).clicked() {
            st.differences.open = !st.differences.open;
        }
    }
    ask
}

/// The volume curve under the unfolded row, with the Group switch in its names column.
fn volume(ui: &mut egui::Ui, cx: &Cx<'_>, st: &mut State, diff: &DiffSummary, rect: Rect, is_main: bool) -> Option<Ask> {
    let app = cx.app;
    let mapping = st.view.mapping(rect.left() + cx.names_w, rect.width() - cx.names_w, cx.duration);
    let master = app.mapset_master();
    let main = master.path().filter(|_| !is_main).and_then(|path| app.volume_curves().curve(path));
    let place = volume_lane::Place { rect, names_w: cx.names_w, mapping, hits: st.hits.sorted(diff), main };
    let act = volume_lane::show(ui, app.volume_curves(), &mut st.vol, diff, &place, &|ms, exact| app.snap_playhead_ms(ms, exact));
    let group = volume_header::group_controls(ui, rect.min + vec2(INSET, 31.0), app);
    group.map(Ask::Volume).or(act.map(Ask::Curve))
}

/// When the hitsounds of `diff` stop, if the mapset's hitsounds are unfinished and stop there.
pub(super) fn stopped_at(progress: &MapProgress, diff: &DiffSummary) -> Option<f64> {
    (progress.state == MapState::Unfinished && progress.from.as_ref() == Some(&diff.path)).then_some(progress.last_hitsound_ms).flatten()
}

/// "1 moment" or "N moments": a time with one or more sounds (build 3 finding 35).
pub(super) fn moments(count: usize) -> String {
    format!("{count} {}", if count == 1 { "moment" } else { "moments" })
}

/// A row's second line: the moment count first, so a long mapper name never hides it, then the
/// mapper; the main difficulty says what it is for.
pub(crate) fn detail(diff: &DiffSummary, is_main: bool, is_open: bool) -> String {
    let who = if is_main { "the others copy from this one" } else { &diff.creator };
    format!("{} · {who}{}", moments(diff.hits.len()), if is_open { " · open" } else { "" })
}

/// The row's region (R-OVX-REGIONS): the song from start to end as a rounded block. Returns the
/// lanes' area inside it.
fn region(painter: &egui::Painter, lane: Rect, m: &view::Mapping, fill: Color32, rim: Stroke) -> Rect {
    let (top, bottom) = (lane.top() + REGION_INSET, lane.bottom() - REGION_INSET);
    // The lanes stay off the rim, so no mark sits on it (the main row's rim is wider).
    let inside = Rect::from_min_max(pos2(lane.left(), top + rim.width), pos2(lane.right(), bottom - rim.width));
    if m.valid() {
        let block = Rect::from_min_max(pos2(m.x_of(0.0), top), pos2(m.x_of(m.duration), bottom));
        painter.rect(block, crate::theme::RADIUS_SMALL, fill, rim, egui::StrokeKind::Inside);
    }
    inside
}

/// The unfolded row's main button.
pub(crate) const OPEN: &str = "Open in editor";

/// The hover readout for one hit: its time, its volume and the open hint.
pub(crate) fn hover_text((ms, volume): (f64, u8)) -> String {
    format!("{} · Volume {volume}%\n{OPEN_HINT}", crate::transport::clock(ms))
}

/// The info strip for the selected row: moment count, average volume, and the volume of the last
/// hit at or before the playhead (plan § 8.3 m1).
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
