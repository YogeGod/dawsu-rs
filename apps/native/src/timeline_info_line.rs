//! Compact Cubase-style Top Info Line above the timeline (`Time | Lane | Volume | Set | Sample`).
//!
//! Renders a single 24 px strip whenever 1+ hits are selected in Hitsounds/Drums mode so mappers
//! can read and tweak hit volume without opening or scrolling the Left Inspector.

use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, RichText, Stroke};

fn format_clock(ms: f64) -> String {
    let clamped = ms.max(0.0).round() as u64;
    let mins = clamped / 60_000;
    let secs = (clamped % 60_000) / 1_000;
    let frac = clamped % 1_000;
    format!("{mins:02}:{secs:02}.{frac:03}")
}

/// Renders the compact Info Line strip at a constant height so selecting/deselecting hits never
/// shifts the timeline vertically under the pointer.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, drums_mode: bool) {
    let Some(scene) = scene else { return };
    let sel = scene.selection.as_ref().filter(|s| s.count > 0);
    let p = crate::theme::palette();
    let busy = app.is_busy() || app.is_stroke_open();

    let active_row = app.active_lane();
    let active_lane = scene.lanes.get(active_row);
    let drum_name = drums_mode
        .then(|| scene.drum_rows.as_ref()?.iter().find(|r| r.row == Some(active_row) || r.rows.contains(&active_row)).and_then(|r| r.name.as_deref()))
        .flatten();
    let lane_label = drum_name.map(str::to_owned).or_else(|| active_lane.map(|l| l.name.clone())).unwrap_or_else(|| "—".into());
    let set_label = active_lane.and_then(|l| l.group).unwrap_or("—");
    let sample_label = active_lane.and_then(|l| l.sample.as_deref()).unwrap_or("skin");

    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.set_min_height(20.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(RichText::new("Time").size(10.5).color(p.muted));
            let time_text = match sel {
                Some(s) if s.count == 1 => format_clock(s.start),
                Some(s) => format!("{} ({} hits)", format_clock(s.start), s.count),
                None => "—".to_owned(),
            };
            ui.label(RichText::new(time_text).size(11.0).monospace().color(if sel.is_some() { p.text } else { p.muted }));
            ui.separator();

            ui.label(RichText::new("Lane").size(10.5).color(p.muted));
            ui.label(RichText::new(&lane_label).size(11.0).strong().color(p.text));
            ui.separator();

            // Editable Volume % (commit once on drag end / focus loss so a drag is 1 Undo step).
            ui.label(RichText::new("Vol").size(10.5).color(p.muted));
            let draft_id = ui.make_persistent_id("timeline-info-line-vol-draft");
            if let Some(sel) = sel {
                let current_vol = sel.playback_summary.as_ref().and_then(|s| s.sounds.first()).map_or(100, |s| s.volume).clamp(0, 100);
                let mut vol = ui.data(|d| d.get_temp::<i32>(draft_id)).unwrap_or(current_vol);
                let resp = crate::controls::add_enabled(ui, !busy, egui::DragValue::new(&mut vol).range(0..=100).speed(0.5).suffix("%"));
                if resp.dragged() || resp.has_focus() {
                    ui.data_mut(|d| d.insert_temp(draft_id, vol));
                } else {
                    ui.data_mut(|d| d.remove::<i32>(draft_id));
                }
                if resp.drag_stopped() || resp.lost_focus() {
                    // The field shows one hit's volume; Enter gives it to every selected hit.
                    let entered = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if entered || vol != current_vol {
                        app.selection_volume(vol, false);
                    }
                    ui.data_mut(|d| d.remove::<i32>(draft_id));
                }
            } else {
                ui.data_mut(|d| d.remove::<i32>(draft_id));
                ui.label(RichText::new("—").size(11.0).color(p.muted));
            }
            ui.separator();

            ui.label(RichText::new("Set").size(10.5).color(p.muted));
            ui.label(RichText::new(set_label).size(11.0).color(p.secondary));
            ui.separator();

            ui.label(RichText::new("Sample").size(10.5).color(p.muted));
            ui.add(egui::Label::new(RichText::new(sample_label).size(11.0).monospace().color(p.secondary)).truncate());
        });
    });
}
