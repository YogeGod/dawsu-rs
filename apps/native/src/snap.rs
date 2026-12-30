//! The snap slider and its stops, osu!lazer's Common and Triplets groups the wheel steps through,
//! and each divisor's colour.

use eframe::egui;

/// The v3 snap slider's stops, as 1/x of a beat.
pub const STOPS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// Whole-beat choices, starting at 1/1 where the slider and wheel cross into fractions.
pub const WHOLE_BEATS: [u32; 3] = [1, 2, 4];

/// The two named presets use a four-beat bar. Custom entries keep their numeric readout.
pub fn spacing_label(beats: u32, divisor: u32) -> String {
    match (beats, divisor) {
        (2, 1) => "½ Bar".into(),
        (4, 1) => "Whole Bar".into(),
        _ => format!("{beats}/{divisor}"),
    }
}

/// `nearestStop`: stops compare by snap length on a log scale, so 1/5 sits nearer 1/6 than 1/4.
pub fn nearest_stop(beats: u32, divisor: u32) -> usize {
    let distance = |stop: u32| ((f64::from(beats) * f64::from(stop) / f64::from(divisor)).ln()).abs();
    let mut best = 0;
    for (index, stop) in STOPS.iter().enumerate() {
        if distance(*stop) < distance(STOPS[best]) {
            best = index;
        }
    }
    best
}

pub fn on_stop(beats: u32, divisor: u32) -> bool {
    STOPS.iter().any(|stop| divisor == beats * stop)
}

/// `stopAt`: the stop at a fraction of the slider.
pub fn stop_at(fraction: f64) -> usize {
    let index = (fraction * (STOPS.len() - 1) as f64 + 0.5).floor();
    index.clamp(0.0, (STOPS.len() - 1) as f64) as usize
}

/// The slider's keys (`stepStop`): finer, coarser, the first stop, the last.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Finer,
    Coarser,
    First,
    Last,
}

/// `stepStop`: the next stop strictly finer or coarser than the current snap.
pub fn step_stop(beats: u32, divisor: u32, step: Step) -> usize {
    let length = f64::from(beats) / f64::from(divisor);
    match step {
        Step::First => 0,
        Step::Last => STOPS.len() - 1,
        Step::Finer => STOPS.iter().position(|stop| 1.0 / f64::from(*stop) < length).unwrap_or(STOPS.len() - 1),
        Step::Coarser => STOPS.iter().rposition(|stop| 1.0 / f64::from(*stop) > length).unwrap_or(0),
    }
}

/// A snap group: osu!lazer's Common or Triplets, or a divisor's own whole divisors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Common,
    Triplets,
    /// The whole divisors of this 1/x (1/5 gives 1 and 5).
    Custom(u32),
}

impl Group {
    pub fn presets(self) -> Vec<u32> {
        match self {
            Group::Common => vec![1, 2, 4, 8, 16],
            Group::Triplets => vec![1, 3, 6, 12],
            Group::Custom(divisor) => (1..=divisor).filter(|c| divisor % c == 0).collect(),
        }
    }
}

/// `nextGroup` (lazer's SetArbitraryDivisor): keep the group that has the snap, else Common, else
/// Triplets, else the snap's own group. A snap that is no 1/x keeps the group (or starts in Common).
pub fn next_group(group: Option<Group>, beats: u32, divisor: u32) -> Group {
    if beats == 0 || !divisor.is_multiple_of(beats) {
        return group.unwrap_or(Group::Common);
    }
    let whole = divisor / beats;
    match group {
        Some(g) if g.presets().contains(&whole) => g,
        _ if Group::Common.presets().contains(&whole) => Group::Common,
        _ if Group::Triplets.presets().contains(&whole) => Group::Triplets,
        _ => Group::Custom(whole),
    }
}

/// `stepInGroup` (lazer's SelectNext / SelectPrevious): the next finer or coarser 1/x in the group,
/// or `None` at either end.
pub fn step_in_group(group: Group, beats: u32, divisor: u32, finer: bool) -> Option<u32> {
    let length = f64::from(beats) / f64::from(divisor);
    let presets = group.presets();
    if finer { presets.into_iter().find(|p| 1.0 / f64::from(*p) < length) } else { presets.into_iter().rev().find(|p| 1.0 / f64::from(*p) > length) }
}

/// Only the wheel restricts fractions to a group.
pub fn step_spacing(group: Option<Group>, beats: u32, divisor: u32, finer: bool) -> Option<(u32, u32)> {
    if finer && beats > divisor {
        return WHOLE_BEATS.into_iter().rev().find(|n| n * divisor < beats).map(|n| (n, 1));
    }
    if !finer && beats >= divisor {
        return WHOLE_BEATS.into_iter().find(|n| n * divisor > beats).map(|n| (n, 1));
    }
    let d = match group {
        Some(group) => step_in_group(group, beats, divisor, finer)?,
        None => STOPS[step_stop(beats, divisor, if finer { Step::Finer } else { Step::Coarser })],
    };
    Some((1, d))
}

/// `divisorColour` (lazer's BindableBeatDivisor colours).
pub fn divisor_colour(divisor: u32) -> &'static str {
    match divisor {
        1 => "#ffffff",
        2 => "#ed1121",
        3 => "#8866ee",
        4 => "#66ccff",
        5 | 7 | 9 => "#b3d944",
        6 => "#eeaa00",
        8 => "#ffcc22",
        12 => "#cc6600",
        16 => "#6644cc",
        _ => "#ff0000",
    }
}

/// `snapColour`: a snap takes the colour of its divisor in lowest terms (2/4 is red like 1/2).
pub fn snap_colour(beats: u32, divisor: u32) -> &'static str {
    let (mut a, mut b) = (beats, divisor);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    divisor_colour(divisor.checked_div(a).unwrap_or(divisor))
}

fn colour(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::WHITE)
}

pub fn chip(ui: &mut egui::Ui, beats: u32, divisor: u32) {
    let p = crate::theme::palette();
    // Grayed out like the slider when its ui is disabled (Snap mode Objects).
    let enabled = ui.is_enabled();
    let ink = p.text;
    let g = ui.painter().layout_no_wrap(spacing_label(beats, divisor), crate::theme::semibold(13.0), ink);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(g.size().x + 16.0, 22.0), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, enabled, format!("Snap {}", g.text())));
    response.on_disabled_hover_text(crate::grid::GRID_SNAP_OFF_TIP);
    ui.painter().rect_filled(rect, crate::theme::RADIUS_SMALL, if enabled { p.selected } else { p.selected.gamma_multiply(0.5) });
    ui.painter().galley(egui::pos2(rect.left() + 8.0, rect.center().y - g.size().y / 2.0), g, ink);
}

pub const SLIDER_WIDTH: f32 = 174.0;
/// The snap slider's width when the ribbon is narrow: the same eight stops, closer together.
pub const NARROW_SLIDER_WIDTH: f32 = 70.0;
/// Leave space for named mode and tool buttons on the smallest single-row toolbar.
pub const COMPACT_SLIDER_WIDTH: f32 = 48.;

/// A track of the eight stops, each in its lazer colour (grey outside the wheel's group), with a
/// thumb at the nearest stop (hollow when the snap has no stop of its own, as 1/5 or 4/1). Click or
/// drag picks a stop; with keyboard focus the arrows step finer or coarser and Home and End jump to
/// the ends. Returns the beats and divisor picked when it differs from the snap.
pub fn slider(ui: &mut egui::Ui, beats: u32, divisor: u32, on: bool, group: Group, width: f32) -> Option<(u32, u32)> {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, ui.is_enabled(), "Snap divisor"));
    // Grayed out only in Snap mode Objects (its one caller, the ribbon's snap).
    let response = response
        .on_hover_text(format!("Snap {}{}", spacing_label(beats, divisor), if on { "" } else { ", snap off" }))
        .on_disabled_hover_text(crate::grid::GRID_SNAP_OFF_TIP);
    let pad = 7.0;
    let track_w = (rect.width() - pad * 2.0).max(1.0);
    let mut picked = None;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged()) {
        let k = stop_at(f64::from(((pos.x - (rect.left() + pad)) / track_w).clamp(0.0, 1.0)));
        picked = Some((1, STOPS[k]));
        // After a mouse pick the arrows seek again.
        response.surrender_focus();
    } else if ui.is_enabled() && response.has_focus() {
        let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
        let keys = [
            (egui::Key::ArrowRight, Step::Finer),
            (egui::Key::ArrowUp, Step::Finer),
            (egui::Key::ArrowLeft, Step::Coarser),
            (egui::Key::ArrowDown, Step::Coarser),
            (egui::Key::Home, Step::First),
            (egui::Key::End, Step::Last),
        ];
        picked = ui.input_mut(|i| {
            let &(_, step) = keys.iter().find(|(key, _)| i.consume_key(egui::Modifiers::NONE, *key))?;
            match step {
                Step::Finer | Step::Coarser => step_spacing(None, beats, divisor, step == Step::Finer),
                Step::First | Step::Last => Some((1, STOPS[step_stop(beats, divisor, step)])),
            }
        });
    }
    let index = nearest_stop(beats, divisor);
    let painter = ui.painter_at(rect.expand(4.0));
    let fade = |c: egui::Color32| if on && ui.is_enabled() { c } else { c.gamma_multiply(0.5) };
    let x = |k: usize| rect.left() + pad + track_w * k as f32 / (STOPS.len() - 1) as f32;
    let y = rect.center().y;
    // Under the mouse the line has the color of the snap, at rest that of every other slider.
    let detail = response.hovered() || response.has_focus() || response.dragged();
    let snap = fade(if detail { colour(snap_colour(beats, divisor)) } else { crate::theme::palette().accent_mark() });
    painter.hline(x(0)..=x(STOPS.len() - 1), y, egui::Stroke::new(4., fade(crate::theme::palette().selected)));
    painter.hline(x(0)..=x(index), y, egui::Stroke::new(4., snap));
    if detail {
        let presets = group.presets();
        for (k, stop) in STOPS.iter().enumerate() {
            let tick = if presets.contains(stop) { colour(divisor_colour(*stop)) } else { egui::Color32::from_gray(85) };
            painter.vline(x(k), y - 5. ..=y + 5., egui::Stroke::new(2., fade(tick)));
        }
    }
    if on_stop(beats, divisor) {
        painter.circle_filled(egui::pos2(x(index), y), 5., snap);
    } else {
        painter.circle(egui::pos2(x(index), y), 5., ui.visuals().extreme_bg_color, egui::Stroke::new(2., snap));
    }
    if response.has_focus() {
        painter.rect_stroke(rect.expand(2.0), crate::theme::RADIUS_SMALL, ui.visuals().selection.stroke, egui::StrokeKind::Outside);
    }
    // A move sends a change only when the stop differs from the snap (`changesSnap`).
    picked.filter(|&(b, d)| b * divisor != beats * d)
}

/// The Triplets button right of the snap slider: the word, or the notes' sign for a triplet (a 3 in
/// a bracket) when `compact`.
pub fn triplets_button(ui: &mut egui::Ui, on: bool, compact: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (fill, edge, lit) = crate::ribbon::active_face(&p);
    let ink = match (ui.is_enabled(), on) {
        (false, _) => crate::theme::off_ink(ui),
        (true, true) => lit,
        (true, false) => p.text,
    };
    let text = ui.painter().layout_no_wrap(if compact { "3" } else { "Triplets" }.to_owned(), crate::theme::semibold(if compact { 11.0 } else { 13.0 }), ink);
    let width = if compact { 18.0 } else { text.size().x + 16.0 };
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
    let (fill, edge) = match (on, r.hovered()) {
        (true, _) => (fill, edge),
        (false, true) => (p.hover, egui::Stroke::new(1.0, p.border)),
        (false, false) => (p.control, egui::Stroke::new(1.0, p.border)),
    };
    crate::chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, fill, edge);
    let c = rect.center();
    if compact {
        let line = egui::Stroke::new(1.0, ink);
        for side in [-1.0, 1.0] {
            ui.painter().hline(egui::Rangef::new(c.x + side * 4.0, c.x + side * 7.0).as_positive(), c.y, line);
            ui.painter().vline(c.x + side * 7.0, c.y..=c.y + 5.0, line);
        }
    }
    ui.painter().galley(c - text.size() / 2.0, text, ink);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, "Triplets"));
    r.on_hover_text("Triplets: step through 1/3, 1/6 and 1/12 with the wheel")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn name(group: Group) -> &'static str {
        match group {
            Group::Common => "common",
            Group::Triplets => "triplets",
            Group::Custom(_) => "custom",
        }
    }

    #[test]
    fn the_snap_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/snap.json")).unwrap();
        let u = |v: &Value| v.as_u64().unwrap() as u32;
        for x in c["stops"].as_array().unwrap() {
            let (b, d) = (u(&x[0]), u(&x[1]));
            assert_eq!(nearest_stop(b, d) as u64, x[2].as_u64().unwrap(), "{x}");
            assert_eq!(on_stop(b, d), x[3].as_bool().unwrap(), "{x}");
            let steps = [Some(Step::Finer), Some(Step::Finer), Some(Step::Coarser), Some(Step::Coarser), Some(Step::First), Some(Step::Last), None];
            for (step, want) in steps.iter().zip(x[4].as_array().unwrap()) {
                assert_eq!(step.map(|s| step_stop(b, d, s) as u64), want.as_u64(), "{x} {step:?}");
            }
            assert_eq!(snap_colour(b, d), x[5].as_str().unwrap(), "{x}");
        }
        for x in c["at"].as_array().unwrap() {
            assert_eq!(stop_at(x[0].as_f64().unwrap()) as u64, x[1].as_u64().unwrap(), "{x}");
        }
        for x in c["groups"].as_array().unwrap() {
            let group = match x[0].as_str().unwrap() {
                "common" => Some(Group::Common),
                "triplets" => Some(Group::Triplets),
                _ => None,
            };
            let next = next_group(group, u(&x[1]), u(&x[2]));
            assert_eq!(name(next), x[3].as_str().unwrap(), "{x}");
            let presets: Vec<u32> = x[4].as_array().unwrap().iter().map(u).collect();
            assert_eq!(next.presets(), presets, "{x}");
            assert_eq!(step_in_group(next, u(&x[1]), u(&x[2]), true).map(u64::from), x[5].as_u64(), "{x}");
            assert_eq!(step_in_group(next, u(&x[1]), u(&x[2]), false).map(u64::from), x[6].as_u64(), "{x}");
        }
        for x in c["colours"].as_array().unwrap() {
            assert_eq!(divisor_colour(u(&x[0])), x[1].as_str().unwrap());
        }
    }
}
