//! The lane header's row of controls (Tauri `LaneHeaders`): one layout function both the painter
//! (`timeline::show`) and the header drag zone (`timeline_dnd::in_lane_reorder_zone`) use, so the
//! two never drift apart, and the controls at the header's end that it places.
//!
//! The header's start is fixed: the number strip, the kind tile, M and S, and a family's fold
//! arrow. Its end is filled right to left: −, +, the beat step pads and the VST tag. The VST tag
//! always shows, and − on every lane but a family's main lane too narrow for −, the tag and the
//! fold arrow (there − gives way). The step pads and + show only when they fit before the fixed
//! start (+ gives way first). On a narrow header they are left out rather than drawn over M and
//! S, where a click on M or S used to toggle a hit (UX review M1). On a row without the step pads,
//! the + button and then the − button give way to a lane name that would be cut to a bare "…".

use super::{Action, Row, step_pads};
use dawsu_application::Application;
use eframe::egui::{self, Align2, Pos2, Rect, Sense, Stroke};

/// Width taken by the − button, the + button, the VST tag and the eight step pads, gaps included.
const MINUS_W: f32 = 22.0;
const PLUS_W: f32 = 18.0;
const VST_W: f32 = 30.0;
const PADS_W: f32 = 8.0 * 8.0 + 4.0;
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
    pub pads: Option<f32>,
    pub vst: Option<f32>,
    /// The fold arrow of a family's main lane.
    pub arrow: Option<f32>,
    /// The lane name's span, between the fixed start and the first control at the end.
    pub name_left: f32,
    pub name_right: f32,
}

/// Lays out the header of `row` between `left` (the header's left edge) and `time_left` (where
/// the timeline starts). `step_pads` is View › Step pads.
///
/// The VST tag is always shown: it is the lane's only drum VST3 bypass control and its only routed
/// or bypassed sign. − shows too, except on a family's main lane too narrow for −, the tag and the
/// fold arrow: there − gives way, as the lane menu removes the lane too (owner decision
/// R-UX-TIMELINE, 2026-12-06). Only a header too narrow for the tag and the arrow alone loses the
/// arrow (View › Collapse sample layers still folds the layers). The step pads come next when they
/// fit, and + gives way first (the lane menu adds a layer too).
///
/// The lane name comes before + and −: on a row without the step pads whose name span is under
/// `NAME_W` (at a 180 px header every name was cut to a bare "…"), + gives way, then −. A
/// family's main lane whose name already reaches `NAME_FLOOR_W` keeps + for its layers. The lane
/// menu still adds and removes. A drum VST lane keeps its tag, so below about 205 px its name
/// shows fewer than four characters even with + and − gone; under 180 px not even one, so − stays.
pub fn header_slots(left: f32, time_left: f32, row: &Row, step_pads: bool) -> HeaderSlots {
    let span = |s: &HeaderSlots| s.name_right - s.name_left;
    let full = layout_slots(left, time_left, row, step_pads, true, true);
    // A family's main lane whose name already shows a few characters keeps + for its layers.
    if full.pads.is_some() || span(&full) >= NAME_W || (row.family_head && span(&full) >= NAME_FLOOR_W) {
        return full;
    }
    // The pads stay out from here on, so a freed slot goes to the name.
    let no_plus = layout_slots(left, time_left, row, false, false, true);
    if span(&no_plus) >= NAME_W || no_plus.minus.is_none() {
        return no_plus;
    }
    let bare = layout_slots(left, time_left, row, false, false, false);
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
fn layout_slots(left: f32, time_left: f32, row: &Row, step_pads: bool, plus_ok: bool, minus_ok: bool) -> HeaderSlots {
    let indent = if row.layer { -8.0 } else { 0.0 };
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
    let pads_fit = step_pads && room - PADS_W >= fixed_end;
    let plus_fit = plus_ok && row.can_add_layer && !minus_gives_way && room - if pads_fit { PADS_W } else { 0.0 } - PLUS_W >= fixed_end;
    // Right to left: −, +, the step pads, the VST tag.
    let mut place = |fits: bool, w: f32| {
        fits.then(|| {
            right -= w;
            right
        })
    };
    let plus = place(plus_fit, PLUS_W);
    let pads = place(pads_fit, PADS_W);
    let vst = place(row.vst.is_some(), VST_W);
    let name_left = left + indent + if head { 134.0 } else { 116.0 };
    HeaderSlots { mute: left + 62.0 + indent, solo: left + 90.0 + indent, minus, plus, pads, vst, arrow, name_left, name_right: (right - 2.0).max(name_left) }
}

/// Where a sample-set folder row puts its name and its lane count: the count has its own slot at
/// the header's end and the name ends before it, cut short with "…" when it does not fit (at a
/// 1000 px window "Normal set" ran into its count).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderSlots {
    pub name_left: f32,
    pub name_right: f32,
    /// The count's rounded box.
    pub count: Rect,
}

/// Lays out a folder row between `left` and `time_left` around the vertical centre `mid`.
pub fn folder_slots(left: f32, time_left: f32, mid: f32, count: usize) -> FolderSlots {
    let count_w = if count >= 10 { 25.0 } else { 19.0 };
    let count = Rect::from_min_size(Pos2::new(time_left - 9.0 - count_w, mid - 9.0), egui::vec2(count_w, 18.0));
    let name_left = left + 92.0;
    FolderSlots { name_left, name_right: (count.left() - 6.0).max(name_left), count }
}

/// The folder name laid out to end at `slots.name_right`.
fn folder_name_galley(painter: &egui::Painter, slots: &FolderSlots, name: &str, color: egui::Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), crate::theme::semibold(13.0), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(slots.name_right - slots.name_left);
    painter.layout_job(job)
}

/// Draws a folder row's name and its lane count where `folder_slots` puts them.
#[allow(dead_code, reason = "wired into timeline.rs by the orchestrator (WIRE line of R-S5)")]
pub fn paint_folder_label(painter: &egui::Painter, left: f32, time_left: f32, mid: f32, name: &str, count: usize) {
    let p = crate::theme::palette();
    let slots = folder_slots(left, time_left, mid, count);
    let galley = folder_name_galley(painter, &slots, name, p.text);
    painter.galley(Pos2::new(slots.name_left, mid - galley.size().y / 2.0), galley, p.text);
    painter.rect_filled(slots.count, 9.0, egui::Color32::from_black_alpha(77));
    painter.text(slots.count.center(), Align2::CENTER_CENTER, count.to_string(), crate::theme::semibold(11.0), p.secondary);
}

/// Marks this frame as one where View › Step pads is on but a shown lane header had no room for
/// them, so the status bar's Pads toggle can say why they are missing.
fn mark_pads_hidden(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(PADS_HIDDEN_ID), frame));
}

/// Whether a lane header left out the step pads for lack of room in this or the last frame (the
/// status bar may be drawn before the lanes).
pub fn pads_hidden_for_room(ctx: &egui::Context) -> bool {
    let now = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(egui::Id::unique(PADS_HIDDEN_ID))).is_some_and(|frame| frame + 1 >= now)
}

const PADS_HIDDEN_ID: &str = "timeline-step-pads-hidden";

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
        4.0,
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

/// The colour step a Ctrl+Alt+wheel notch over a lane header asks for (down: the next swatch), or
/// `None`. Ctrl alone zooms elsewhere, so a zoom that strays over the headers no longer recolors a
/// lane without a word (UX review L9).
pub fn header_wheel_step(modifiers: egui::Modifiers, delta_y: f32) -> Option<i32> {
    (modifiers.command && modifiers.alt && delta_y != 0.0).then_some(if delta_y < 0.0 { 1 } else { -1 })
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
    pub playhead_ms: f64,
    /// Whether this header's lane is among several selected lanes (− then removes them all).
    pub bulk: bool,
    /// Whether a family's layers are folded away.
    pub collapsed: bool,
}

/// Draws the − and + buttons, the beat step pads, the fold arrow and the VST tag where
/// `header_slots` put them, and queues what a click asks for.
pub fn paint_end_controls(ui: &mut egui::Ui, painter: &egui::Painter, app: &Application, c: &EndControls<'_>, actions: &mut Vec<Action>) {
    let p = crate::theme::palette();
    let (row, mid) = (c.row, c.mid);
    let busy = app.is_busy();
    if let (Some(can_delete), Some(x)) = (row.remove, c.slots.minus) {
        let minus = Rect::from_min_size(Pos2::new(x, mid - 9.0), egui::vec2(14.0, 18.0));
        let tip = format!("Remove {}", row.name);
        if ui
            .add_enabled_ui(can_delete && !busy, |ui| {
                ui.put(minus, egui::Button::new(egui::RichText::new("−").family(crate::theme::semi_family()).color(p.muted)).frame(false))
            })
            .inner
            .on_hover_text(&tip)
            .on_disabled_hover_text(format!("{tip}: not while busy or for a protected lane"))
            .clicked()
        {
            actions.push(if c.bulk { Action::RemoveSelectedLanes } else { Action::RemoveLane(row.source_key.clone()) });
        }
    }
    if let Some(x) = c.slots.plus {
        let plus = Rect::from_min_size(Pos2::new(x, mid - 9.0), egui::vec2(14.0, 18.0));
        if ui
            .add_enabled_ui(!busy, |ui| {
                ui.put(plus, egui::Button::new(egui::RichText::new("+").family(crate::theme::semi_family()).color(p.muted)).frame(false))
            })
            .inner
            .on_hover_text(format!("Add numbered {} layer", row.name))
            .clicked()
        {
            actions.push(Action::AddLayer(row.scene_row));
        }
    }
    if c.slots.pads.is_none() && app.preferences().step_pads_mode {
        mark_pads_hidden(ui.ctx());
    }
    // Beat step pads (Tauri `StepPadsRow`): the bar under the playhead in eight steps; a click
    // toggles the lane's hit there.
    if let (Some(x), Some(document)) = (c.slots.pads, app.document()) {
        let sections: Vec<(f64, f64)> = document.composer.tempo.sections().iter().map(|s| (s.start.ms(), s.beat_length_ms)).collect();
        for (i, (time, on, downbeat)) in step_pads(&sections, c.playhead_ms, document.composer.spacing.divisions(), &row.hits_ms).into_iter().enumerate() {
            let pad = Rect::from_min_size(Pos2::new(x + 2.0 + i as f32 * 8.0, mid - 7.0), egui::vec2(7.0, 14.0));
            let response = ui.interact(pad, ui.scope_id().with(("step-pad", row.scene_row, i)), Sense::click());
            let fill = if on {
                p.accent
            } else if downbeat {
                p.hover
            } else {
                p.control
            };
            painter.rect_filled(pad, 2.0, if response.hovered() && !on { p.selected } else { fill });
            if response.on_hover_text(format!("{} step {} at {time} ms", row.name, i + 1)).clicked() && !busy {
                actions.push(Action::StepHit { row: row.scene_row, ms: time });
            }
        }
    }
    // A family's main lane folds its layers; a layer is indented under it by a guide.
    if let (Some(x), Some(family)) = (c.slots.arrow, &row.family) {
        let arrow = Rect::from_min_size(Pos2::new(x, mid - 9.0), egui::vec2(14.0, 18.0));
        let label = format!("{} {} layers", if c.collapsed { "Expand" } else { "Collapse" }, row.name);
        if ui.put(arrow, egui::Button::new(if c.collapsed { "▸" } else { "▾" }).small().frame(false)).on_hover_text(label).clicked() {
            actions.push(Action::ToggleFamily(family.clone()));
        }
    }
    // The drum VST3 tag before them: lit while the lane plays through the instrument.
    if let (Some(routed), Some(x)) = (row.vst, c.slots.vst) {
        let tag = Rect::from_min_size(Pos2::new(x, mid - 8.5), egui::vec2(26.0, 17.0));
        let tip = if routed { "Plays through the drum VST3. Click to bypass it" } else { "Bypassed. Click to play it through the drum VST3" };
        let response = ui.interact(tag, ui.scope_id().with(("vst", row.scene_row)), Sense::click());
        painter.rect(
            tag,
            3.5,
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
mod tests {
    use super::*;

    fn row(remove: bool, add: bool, vst: bool, family_head: bool) -> Row {
        Row {
            scene_row: 0,
            key: String::new(),
            members: vec![0],
            keys: Vec::new(),
            colour_key: String::new(),
            member_colour_keys: Vec::new(),
            colour: None,
            name: String::new(),
            caption: None,
            set: String::new(),
            icon: crate::lanes::LaneIcon::File,
            group: None,
            muted: false,
            solo: false,
            family: family_head.then(|| "normal-hitclap".to_string()),
            family_head,
            layer: false,
            can_add_layer: add,
            remove: remove.then_some(true),
            can_replace: false,
            default_name: String::new(),
            hit_count: 0,
            source_key: String::new(),
            vst: vst.then_some(true),
            gains: Vec::new(),
            on_object: Vec::new(),
            hits_ms: Vec::new(),
            volumes: Vec::new(),
            selected: Vec::new(),
            hit_colors: Vec::new(),
        }
    }

    /// No control at the end may start before S (or the fold arrow) ends.
    fn clear_of_start(s: &HeaderSlots, left: f32, family_head: bool) {
        let fixed_end = if family_head && s.arrow.is_some() { left + 134.0 } else { s.solo + 24.0 };
        for x in [s.minus, s.plus, s.pads, s.vst].into_iter().flatten() {
            assert!(x >= fixed_end, "a control at {x} sits on M/S or the fold arrow (ends at {fixed_end}): {s:?}");
        }
    }

    #[test]
    fn step_pads_never_cover_mute_and_solo_on_any_header_width() {
        for width in [170.0, 190.0, 210.0, 230.0, 250.0] {
            for (remove, add, vst, head) in
                [(true, true, false, false), (true, true, true, false), (true, false, true, true), (false, false, true, false), (true, true, true, true)]
            {
                let s = header_slots(0.0, width, &row(remove, add, vst, head), true);
                clear_of_start(&s, 0.0, head);
            }
        }
    }

    /// The VST tag is a lane's only drum VST3 bypass control: no header width may hide it (reviewer
    /// M1, fix round 1). − stays beside it on every lane but a family's main lane, where it gives
    /// way to the fold arrow on a narrow header (owner decision R-UX-TIMELINE, 2026-12-06), and on
    /// any lane whose name is short once + gave way (R-UX-LANE-NAME-NARROW, review fix round 1).
    #[test]
    fn the_vst_tag_shows_on_every_header_width_and_minus_beside_it() {
        for width in [170.0, 190.0, 210.0, 230.0, 250.0] {
            for head in [false, true] {
                for pads in [false, true] {
                    let s = header_slots(0.0, width, &row(true, true, true, head), pads);
                    assert!(s.vst.is_some(), "{width} px, family head {head}, pads {pads}: {s:?}");
                    if head {
                        assert!(s.arrow.is_some(), "a family's main lane keeps its fold arrow: {width} px, pads {pads}: {s:?}");
                    } else {
                        assert!(s.minus.is_some() || s.plus.is_none(), "− gives way only after +: {width} px, pads {pads}: {s:?}");
                    }
                    if let (Some(vst), Some(minus)) = (s.vst, s.minus) {
                        assert!(vst + 26.0 <= minus, "the tag (26 px) stays clear of −: {s:?}");
                    }
                }
            }
        }
    }

    /// A family's main lane routed through the drum VST3 on a narrow header: − gives way (the lane
    /// menu removes the lane too), the fold arrow and the VST tag stay (owner decision
    /// R-UX-TIMELINE, 2026-12-06).
    #[test]
    fn minus_gives_way_to_the_fold_arrow_on_a_narrow_vst_family_head() {
        let s = header_slots(0.0, 170.0, &row(true, true, true, true), false);
        assert!(s.arrow.is_some() && s.vst.is_some() && s.minus.is_none(), "{s:?}");
        let mid = header_slots(0.0, 190.0, &row(true, true, true, true), false);
        assert!(mid.minus.is_some() || mid.plus.is_none(), "+ gives way before −: {mid:?}");
        clear_of_start(&s, 0.0, true);
        let wide = header_slots(0.0, 250.0, &row(true, true, true, true), false);
        assert!(wide.arrow.is_some() && wide.vst.is_some() && wide.minus.is_some(), "a wide header keeps all three: {wide:?}");
        // A lane that is not a family's main lane keeps − where its name has room; on a narrow
        // header − gives way to the name there too (R-UX-LANE-NAME-NARROW, review fix round 1).
        let plain = header_slots(0.0, 250.0, &row(true, true, true, false), false);
        assert!(plain.minus.is_some() && plain.arrow.is_none(), "{plain:?}");
        let narrow = header_slots(0.0, 180.0, &row(true, true, true, false), false);
        assert!(narrow.minus.is_none() && narrow.vst.is_some() && narrow.arrow.is_none(), "{narrow:?}");
        // At 170 px not even one character would show, so − stays beside the tag (ux_smoke).
        let floor = header_slots(0.0, 170.0, &row(true, true, true, false), false);
        assert!(floor.minus.is_some() && floor.vst.is_some(), "{floor:?}");
    }

    #[test]
    fn pads_show_when_the_header_has_room_and_give_way_when_it_does_not() {
        let plain = row(true, true, false, false);
        assert!(header_slots(0.0, 250.0, &plain, true).pads.is_some(), "a 250 px header keeps the pads");
        assert!(header_slots(0.0, 170.0, &plain, true).pads.is_none(), "a 170 px header (900 px window) hides them");
        assert!(header_slots(0.0, 250.0, &plain, false).pads.is_none(), "off in View");
        // + gives way to the pads: at 210 px only the pads fit, at 230 px both do.
        let narrow = header_slots(0.0, 210.0, &plain, true);
        assert!(narrow.pads.is_some() && narrow.plus.is_none(), "{narrow:?}");
        let wide = header_slots(0.0, 230.0, &plain, true);
        assert!(wide.pads.is_some() && wide.plus.is_some(), "{wide:?}");
        // A drum VST row at 250 px: the VST tag stays, + gives way to the pads.
        let vst = header_slots(0.0, 250.0, &row(true, true, true, false), true);
        assert!(vst.vst.is_some() && vst.pads.is_some() && vst.plus.is_none(), "{vst:?}");
        // A family's main VST lane at 250 px has no room for the pads beside the fold arrow.
        let head = header_slots(0.0, 250.0, &row(true, true, true, true), true);
        assert!(head.vst.is_some() && head.arrow.is_some() && head.pads.is_none() && head.plus.is_some(), "{head:?}");
    }

    #[test]
    fn the_layout_matches_the_old_fixed_offsets_on_a_wide_header() {
        let s = header_slots(10.0, 260.0, &row(true, true, false, false), true);
        assert_eq!((s.minus, s.plus, s.pads), (Some(234.0), Some(216.0), Some(148.0)));
        assert_eq!((s.mute, s.solo, s.name_left, s.name_right), (72.0, 100.0, 126.0, 146.0));
    }

    /// At a 1000 px window "Normal set" ran into its lane count: the count has its own slot and
    /// the name ends before it on every header width.
    #[test]
    fn a_folder_name_never_runs_into_its_lane_count() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let narrow = crate::timeline::header_width(1000.0);
            for window in [900.0, 1000.0, 1200.0, 1600.0] {
                let width = crate::timeline::header_width(window);
                for (name, count) in [("Normal set", 2), ("Soft set", 12), ("Drum set", 4)] {
                    let s = folder_slots(0.0, width, 20.0, count);
                    let galley = folder_name_galley(&painter, &s, name, egui::Color32::WHITE);
                    assert!(
                        s.name_left + galley.size().x <= s.count.left(),
                        "{window} px window: {name:?} ({}) runs into {count} at {:?}",
                        galley.size().x,
                        s.count
                    );
                    assert!(s.count.right() <= width, "the count stays in the header: {s:?}");
                }
            }
            // The case the review saw: at 1000 px the whole name is wider than its slot.
            let s = folder_slots(0.0, narrow, 20.0, 2);
            let whole = painter.layout_no_wrap("Normal set".into(), crate::theme::semibold(13.0), egui::Color32::WHITE);
            assert!(s.name_left + whole.size().x > s.count.left(), "the test covers a name that needs cutting short: {s:?}");
        });
        out.textures_delta.clear();
    }

    /// At a 180 px lane header (1000 px window) every lane name was cut to a bare "…" while + and
    /// − kept their room. Laid out as `timeline::show` paints it (13 px semibold, 6 px kept), the
    /// name now shows its first characters: + gives way, then −; the lane menu adds and removes.
    #[test]
    fn a_lane_name_stays_readable_at_a_narrow_header() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let shown = |s: &HeaderSlots, name: &str| -> String {
                let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), crate::theme::semibold(13.0), egui::Color32::WHITE);
                job.wrap = egui::text::TextWrapping::truncate_at_width((s.name_right - s.name_left - 6.0).max(8.0));
                painter.layout_job(job).rows[0].glyphs.iter().map(|g| g.chr).filter(|c| *c != '…').collect()
            };
            // Every header width (170 to 250 px). With View › Step pads on, the pads do not fit
            // below 200 px, so those rows lay out as with the pads off.
            for width in (170..=250).map(|w| w as f32) {
                for pads in if width < 200.0 { vec![false, true] } else { vec![false] } {
                    // A plain lane keeps about four characters from a 180 px header on (three at
                    // the 170 px floor); a family's main lane, beside its fold arrow, keeps two
                    // from 180 px on and more than a bare "…" at 170 px. A drum VST lane keeps its
                    // 30 px tag (its only bypass control), so with + and − gone its name shows one
                    // character from 180 px, two from 190 px and four from 206 px; below 180 px
                    // not even one fits and − stays.
                    let (w4, w2) = (width >= 180.0, width >= 190.0);
                    let vst_least = if width >= 206.0 {
                        4
                    } else if w2 {
                        2
                    } else if w4 {
                        1
                    } else {
                        0
                    };
                    for (head, vst, least) in [(false, false, if w4 { 4 } else { 3 }), (true, false, if w4 { 2 } else { 1 }), (false, true, vst_least)] {
                        let mut lane = row(true, true, vst, head);
                        lane.name = "Normal hitclap".into();
                        let s = header_slots(0.0, width, &lane, pads);
                        let text = shown(&s, &lane.name);
                        assert!(text.chars().count() >= least, "{width} px header, head {head}, VST {vst}, pads {pads}: {text:?} at {s:?}");
                        clear_of_start(&s, 0.0, head);
                        if head {
                            assert!(s.arrow.is_some(), "the fold arrow stays: {s:?}");
                        }
                        if width <= 180.0 {
                            assert!(s.plus.is_none(), "+ gives way first: {s:?}");
                        }
                    }
                }
            }
            // The case the review saw: with + and − beside it the name was only "…".
            let s = layout_slots(0.0, crate::timeline::header_width(1000.0), &row(true, true, false, false), false, true, true);
            assert_eq!(shown(&s, "Normal hitclap"), "", "the test covers the bare ellipsis: {s:?}");
        });
        out.textures_delta.clear();
    }

    /// The + and − buttons keep their place where the name has room; a drum VST lane at a 180 px
    /// header gives both up for its name and keeps its tag.
    #[test]
    fn plus_and_minus_stay_where_the_name_has_room() {
        let wide = header_slots(0.0, 250.0, &row(true, true, false, false), false);
        assert!(wide.plus.is_some() && wide.minus.is_some() && wide.name_right - wide.name_left >= NAME_W, "{wide:?}");
        let vst = header_slots(0.0, 180.0, &row(true, true, true, false), false);
        assert!(vst.minus.is_none() && vst.plus.is_none() && vst.vst.is_some(), "{vst:?}");
        let vst_wide = header_slots(0.0, 250.0, &row(true, true, true, false), false);
        assert!(vst_wide.minus.is_some() && vst_wide.vst.is_some(), "{vst_wide:?}");
        let mid = header_slots(0.0, 200.0, &row(true, true, false, false), false);
        assert!(mid.minus.is_some() && mid.plus.is_none(), "at 200 px only + gives way: {mid:?}");
    }

    #[test]
    fn mute_and_solo_fit_short_lanes() {
        assert_eq!(mute_solo_side(30.0), 24.0);
        assert_eq!(mute_solo_side(20.0), 18.0, "a 20 px lane keeps M/S inside it");
    }

    #[test]
    fn only_ctrl_alt_wheel_recolors_a_lane() {
        let ctrl = egui::Modifiers::COMMAND;
        assert_eq!(header_wheel_step(ctrl, -1.0), None, "Ctrl alone zooms, never recolors");
        assert_eq!(header_wheel_step(ctrl.plus(egui::Modifiers::ALT), -1.0), Some(1));
        assert_eq!(header_wheel_step(ctrl.plus(egui::Modifiers::ALT), 1.0), Some(-1));
        assert_eq!(header_wheel_step(egui::Modifiers::ALT, 1.0), None);
    }

    #[test]
    fn the_default_lanes_row_counts_the_hidden_lanes() {
        assert_eq!(show_default_lanes_label(12), "Show 12 default lanes");
        assert_eq!(show_default_lanes_label(3), "Show 3 default lanes");
        assert_eq!(show_default_lanes_label(1), "Show 1 default lane");
    }
}
