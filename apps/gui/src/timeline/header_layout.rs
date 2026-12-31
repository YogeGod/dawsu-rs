//! The lane header's row of controls (Tauri `LaneHeaders`): one layout function both the painter
//! (`timeline::show`) and the header drag zone (`timeline_dnd::in_lane_reorder_zone_with_merge`)
//! use, so the two never drift apart, and the controls at the header's end that it places.

use super::{Action, Row};
use dawsu_application::Application;
use eframe::egui::{self, Align2, Pos2, Rect, Sense, Stroke};

/// Reserve the trailing custom index before shortening a sound name ("Normal 15").
pub(super) fn paint_name(ui: &egui::Ui, rect: Rect, name: &str, ink: egui::Color32, compact: bool) {
    let painter = ui.painter_at(rect);
    let font = crate::theme::semibold(if compact { 11.0 } else { 13.0 });
    let mut width = (rect.width() - 6.).max(0.);
    let mut label = name;
    let mut suffix = None;
    if compact
        && let Some((kind, index)) = name.rsplit_once(' ')
        && !kind.is_empty()
        && index.parse::<u32>().is_ok()
    {
        let digits = painter.layout_no_wrap(index.to_owned(), font.clone(), ink);
        width = (width - digits.size().x - 3.).max(0.);
        label = kind;
        suffix = Some(digits);
    }
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let text = ui.fonts_mut(|f| f.layout_job(job));
    let at = Pos2::new(rect.left() + 4., rect.center().y - text.size().y / 2.);
    if let Some(digits) = suffix {
        let x = (at.x + text.size().x + 3.).min(rect.right() - digits.size().x - 1.);
        painter.galley(Pos2::new(x, at.y), digits, ink);
        painter.with_clip_rect(Rect::from_min_max(rect.min, Pos2::new((x - 1.).max(rect.left()), rect.bottom()))).galley(at, text, ink);
    } else {
        painter.galley(at, text, ink);
    }
}

/// Width taken by the − button, the + button and the VST tag, gaps included.
const MINUS_W: f32 = 22.0;
const PLUS_W: f32 = 18.0;
const VST_W: f32 = 30.0;
/// Space kept between the fixed start (M, S, fold arrow) and the first control at the end.
const GAP: f32 = 2.0;

/// Where a lane header's controls sit, as screen x (left edges); `None` when a control is not
/// shown on this row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeaderSlots {
    /// The left edges of M and S.
    pub mute: f32,
    pub solo: f32,
    pub minus: Option<f32>,
    pub plus: Option<f32>,
    pub vst: Option<f32>,
    /// The fold arrow of a family's main lane.
    pub arrow: Option<f32>,
    /// The lane name's span, between the fixed start and the first control at the end.
    pub name_left: f32,
    pub name_right: f32,
}

/// [`HeaderSlots`] plus an optional amber sample-set merge pill at the end of the name slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeaderSlotsWithMerge {
    pub slots: HeaderSlots,
    pub merge_badge: Option<(f32, f32)>,
}

/// Lays out the header including an optional amber merge count pill (`merge_count > 0`) right
/// before end controls, yielding gracefully on narrow headers before M/S/VST or crushing the name.
pub fn header_slots_with_merge(left: f32, time_left: f32, row: &Row, merge_count: usize) -> HeaderSlotsWithMerge {
    let mut slots = header_slots(left, time_left, row);
    if merge_count == 0 {
        return HeaderSlotsWithMerge { slots, merge_badge: None };
    }
    let digits = merge_count.to_string().len() as f32;
    let pill_w = (digits * 7.0 + 12.0).clamp(20.0, 44.0);
    let gap = 4.0;
    if slots.name_right - slots.name_left >= NAME_ONE_CHAR_W + pill_w + gap {
        let badge_right = slots.name_right;
        let badge_left = badge_right - pill_w;
        slots.name_right = (badge_left - gap).max(slots.name_left);
        HeaderSlotsWithMerge { slots, merge_badge: Some((badge_left, badge_right)) }
    } else {
        HeaderSlotsWithMerge { slots, merge_badge: None }
    }
}

/// Lays out the header of `row` between `left` (the header's left edge) and `time_left` (where
/// the timeline starts).
///
/// The VST tag is always shown: it is the lane's only drum VST3 bypass control and its only routed
/// or bypassed sign. − shows too, except on a family's main lane too narrow for −, the tag and the
/// fold arrow: there − gives way, as the lane menu removes the lane too. Only a header too narrow
/// for the tag and the arrow alone loses the arrow (View › Collapse sample layers still folds the
/// layers). + comes next when it fits (the lane menu adds a layer too).
///
/// The lane name comes before + and −: on a row whose name span is under
/// `NAME_W` (at a 180 px header every name was cut to a bare "…"), + gives way, then −. A
/// family's main lane whose name already reaches `NAME_FLOOR_W` keeps + for its layers. The lane
/// menu still adds and removes. A drum VST lane keeps its tag, so below about 205 px its name
/// shows fewer than four characters even with + and − gone; under 180 px not even one, so − stays.
pub fn header_slots(left: f32, time_left: f32, row: &Row) -> HeaderSlots {
    if time_left - left < 170.0 {
        let arrow = (row.family_head && row.family.is_some()).then_some(left + 70.0);
        let vst = row.vst.as_ref().map(|_| time_left - VST_W - 4.0);
        let name_right = vst.unwrap_or(time_left - 4.0) - 2.0;
        let name_left = if row.layer && row.piece.is_some() {
            (left + 96.0).min(name_right - NAME_FLOOR_W).max(left + 70.0)
        } else {
            left + if arrow.is_some() { 86.0 } else { 70.0 }
        };
        return HeaderSlots { mute: left + 30.0, solo: left + 50.0, arrow, name_left, name_right, vst, plus: None, minus: None };
    }
    let span = |s: &HeaderSlots| s.name_right - s.name_left;
    let full = layout_slots(left, time_left, row, true, true);
    // A family's main lane whose name already shows a few characters keeps + for its layers.
    if span(&full) >= NAME_W || (row.family_head && span(&full) >= NAME_FLOOR_W) {
        return full;
    }
    // A freed slot goes to the name.
    let no_plus = layout_slots(left, time_left, row, false, true);
    if span(&no_plus) >= NAME_W || no_plus.minus.is_none() {
        return no_plus;
    }
    let bare = layout_slots(left, time_left, row, false, false);
    // Only where even the bare name would stay a lone "…" (a drum VST lane at 170 px) − keeps its
    // place; a family's main lane lets it give way to the fold arrow anyway.
    if span(&bare) < NAME_ONE_CHAR_W && !row.family_head { no_plus } else { bare }
}

/// The lane name span (`name_right - name_left`) + and − give way for: about four characters of
/// a 13 px name ("Norm…", "Soft…") in the 6 px the painter keeps.
const NAME_W: f32 = 54.0;
/// The span at which a family's main lane keeps +: two or three characters ("No…") beside it.
const NAME_FLOOR_W: f32 = 40.0;
/// The span one character and "…" need ("N…"): below it the name shows nothing, so − stays.
const NAME_ONE_CHAR_W: f32 = 28.0;

/// `header_slots` with + (`plus_ok`) and − (`minus_ok`) allowed or left out.
fn layout_slots(left: f32, time_left: f32, row: &Row, plus_ok: bool, minus_ok: bool) -> HeaderSlots {
    // Keep an articulation's M/S aligned with its playable parent. Indent only the name.
    let articulation = row.layer && row.piece.is_some();
    let indent = if row.layer && !articulation { -8.0 } else { 0.0 };
    let vst_w = if row.vst.is_some() { VST_W } else { 0.0 };
    let mut right = time_left - 4.0;
    let arrow_fits = |minus_w: f32| right - minus_w - vst_w >= left + 134.0 + GAP;
    let minus_gives_way = row.family_head && row.family.is_some() && !arrow_fits(MINUS_W) && arrow_fits(0.0);
    let minus = row.remove.filter(|_| minus_ok && !minus_gives_way).map(|_| {
        right -= MINUS_W;
        right
    });
    let room = right - vst_w;
    let head = row.family_head && room >= left + 134.0 + GAP;
    let arrow = (head && row.family.is_some()).then_some(left + 120.0);
    // The fixed start ends after S (24 px from its left edge at 90), or after the fold arrow.
    let fixed_end = if head { left + 134.0 } else { left + 114.0 + indent } + GAP;
    let plus_fit = plus_ok && row.can_add_layer && !minus_gives_way && room - PLUS_W >= fixed_end;
    // Right to left: −, +, the VST tag.
    let mut place = |fits: bool, w: f32| {
        fits.then(|| {
            right -= w;
            right
        })
    };
    let plus = place(plus_fit, PLUS_W);
    let vst = place(row.vst.is_some(), VST_W);
    let name_left = if articulation { (left + 144.0).min(right - 2.0 - NAME_W).max(left + 116.0) } else { left + indent + if head { 134.0 } else { 116.0 } };
    HeaderSlots { mute: left + 62.0 + indent, solo: left + 90.0 + indent, minus, plus, vst, arrow, name_left, name_right: (right - 2.0).max(name_left) }
}

/// The side of M and S on a `row_h` lane: Tauri's 24 px, kept inside short lanes (UX review L4).
pub fn mute_solo_side(row_h: f32) -> f32 {
    (row_h - 2.0).clamp(8.0, 24.0)
}

/// Tauri's lane M and S (`.ms`): `side` px square, half-black with a faint edge, lit in `on_fill`
/// with black ink. `centre_left` is the left edge and the vertical centre.
#[expect(clippy::too_many_arguments, reason = "plain inputs from the header row")]
pub fn mute_solo(
    ui: &mut egui::Ui,
    centre_left: Pos2,
    side: f32,
    label: &str,
    on: bool,
    on_fill: egui::Color32,
    tip: &str,
    id: impl std::hash::Hash + std::fmt::Debug,
) -> bool {
    let p = crate::theme::palette();
    let r = Rect::from_min_size(Pos2::new(centre_left.x, centre_left.y - side / 2.0), egui::vec2(side, side));
    let response = ui.interact(r, ui.scope_id().with(("ms", label, id)), Sense::click());
    ui.painter().rect(
        r,
        crate::theme::RADIUS_SMALL,
        if on { on_fill } else { egui::Color32::from_black_alpha(128) },
        if on { Stroke::NONE } else { Stroke::new(1.0, egui::Color32::from_white_alpha(36)) },
        egui::StrokeKind::Inside,
    );
    let ink = if on {
        if on_fill == p.accent { p.accent_ink } else { egui::Color32::BLACK }
    } else if response.hovered() {
        p.text
    } else {
        p.secondary
    };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, crate::theme::semibold((side / 2.0).clamp(9.0, 12.0)), ink);
    response.on_hover_text(tip).clicked()
}

/// The colour step a Ctrl+Alt+wheel notch over a lane, folder, or drum header asks for (down: the
/// next swatch), or `None`. Ctrl alone is `None`, as it zooms over the timeline.
pub fn header_wheel_step(modifiers: egui::Modifiers, delta_y: f32) -> Option<i32> {
    ((modifiers.ctrl || modifiers.command) && modifiers.alt && delta_y != 0.0).then_some(if delta_y < 0.0 { 1 } else { -1 })
}

/// Paints an unassigned Drums view row (`HeaderRow::Drum`): opens Drum Map Setup on click and
/// returns `Some((row_index, step))` when `Ctrl+Alt+wheel` lands on it to cycle its instrument
/// colour.
#[expect(clippy::too_many_arguments, reason = "plain header row geometry from timeline::show")]
pub fn paint_unassigned_drum_header(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect_left: f32,
    time_left: f32,
    top: f32,
    row_h: f32,
    slot_index: usize,
    name: &str,
    row_index: Option<usize>,
    header_wheel: Option<(f32, i32)>,
    actions: &mut Vec<Action>,
) -> Option<(usize, i32)> {
    let p = crate::theme::palette();
    let mid = top + row_h / 2.0;
    let band = Rect::from_min_max(Pos2::new(rect_left, top), Pos2::new(time_left, top + row_h));
    painter.text(Pos2::new(rect_left + 12.0, mid), Align2::LEFT_CENTER, format!("{name} · Unassigned"), egui::FontId::proportional(13.0), p.muted);
    if ui
        .interact(band, ui.scope_id().with(("drum-row", slot_index)), Sense::click())
        .on_hover_text(format!("{name} · Unassigned. Click to set it up, Ctrl+Alt+wheel to cycle color"))
        .clicked()
    {
        actions.push(Action::DrumSetup(row_index));
    }
    let idx = row_index?;
    let (_, step) = header_wheel.filter(|(y, _)| (top..top + row_h).contains(y))?;
    Some((idx, step))
}

/// The label of the row under the lanes that shows osu!'s hidden default lanes (UX review L7).
pub fn show_default_lanes_label(hidden: usize) -> String {
    format!("Show {hidden} default {}", if hidden == 1 { "lane" } else { "lanes" })
}

/// Everything the end controls need from the header row being drawn.
pub struct EndControls<'a> {
    pub row: &'a Row,
    pub slots: HeaderSlots,
    pub mid: f32,
    /// Whether this header's lane is among several selected lanes (− then removes them all).
    pub bulk: bool,
    /// Whether a family's layers are folded away.
    pub collapsed: bool,
    /// The header is hovered, active or picked: − and + show (they stay clickable either way).
    pub reveal: bool,
}

/// A hidden − or + shows while it has keyboard focus (Tab reaches it).
fn show_when_focused(ui: &egui::Ui, resp: &egui::Response, glyph: &str, reveal: bool) {
    if !reveal && resp.has_focus() {
        let font = egui::FontId::new(ui.style().text_styles[&egui::TextStyle::Button].size, crate::theme::semi_family());
        ui.painter().text(resp.rect.center(), egui::Align2::CENTER_CENTER, glyph, font, crate::theme::palette().muted);
    }
}

/// Draws the − and + buttons, the fold arrow and the VST tag where
/// `header_slots` put them, and queues what a click asks for.
pub fn paint_end_controls(ui: &mut egui::Ui, painter: &egui::Painter, app: &Application, c: &EndControls<'_>, actions: &mut Vec<Action>) {
    let p = crate::theme::palette();
    let (row, mid) = (c.row, c.mid);
    let busy = app.is_busy();
    // Declutter (owner, 2026-12-13): − and + show on hover or for the active or picked lane.
    let ink = if c.reveal { p.muted } else { egui::Color32::TRANSPARENT };
    if let (Some(can_delete), Some(x)) = (row.remove, c.slots.minus) {
        let minus = Rect::from_min_size(Pos2::new(x, mid - 9.0), egui::vec2(14.0, 18.0));
        let tip = format!("Remove {}", row.name);
        let resp = crate::controls::enabled_ui(ui, can_delete && !busy, |ui| {
            ui.put(minus, egui::Button::new(egui::RichText::new("−").family(crate::theme::semi_family()).color(ink)).frame(false))
        })
        .inner;
        show_when_focused(ui, &resp, "−", c.reveal);
        if resp.on_hover_text(&tip).on_disabled_hover_text(format!("{tip}: not while busy or for a protected lane")).clicked() {
            actions.push(if c.bulk { Action::RemoveSelectedLanes } else { Action::RemoveLane(row.source_key.clone()) });
        }
    }
    if let Some(x) = c.slots.plus {
        let plus = Rect::from_min_size(Pos2::new(x, mid - 9.0), egui::vec2(14.0, 18.0));
        let resp = crate::controls::enabled_ui(ui, !busy, |ui| {
            ui.put(plus, egui::Button::new(egui::RichText::new("+").family(crate::theme::semi_family()).color(ink)).frame(false))
        })
        .inner;
        show_when_focused(ui, &resp, "+", c.reveal);
        if resp.on_hover_text(format!("Add numbered {} layer", row.name)).clicked() {
            actions.push(Action::AddLayer(row.scene_row));
        }
    }
    // A family's main lane folds its layers; a layer is indented under it by a guide.
    if let (Some(x), Some(family)) = (c.slots.arrow, &row.family) {
        let arrow = Rect::from_min_size(Pos2::new(x, mid - 9.0), egui::vec2(14.0, 18.0));
        let label = match &row.piece {
            Some(_) => format!("{} the sounds of {}", if c.collapsed { "Show" } else { "Hide" }, row.name),
            None => format!("{} {} layers", if c.collapsed { "Expand" } else { "Collapse" }, row.name),
        };
        crate::chrome::chevron(painter, arrow.center(), !c.collapsed, crate::theme::palette().secondary);
        if ui.put(arrow, egui::Button::new("").small().frame(false)).on_hover_text(label).clicked() {
            actions.push(Action::ToggleFamily(family.clone()));
        }
    } else if row.layer && row.piece.is_some() && c.slots.name_left - c.slots.solo >= 50.0 {
        let x = c.slots.solo + 37.0;
        let stroke = Stroke::new(1.0, p.muted);
        painter.vline(x, mid - 8.0..=mid, stroke);
        painter.hline(x..=c.slots.name_left - 1.0, mid, stroke);
    }
    // The drum VST3 tag before them: lit while the lane plays through the instrument.
    if let (Some(routed), Some(x)) = (row.vst, c.slots.vst) {
        let tag = Rect::from_min_size(Pos2::new(x, mid - 8.5), egui::vec2(26.0, 17.0));
        let tip = if routed { "Plays through the drum VST3. Click to bypass it" } else { "Bypassed. Click to play it through the drum VST3" };
        let response = ui.interact(tag, ui.scope_id().with(("vst", row.scene_row)), Sense::click());
        painter.rect(
            tag,
            crate::theme::RADIUS_SMALL,
            if routed { p.selected } else { egui::Color32::TRANSPARENT },
            Stroke::new(1.0, if routed { p.accent } else { p.border }),
            egui::StrokeKind::Inside,
        );
        painter.text(tag.center(), Align2::CENTER_CENTER, "VST", crate::theme::semibold(9.5), if routed { p.accent_text_on(p.selected) } else { p.muted });
        if response.on_hover_text(tip).clicked() {
            actions.push(Action::ToggleVst(row.scene_row));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/timeline/header_layout.rs"]
mod tests;
