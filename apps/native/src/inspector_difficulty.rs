use super::*;

/// Right Zone `Difficulty` tab body: problem strip, coverage review, diff actions, and difficulty list.
pub fn show_difficulty_body(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Inspector, keys: bool) -> Option<Ask> {
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return None;
    };
    let busy = app.is_busy() || app.is_stroke_open();
    let path = app.document().map(|d| d.path.clone());
    let mut asked = None;
    egui::ScrollArea::vertical().id_salt("right-zone-difficulty").auto_shrink([false, false]).show(ui, |ui| {
        if let Some(mark) = crate::problems::show_strip(ui, &crate::problems::strip_data(app, scene, &state.objects, state.view.0, state.view.1)) {
            let index = if mark.orphaned { None } else { app.output_problems().iter().position(|p| p.target == scene.path && p.time == mark.time) };
            crate::problems::go_to_issue(app, mark.time, index);
        }
        if !app.preferences().show_set_merges && state.coverage_filter == crate::coverage::Filter::SetsMerged {
            state.coverage_filter = crate::coverage::Filter::All;
        }
        difficulty_checks::show(ui, app, &mut state.checks);
        crate::coverage::show(ui, app, scene, &mut state.coverage_filter);
        ui.add_space(6.0);
        let ready = !busy && !keys;
        if keys {
            ui.label(RichText::new("Switch to Hitsounds or Drums to run difficulty actions.").size(11.0).color(crate::theme::palette().muted));
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            if button(ui, ready, "Generate…").clicked() {
                asked = Some(Ask::Generate);
            }
            if button(ui, ready, "New…").clicked() {
                asked = Some(Ask::NewDifficulty);
            }
            if button(ui, ready, "Copy…").clicked() {
                asked = Some(Ask::Copy);
            }
            if button(ui, ready, "Merge settings…").clicked() {
                asked = Some(Ask::MergeSettings);
            }
        });
        ui.add_space(4.0);
        crate::inspector_playback_summary::show_difficulty_mute_slider_ends(ui, app, &mut state.slider_mute_cache, ready);
        ui.add_space(6.0);
        for difficulty in &scene.difficulties {
            let full = difficulty.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let short = crate::strip::label(difficulty);
            let current = path.as_deref() == Some(difficulty.as_path());
            if ui.selectable_label(current, short).on_hover_text(full).clicked() && !current {
                asked = Some(Ask::SwitchDifficulty(difficulty.clone()));
            }
        }
    });
    asked
}
