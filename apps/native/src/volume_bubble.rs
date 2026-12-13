//! The volume bubble (Tauri `lib/volumeBubble.js`, `VolumeBubble.svelte`): over the volume lane,
//! the bar under the pointer shows its volume and time above it; a double-click on a bar opens a
//! box to type the volume, Enter (or a click away) sets it, Escape leaves it.
//!
//! The bubble reads the bar native draws, each moment's loudest hit; Tauri's picks the hit of the
//! visible or active lane (`visibleVolumeLanes`), which native's volume lane does not split by.

use crate::colour::js_round;
use eframe::egui::{self, Align2, Pos2, Rect, RichText};

pub const VOLUME_MIN: i32 = 5;
pub const VOLUME_MAX: i32 = 100;
/// Tauri's `hitHalfWidth`: how near, in pixels, the pointer must be to a bar.
const HIT_HALF_WIDTH: f64 = 10.0;

/// `parseVolumeInput`: "65", "65%" or " 3 " as a volume within 5 to 100; none when not a number.
pub fn parse_volume_input(raw: &str) -> Option<i32> {
    let t = raw.trim();
    let cleaned = t.strip_suffix('%').unwrap_or(t).trim();
    let digits = cleaned.strip_prefix('-').unwrap_or(cleaned);
    let (whole, fraction) = digits.split_once('.').map_or((digits, None), |(w, f)| (w, Some(f)));
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !number(whole) || fraction.is_some_and(|f| !number(f)) {
        return None;
    }
    let v: f64 = cleaned.parse().ok()?;
    Some((js_round(v) as i32).clamp(VOLUME_MIN, VOLUME_MAX))
}

/// `formatVolumeTime`: `m:ss.mmm`.
pub fn format_volume_time(ms: f64) -> String {
    let safe = js_round(ms).max(0.0) as u64;
    format!("{}:{:02}.{:03}", safe / 60000, safe % 60000 / 1000, safe % 1000)
}

/// `placeVolumeBubble`: above the bar's top, below it near the window's top, kept 64 px inside
/// the window's sides. Returns x, y and whether it is below.
pub fn place_volume_bubble(bar_x: f32, bar_top_y: f32, viewport_width: f32) -> (f32, f32, bool) {
    let margin: f32 = 64.0;
    let x = (bar_x.round()).min(margin.max(viewport_width - margin)).max(margin);
    let below = bar_top_y < 56.0;
    (x, (if below { bar_top_y + 14.0 } else { bar_top_y - 10.0 }).round(), below)
}

/// The bar nearest `ms` within `tolerance` (strictly), from bars sorted by time.
pub fn nearest(bars: &[(f64, i32)], ms: f64, tolerance: f64) -> Option<(f64, i32)> {
    bars.iter().copied().filter(|(t, _)| (t - ms).abs() < tolerance).min_by(|a, b| (a.0 - ms).abs().total_cmp(&(b.0 - ms).abs()))
}

/// The box being typed in: the moment, its volume and the text.
#[derive(Clone, Default)]
struct Editing {
    bar: Option<(f64, i32)>,
    draft: String,
    focused: bool,
}

/// Draws the bubble over `lane` and returns the moment and volume a typed edit sets. `hover` is
/// the pointer while it is over the lane and nothing covers it; `x_of` puts a time on the screen,
/// `ms_of` a screen x on the time axis.
#[expect(clippy::too_many_arguments, reason = "the lane's geometry and pointer, each the timeline's")]
pub fn show(
    ui: &mut egui::Ui,
    bars: &[(f64, i32)],
    lane: Rect,
    ms_per_px: f64,
    x_of: impl Fn(f64) -> f32,
    ms_of: impl Fn(f32) -> f64,
    hover: Option<Pos2>,
    double: bool,
) -> Option<(f64, i32)> {
    let id = ui.scope_id().with("volume-bubble");
    let mut editing: Editing = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let near = |p: Pos2| nearest(bars, ms_of(p.x), HIT_HALF_WIDTH * ms_per_px);
    if double && let Some(bar) = hover.and_then(near) {
        editing = Editing { bar: Some(bar), draft: bar.1.to_string(), focused: false };
    }
    let mut set = None;
    let shown = editing.bar.or_else(|| hover.and_then(near));
    if let Some((ms, volume)) = shown {
        let bar_top = lane.bottom() - lane.height() * volume as f32 / 100.0;
        let (x, y, below) = place_volume_bubble(x_of(ms), bar_top, ui.ctx().content_rect().width());
        let p = crate::theme::palette();
        let pivot = if below { Align2::CENTER_TOP } else { Align2::CENTER_BOTTOM };
        egui::Area::new(id.with("area")).order(egui::Order::Tooltip).pivot(pivot).fixed_pos(Pos2::new(x, y)).interactable(editing.bar.is_some()).show(
            ui.ctx(),
            |ui| {
                egui::Frame::new()
                    .fill(p.chrome)
                    .stroke(egui::Stroke::new(1.0, p.accent))
                    .corner_radius(crate::theme::RADIUS_SMALL)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if editing.bar.is_some() {
                                let edit = ui.add(egui::TextEdit::singleline(&mut editing.draft).desired_width(36.0)).on_hover_text("Hit volume percent");
                                if !editing.focused {
                                    edit.request_focus();
                                    editing.focused = true;
                                }
                                ui.label("%");
                                if edit.lost_focus() {
                                    // Escape leaves the volume; Enter or a click away sets it (Tauri's blur commits).
                                    if !ui.input(|i| i.key_pressed(egui::Key::Escape))
                                        && let Some(value) = parse_volume_input(&editing.draft).filter(|v| *v != volume)
                                    {
                                        set = Some((ms, value));
                                    }
                                    editing = Editing::default();
                                }
                            } else {
                                ui.label(RichText::new(format!("{volume}%")).monospace());
                                ui.label(RichText::new(format_volume_time(ms)).monospace().color(p.secondary));
                            }
                        });
                    });
            },
        );
    }
    ui.data_mut(|d| d.insert_temp(id, editing));
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's volume-bubble test, case for case (the markup cases aside).
    #[test]
    fn the_bubble_reads_and_places_as_tauri_s() {
        assert_eq!(parse_volume_input("65"), Some(65));
        assert_eq!(parse_volume_input(" 82% "), Some(82));
        assert_eq!(parse_volume_input("2"), Some(5));
        assert_eq!(parse_volume_input("150"), Some(100));
        assert_eq!(parse_volume_input("49.6"), Some(50));
        assert_eq!(parse_volume_input(""), None);
        assert_eq!(parse_volume_input("abc"), None);
        assert_eq!(parse_volume_input("1e2"), None);
        assert_eq!(parse_volume_input("-3"), Some(5));

        assert_eq!(place_volume_bubble(300.0, 400.0, 1200.0), (300.0, 390.0, false));
        assert_eq!(place_volume_bubble(20.0, 30.0, 1200.0), (64.0, 44.0, true));
        assert_eq!(format_volume_time(72500.0), "1:12.500");

        // `volumeBubbleAtMoment`'s pick: the nearest bar within the tolerance, none beyond it.
        let bars = [(1500.0, 75), (2000.0, 100)];
        assert_eq!(nearest(&bars, 1502.0, 5.0001), Some((1500.0, 75)));
        assert_eq!(nearest(&bars, 2000.0, 5.0001), Some((2000.0, 100)));
        assert_eq!(nearest(&bars, 9999.0, 5.0001), None);
    }
}
