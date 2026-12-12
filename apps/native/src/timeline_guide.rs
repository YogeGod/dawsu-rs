//! Read-only Reference Guide strip directly beneath `Song · objects` (`M4`).
//!
//! Displays a reference difficulty's gameplay object timestamps from `SiblingObjectCache`
//! without UI-thread `.osu` parsing, disk I/O, or document mutations.

use crate::timeline::{Action, View};
use dawsu_application::Application;
use dawsu_application::guide::{GuideChoice, GuideObject, GuideObjectKind};
use eframe::egui::{self, Pos2, Rect, Sense, Stroke};
use std::ops::Range;

pub const GUIDE_H: f32 = 22.0;

pub fn height(app: &Application, keys_active: bool) -> f32 {
    if !keys_active && app.guide_objects().is_some() { GUIDE_H } else { 0.0 }
}

pub(crate) fn visible_range(objects: &[GuideObject], lo_ms: f64, hi_ms: f64) -> Range<usize> {
    let lo = objects.partition_point(|obj| obj.time_ms < lo_ms);
    let hi = objects.partition_point(|obj| obj.time_ms <= hi_ms).max(lo);
    lo..hi
}

pub(crate) fn format_tooltip(version: &str, obj: GuideObject) -> String {
    let kind = match obj.kind {
        GuideObjectKind::Circle => "Circle",
        GuideObjectKind::SliderHead => "Slider head",
        GuideObjectKind::SliderRepeat => "Slider repeat",
        GuideObjectKind::SliderTail => "Slider tail",
        GuideObjectKind::SpinnerEnd => "Spinner end",
    };
    let total_ms = obj.time_ms.max(0.0).round() as u64;
    let mins = total_ms / 60_000;
    let secs = (total_ms % 60_000) / 1000;
    let millis = total_ms % 1000;
    format!("{version} · {kind} at {mins:02}:{secs:02}.{millis:03}")
}

#[expect(clippy::too_many_arguments, reason = "renders guide header selector and culled track ticks")]
pub fn show(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    app: &Application,
    view: &View,
    guide_rect: Rect,
    time_left: f32,
    song_splitter_active: bool,
    actions: &mut Vec<Action>,
) {
    if guide_rect.height() <= 0.0 {
        return;
    }
    let Some((active_label, objects)) = app.guide_objects() else {
        return;
    };
    let p = &crate::theme::palette();
    let guide_head = Rect::from_min_max(guide_rect.min, Pos2::new(time_left, guide_rect.bottom()));
    let guide_track = Rect::from_min_max(Pos2::new(time_left, guide_rect.top()), guide_rect.max);

    painter.rect_filled(guide_head, 0.0, p.panel);
    painter.rect_filled(guide_track, 0.0, crate::timeline_ux::blend(p.canvas, p.panel, 0.6));
    painter.hline(guide_rect.x_range(), guide_rect.bottom() - 0.5, Stroke::new(1.0, p.border));
    painter.vline(time_left - 0.5, guide_rect.y_range(), Stroke::new(1.0, p.border));

    let head_inner =
        Rect::from_min_max(Pos2::new(guide_head.left() + 6.0, guide_head.top() + 3.0), Pos2::new(guide_head.right() - 6.0, guide_head.bottom() - 1.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(head_inner), |ui| {
        ui.spacing_mut().interact_size.y = head_inner.height().max(16.0);
        ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
        let combo = egui::ComboBox::from_id_salt("reference-guide-diff")
            .width(head_inner.width().max(40.0))
            .height(220.0)
            .truncate()
            .selected_text(egui::RichText::new(format!("Guide: {active_label}")).size(11.5).color(p.secondary))
            .show_ui(ui, |ui| {
                let current = app.guide_choice();
                if ui.selectable_label(matches!(current, GuideChoice::Auto), "Auto").clicked() {
                    actions.push(Action::SetGuideDifficulty(GuideChoice::Auto));
                }
                if ui.selectable_label(matches!(current, GuideChoice::Off), "None (hide)").clicked() {
                    actions.push(Action::SetGuideDifficulty(GuideChoice::Off));
                }
                let diffs = app.guide_diffs();
                if !diffs.is_empty() {
                    ui.separator();
                    for (version, path, count) in diffs {
                        let selected = matches!(current, GuideChoice::File(p) if p == &path);
                        let label = format!("{version} ({count})");
                        if ui.selectable_label(selected, label).clicked() {
                            actions.push(Action::SetGuideDifficulty(GuideChoice::File(path)));
                        }
                    }
                }
            });
        combo.response.on_hover_text("Read-only reference guide difficulty (click ticks to seek)");
    });

    let width = guide_track.width().max(0.0);
    let pad_ms = 8.0 * view.ms_per_px;
    let visible = visible_range(objects, view.start_ms - pad_ms, view.ms_of(width) + pad_ms);
    let track_painter = painter.with_clip_rect(guide_track);
    let cy = guide_track.center().y;
    let tick_muted = p.muted;
    let tick_soft = p.secondary.gamma_multiply(0.75);
    let tick_dim = p.disabled;
    for obj in &objects[visible.clone()] {
        let x = time_left + view.x_of(obj.time_ms);
        match obj.kind {
            GuideObjectKind::Circle => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(3.0, 12.0)), crate::theme::RADIUS_MARK, tick_muted);
            }
            GuideObjectKind::SliderHead => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(3.5, 13.0)), crate::theme::RADIUS_MARK, tick_soft);
            }
            GuideObjectKind::SliderRepeat => {
                track_painter.circle_filled(Pos2::new(x, cy), 2.2, tick_muted);
            }
            GuideObjectKind::SliderTail => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(2.5, 10.0)), crate::theme::RADIUS_MARK, tick_dim);
            }
            GuideObjectKind::SpinnerEnd => {
                track_painter.rect_filled(Rect::from_center_size(Pos2::new(x, cy), egui::vec2(3.0, 14.0)), crate::theme::RADIUS_MARK, tick_dim);
            }
        }
    }

    let track_resp = ui.interact(guide_track, ui.scope_id().with("reference-guide-track"), Sense::click());
    track_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Reference guide: {active_label}")));

    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let hovered_obj =
        pointer_pos.filter(|pos| guide_track.contains(*pos) && ui.ctx().layer_id_at(*pos).is_none_or(|l| l.order == egui::Order::Background)).and_then(|pos| {
            let ms = view.ms_of(pos.x - time_left);
            let reach_ms = 8.0 * view.ms_per_px;
            let near = visible_range(objects, ms - reach_ms, ms + reach_ms);
            objects[near].iter().min_by(|a, b| (a.time_ms - ms).abs().total_cmp(&(b.time_ms - ms).abs())).copied()
        });

    if hovered_obj.is_some() && !song_splitter_active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let clicked = if let Some(obj) = hovered_obj {
        track_resp.on_hover_text(format_tooltip(active_label, obj)).clicked()
    } else {
        track_resp.on_hover_text(format!("{active_label} · Read-only reference guide (click to seek)")).clicked()
    };

    if clicked && !song_splitter_active {
        if let Some(obj) = hovered_obj {
            actions.push(Action::Seek(obj.time_ms));
        } else if let Some(pos) = ui.input(|i| i.pointer.interact_pos()).filter(|p| guide_track.contains(*p)) {
            let raw_ms = view.ms_of(pos.x - time_left).max(0.0);
            actions.push(Action::Seek(raw_ms));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smoke_tests::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until};
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;
    use std::fs;
    use std::time::Duration;

    fn sample_osu(version: &str, objects: &[&str]) -> String {
        let mut out = format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Guide Test\nArtist: dawsu!\nCreator: Tests\nVersion: {version}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n"
        );
        for obj in objects {
            out.push_str(obj);
            out.push('\n');
        }
        out
    }

    #[test]
    fn visible_range_culls_with_partition_point_and_formats_tooltip() {
        let objects = vec![
            GuideObject { time_ms: 500.0, kind: GuideObjectKind::Circle },
            GuideObject { time_ms: 1000.0, kind: GuideObjectKind::SliderHead },
            GuideObject { time_ms: 1500.0, kind: GuideObjectKind::SliderRepeat },
            GuideObject { time_ms: 2000.0, kind: GuideObjectKind::SliderTail },
            GuideObject { time_ms: 65_123.0, kind: GuideObjectKind::SpinnerEnd },
        ];
        let range = visible_range(&objects, 1000.0, 2000.0);
        assert_eq!(range, 1..4);
        assert_eq!(format_tooltip("Insane", objects[0]), "Insane · Circle at 00:00.500");
        assert_eq!(format_tooltip("Insane", objects[4]), "Insane · Spinner end at 01:05.123");
    }

    #[test]
    fn kittest_reference_guide_renders_switches_diffs_seeks_and_suppresses_in_keysounds() {
        let scratch = Scratch::new("kittest-reference-guide");
        let (hs, hard) = copy_synthetic_multi_diff(&scratch);
        let insane = hs.parent().unwrap().join("dawsu! - Journey (Tests) [Insane].osu");
        fs::write(
            &insane,
            sample_osu(
                "Insane",
                &[
                    "256,192,1200,1,0,0:0:0:0:",
                    "256,192,1600,1,0,0:0:0:0:",
                    "256,192,2000,1,0,0:0:0:0:",
                    "256,192,2400,1,0,0:0:0:0:",
                    "256,192,2800,1,0,0:0:0:0:",
                ],
            ),
        )
        .unwrap();

        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, hs.clone());
        step_until(&mut harness, Duration::from_secs(5), |n| n.app.guide_objects().is_some());
        harness.run_steps(2);

        // Auto picks Insane (5 objects > Hard's 4 objects).
        assert_eq!(harness.state().app.guide_objects().map(|(l, _)| l), Some("Insane"));
        assert!(!harness.state().app.is_dirty());

        // Dropdown renders as "Guide: Insane"; switch to Hard (4).
        let guide_combo = harness.get_by_value("Guide: Insane");
        guide_combo.click();
        harness.run_steps(2);
        harness.get_by_label("Hard (4)").click();
        harness.run_steps(3);
        assert!(
            matches!(
                harness.state().app.guide_choice(),
                GuideChoice::File(p)
                    if fs::canonicalize(p).ok().zip(fs::canonicalize(&hard).ok()).is_some_and(|(a, b)| a == b)
                        || dawsu_foundation::display_path(p).eq_ignore_ascii_case(&dawsu_foundation::display_path(&hard))
            ),
            "expected File({hard:?}), got {:?}",
            harness.state().app.guide_choice()
        );
        assert_eq!(harness.state().app.guide_objects().map(|(l, _)| l), Some("Hard"));

        // Click on a Guide tick in the track (Hard has a circle at 2500 ms).
        let track_node = harness.get_by_label("Reference guide: Hard");
        let track_rect = track_node.rect();
        let time_left = harness.state().view.drop_geom.time_left;
        let tick_x = time_left + harness.state().view.x_of(2500.0);
        let click_pos = Pos2::new(tick_x, track_rect.center().y);
        assert!(track_rect.contains(click_pos), "tick_x {tick_x} should lie inside {track_rect:?}");
        harness.input_mut().events.push(egui::Event::PointerMoved(click_pos));
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: click_pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: click_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(3);
        assert!((harness.state().app.position_ms() - 2500.0).abs() < 1e-3, "clicking guide tick seeks playhead to 2500 ms");
        assert!(!harness.state().app.is_dirty(), "clicking guide track must never dirty document");
        assert!(!harness.state().view.ruler_scrubbing, "guide track click must not start ruler scrub");

        // Keysounds mode suppresses the Guide row completely.
        harness.state_mut().open_keysounds_mode();
        harness.run_steps(3);
        assert!(harness.query_by_label("Reference guide: Hard").is_none());
        assert!(harness.query_by_value("Guide: Hard").is_none());
        harness.state_mut().keys_mode = false;
        harness.run_steps(3);
        assert!(harness.query_by_label("Reference guide: Hard").is_some());

        // View > Reference guide toggles Off and back to Auto.
        click_menu_item(&mut harness, "View", "Reference guide");
        assert_eq!(harness.state().app.guide_choice(), &GuideChoice::Off);
        assert!(harness.query_by_label("Reference guide: Hard").is_none());
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        click_menu_item(&mut harness, "View", "Reference guide");
        assert_eq!(harness.state().app.guide_choice(), &GuideChoice::Auto);
        assert_eq!(harness.state().app.guide_objects().map(|(l, _)| l), Some("Insane"));
        assert!(harness.query_by_label("Reference guide: Insane").is_some());
    }
}
