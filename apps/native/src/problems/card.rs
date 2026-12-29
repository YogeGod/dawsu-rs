//! The problem that Next problem, F8 or the Save summary went to: which one it is, where, why, and what
//! to do. It sits above the status bar, so it stays in view after the jump.

use dawsu_application::Application;
use eframe::egui::{self, RichText};
use std::sync::Arc;

/// The status bar and the open details share one summary. Rebuilding the list of unsaved
/// hits can visit the map, so keep it out of idle and playback frames.
pub(crate) struct Review {
    key: (dawsu_application::ViewStateToken, u64),
    pub(crate) count: usize,
    pub(crate) tip: String,
    shown: Option<(usize, usize, dawsu_application::OutputProblem)>,
}

pub(crate) fn review(ctx: &egui::Context, app: &Application) -> Arc<Review> {
    let id = egui::Id::unique("save-check-summary");
    let key = (app.view_state_token().without_transport(), app.output_save_revision());
    if let Some(review) = ctx.data(|d| d.get_temp::<Arc<Review>>(id)).filter(|r| r.key == key) {
        return review;
    }
    let problems = app.output_problems();
    let messages: Vec<_> = problems.iter().map(|pr| pr.message.as_str()).collect();
    let review = Arc::new(Review { key, count: problems.len(), tip: crate::status::problem_tooltip(&messages), shown: app.shown_problem() });
    ctx.data_mut(|d| d.insert_temp(id, review.clone()));
    review
}

/// "[Hard] · 00:01.000".
fn place(target: &std::path::Path, time: f64) -> String {
    let at = if time.is_finite() { super::signed_clock(time) } else { "no time in the song".into() };
    format!("[{}] · {at}", crate::export::difficulty_name(target))
}

fn height_id() -> egui::Id {
    egui::Id::unique("problem-details-height")
}

/// How much of the window the details take in this frame. Messages sit above them.
pub(crate) fn height(ctx: &egui::Context) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|data| data.get_temp::<(u64, f32)>(height_id())).filter(|(of, _)| *of == frame).map_or(0.0, |(_, height)| height)
}

pub fn show(ui: &mut egui::Ui, app: &mut Application) {
    let review = review(ui.ctx(), app);
    let Some((index, count, problem)) = &review.shown else { return };
    let p = crate::theme::palette();
    let frame = egui::Frame::new().fill(p.chrome).inner_margin(egui::Margin::symmetric(12, 6));
    let panel = egui::Panel::bottom("problem-details").resizable(false).frame(frame).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let busy = app.is_busy();
        ui.horizontal(|ui| {
            let check = if app.problems_are_from_last_save() { "Last Save" } else { "Save check" };
            let title = format!("{check} · {} of {count}", index + 1);
            ui.label(RichText::new(title).size(12.5).family(crate::theme::semi_family()).color(p.warning));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    app.close_problem();
                }
                if *count > 1 {
                    for (name, tip, command) in [("Next ›", "F8", "nextProblem"), ("‹ Previous", "Shift+F8", "previousProblem")] {
                        if crate::controls::add_enabled(ui, !busy, egui::Button::new(name).small()).on_hover_text(tip).clicked() {
                            app.command(command);
                        }
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(place(&problem.target, problem.time)).size(12.5).color(p.secondary)).truncate());
                });
            });
        });
        ui.add(egui::Label::new(RichText::new(&problem.message).size(12.5).color(p.text)).wrap());
        ui.add(egui::Label::new(RichText::new(format!("What to do: {}", problem.next_step)).size(12.5).color(p.secondary)).wrap());
    });
    let drawn = (ui.ctx().cumulative_frame_nr(), panel.response.rect.height());
    ui.data_mut(|data| data.insert_temp(height_id(), drawn));
}
