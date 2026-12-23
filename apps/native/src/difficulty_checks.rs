use super::*;
use dawsu_application::rc_audit::{Checks, Level, Outcome};
use std::time::Duration;
const LIMIT: usize = 200;
fn row(ui: &mut egui::Ui, app: &mut Application, level: &str, local: bool, message: &str, time: Option<f64>) {
    let color = match level {
        "Problem" | "Error" => ui.visuals().error_fg_color,
        "Warning" => ui.visuals().warn_fg_color,
        _ => ui.visuals().weak_text_color(),
    };
    let source = if local { " (dawsu! only)" } else { "" };
    let label = RichText::new(format!("● {level}{source}  {message}")).color(color);
    if let Some(ms) = time
        && ui.link(clock(ms)).clicked()
    {
        app.seek(ms);
    }
    ui.label(label);
}
fn remaining(ui: &mut egui::Ui, n: usize) {
    if n > LIMIT {
        ui.weak(format!("+{} more", n - LIMIT));
    }
}
pub(super) fn show(ui: &mut egui::Ui, app: &mut Application, state: &mut Checks) {
    let report = state.poll(app);
    if state.stopped() {
        ui.label("Live ranking checks stopped.");
        if ui.button("Retry checks").clicked() {
            state.retry();
            ui.ctx().request_repaint();
        }
        return;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(if state.running() || state.checking() { 250 } else { 3000 }));
    let Some(report) = report else {
        ui.weak("Checking Ranking Criteria…");
        return;
    };
    let [p, w, m] = report.counts;
    egui::CollapsingHeader::new("Ranking Criteria").id_salt(("ranking", app.document_generation())).icon(crate::controls::fold_arrow).default_open(p > 0).show(
        ui,
        |ui| {
            for f in report.findings.iter().take(LIMIT) {
                let name = match f.level {
                    Level::Problem => "Problem",
                    Level::Warning => "Warning",
                    Level::Minor => "Minor",
                };
                row(ui, app, name, f.dawsu_only, &f.message, f.time);
            }
            remaining(ui, report.findings.len());
        },
    );
    if report.findings.is_empty() {
        ui.weak("No issues found by live checks");
    } else {
        ui.weak(format!("{p} problems · {w} warnings · {m} minor"));
    }
    if app.has_dirty_beatmap() {
        ui.weak("Save first. Mapset Verifier reads the files on disk.");
    }
    if crate::controls::add_enabled(ui, !report.practice && !state.running(), egui::Button::new("Verify with Mapset Verifier").wrap()).clicked() {
        state.verify(app);
        ui.ctx().request_repaint();
    }
    if report.practice {
        ui.weak("Verification is off for practice maps.");
    }
    if state.running() {
        ui.label("Checking…");
    }
    if let Some(outcome) = state.result() {
        verifier_result(ui, app, &outcome, state.stale(app), &report.version);
    }
}

const STALE: &str = "Results are from before your last change. Verify again.";
fn verifier_result(ui: &mut egui::Ui, app: &mut Application, outcome: &Outcome, stale: bool, version: &str) {
    match outcome {
        Outcome::Offline => {
            ui.label("Mapset Verifier is offline. Open it and try again.");
        }
        Outcome::Failed(error) => {
            ui.label(format!("Verification failed. {error} Please retry."));
        }
        Outcome::Ready(r) => {
            if stale {
                ui.weak(STALE);
            }
            let [p, w, m, e] = r.counts;
            ui.label(format!("Mapset Verifier · {p} problems · {w} warnings · {m} minor · {e} errors"));
            let mut group = None;
            for item in r.rows.iter().filter(|item| matches!(item.level.as_str(), "Problem" | "Warning" | "Error" | "Minor")).take(LIMIT) {
                if group != Some(&item.category) {
                    ui.strong(&item.category);
                    group = Some(&item.category)
                }
                row(ui, app, &item.level, false, &item.message, item.seek(version).map(|t| t as f64));
            }
            remaining(ui, r.counts.iter().sum());
        }
    }
}

#[test]
fn stale_verifier_results_keep_counts_and_offline_keeps_its_hint() {
    use egui_kittest::{Harness, kittest::Queryable};
    let harness = Harness::builder().allow_missing_glyphs().build_ui(|ui| {
        let mut app = Application::headless();
        verifier_result(ui, &mut app, &Outcome::Ready(Default::default()), true, "Hard");
        verifier_result(ui, &mut app, &Outcome::Offline, true, "Hard");
    });
    harness.get_by_label(STALE);
    harness.get_by_label("Mapset Verifier · 0 problems · 0 warnings · 0 minor · 0 errors");
    harness.get_by_label("Mapset Verifier is offline. Open it and try again.");
}
