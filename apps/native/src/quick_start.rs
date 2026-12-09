//! The first-run Quick start tour (MAP.md W4-4, Tauri `QuickStartTour.svelte` and
//! `lib/quickStart.js`): five cards with Back, Next and Skip tour. It opens by itself once, the
//! first time a map is open; Help › Quick start tour opens it again. "Done" is kept on this
//! computer (a marker file in the data folder, where Tauri uses its localStorage).

use eframe::egui::{self, RichText};

/// `stepsFor`: the cards' titles and bodies, with the Draw key of the current shortcuts.
pub fn steps_for(draw_key: Option<&str>) -> [(&'static str, String); 5] {
    let draw = draw_key.map_or_else(|| "Draw".to_string(), |k| format!("Draw ({k})"));
    [
        ("Pick a sound for each row", "Open the Side Panel on the right (View › Side Panel); its Media tab holds your samples. Click one to hear it, then Select to give the active row its sound.".into()),
        ("Draw a hit on a circle", format!("Each row plays one sound. With {draw}, click a row under a circle and the hit snaps onto it. Press Space to hear it with the song.")),
        ("Set how loud each hit is", "Open Volume and Mixer under the timeline. Drag a bar up or down to change a hit's volume; hits at one moment move together.".into()),
        ("Check the difficulty", "The Difficulty card in the Inspector marks problems in this difficulty. Generate…, New… and Copy… fill other difficulties from it.".into()),
        ("Save and export", "Save writes the hitsounds into the .osu file. Export… copies your hitsounds into the other difficulties.".into()),
    ]
}

pub const STEP_COUNT: usize = 5;

/// Interactive action requested by clicking "Show me" on a Quick Start card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickStartAsk {
    OpenMediaPanel,
    SelectDrawTool,
    OpenMixer,
    OpenDifficultyTab,
    OpenExport,
}

/// Maps 1-based Quick Start card index to its "Show me" action.
pub fn ask_for_step(step: usize) -> QuickStartAsk {
    match clamp_step(step as f64) {
        1 => QuickStartAsk::OpenMediaPanel,
        2 => QuickStartAsk::SelectDrawTool,
        3 => QuickStartAsk::OpenMixer,
        4 => QuickStartAsk::OpenDifficultyTab,
        _ => QuickStartAsk::OpenExport,
    }
}

/// First hit object timestamp in `song`, falling back to the first moment timestamp if a difficulty
/// has no gameplay objects (such as a `[Hitsounds]` diff).
pub fn first_object_target_ms(song: &crate::timeline::Song) -> Option<f64> {
    song.objects
        .iter()
        .map(|&(_, time)| time)
        .filter(|t| t.is_finite())
        .min_by(f64::total_cmp)
        .or_else(|| song.moments.iter().map(|&(time, _)| time).filter(|t| t.is_finite()).min_by(f64::total_cmp))
}

/// Best seek target for Step 4 ("Check the difficulty"): first empty-object coverage issue, else
/// first coverage/output problem, else first slider tail (so bundled practice `[Hard].osu` with 0
/// empty moments still lands on a meaningful spot), else the first hit object.
pub fn difficulty_target_ms(
    app: &dawsu_application::Application,
    scene: Option<&dawsu_application::view::SceneSnapshot>,
    song: &crate::timeline::Song,
) -> Option<f64> {
    if let Some(scene) = scene {
        let issues = crate::coverage::analyze(&crate::coverage::moments(scene)).issues;
        if let Some(issue) = issues.iter().find(|i| i.empty).or_else(|| issues.first()) {
            return Some(issue.time.max(0.0));
        }
    }
    if let Some(problem) = app.output_problems().first() {
        return Some(problem.time.max(0.0));
    }
    if let Some(tail_ms) = song.gameplay_spans.iter().find(|s| s.0 == "slider" && s.2.is_finite()).map(|s| s.2) {
        return Some(tail_ms.max(0.0));
    }
    first_object_target_ms(song).map(|t| t.max(0.0))
}

/// `clampStep`: steps are 1-based, as the header shows them.
pub fn clamp_step(step: f64) -> usize {
    let s = if step.is_finite() { step.trunc() } else { 0.0 };
    if s < 1.0 { 1 } else { (s as usize).min(STEP_COUNT) }
}

/// `shouldAutoOpen`: with a map open, not over the start screen or the first-launch preset choice,
/// and not done before.
pub fn should_auto_open(has_document: bool, show_home: bool, first_launch: bool, done: bool) -> bool {
    has_document && !show_home && !first_launch && !done
}

fn done_marker() -> std::path::PathBuf {
    dawsu_application::data_folder().join("quick-start-done")
}

#[derive(Default)]
pub struct QuickStart {
    /// The card showing (1 to 5), or 0 when closed.
    pub step: usize,
    /// The one automatic check has happened.
    checked: bool,
}

impl QuickStart {
    pub fn open(&mut self) {
        self.step = 1;
    }

    /// Closed, with the one automatic check already done: the tour never opens by itself.
    /// Headless tests use it, because the "done" marker lives in the real data folder, so a
    /// fresh machine (CI) would otherwise open the tour over the editor and swallow test input.
    #[cfg(test)]
    pub(crate) fn without_auto_open() -> Self {
        Self { step: 0, checked: true }
    }

    fn finish(&mut self) {
        let _ = dawsu_foundation::safe_write::write_new(&done_marker(), b"1");
        self.step = 0;
    }
}

/// Opens the tour by itself the first time a map is open, then draws it while it is open.
/// Returns `Some(QuickStartAsk)` when the user clicks "Show me" on the active card.
pub fn show(ctx: &egui::Context, app: &dawsu_application::Application, home: bool, draw_key: Option<&str>, tour: &mut QuickStart) -> Option<QuickStartAsk> {
    if !tour.checked && tour.step == 0 && app.document().is_some() {
        tour.checked = true;
        if should_auto_open(true, home, app.first_launch(), done_marker().is_file()) {
            tour.open();
        }
    }
    if tour.step == 0 {
        return None;
    }
    let p = crate::theme::palette();
    let gold = egui::Color32::from_rgb(0xef, 0xc1, 0x6a);
    let card_bg = egui::Color32::from_rgb(0x29, 0x29, 0x29);
    let pill_off = egui::Color32::from_rgb(0x45, 0x45, 0x45);
    let back_bg = egui::Color32::from_rgb(0x3c, 0x3c, 0x3c);
    let step = clamp_step(tour.step as f64);
    let steps = steps_for(draw_key);
    let (title, body) = &steps[step - 1];
    let last = step == STEP_COUNT;
    let mut asked = None;
    egui::Window::new("Quick start")
        .id(egui::Id::unique("quick-start"))
        .title_bar(false)
        .resizable(false)
        .frame(egui::Frame::new().fill(card_bg).stroke(egui::Stroke::new(1.0, gold)).corner_radius(8).inner_margin(egui::Margin::same(16)))
        .fixed_size([380.0, 0.0])
        .anchor(egui::Align2::CENTER_TOP, [0.0, 112.0])
        .show(ctx, |ui| {
            ui.set_width(348.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("QUICK START · {step} OF {STEP_COUNT}")).size(11.0).family(crate::theme::semi_family()).color(gold));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for i in (0..STEP_COUNT).rev() {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 4.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, if i < step { gold } else { pill_off });
                    }
                });
            });
            ui.label(RichText::new(*title).size(15.0).family(crate::theme::semi_family()).color(p.text));
            ui.label(RichText::new(body).size(13.0).color(p.secondary));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // A clicked button lets go of focus, so Space plays the song instead of pressing it again.
                let back_enabled = step > 1;
                let bg_ink = if back_enabled { p.text } else { p.disabled };
                let bg_g = ui.painter().layout_no_wrap("Back".into(), crate::theme::medium(12.0), bg_ink);
                let (br, back) =
                    ui.allocate_exact_size(egui::vec2(bg_g.size().x + 24.0, 30.0), if back_enabled { egui::Sense::click() } else { egui::Sense::hover() });
                back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, back_enabled, "Back"));
                let bfill = if !back_enabled {
                    egui::Color32::from_rgb(0x32, 0x32, 0x32)
                } else if back.hovered() {
                    egui::Color32::from_rgb(0x4a, 0x4a, 0x4a)
                } else {
                    back_bg
                };
                ui.painter().rect_filled(br, egui::CornerRadius::same(6), bfill);
                ui.painter().galley(egui::pos2(br.center().x - bg_g.size().x * 0.5, br.center().y - bg_g.size().y * 0.5), bg_g, bg_ink);
                if back_enabled && back.clicked() {
                    back.surrender_focus();
                    tour.step = clamp_step(step as f64 - 1.0);
                }
                let next_ink = egui::Color32::from_rgb(0x11, 0x11, 0x11);
                let next_label = if last { "Done" } else { "Next" };
                let ng = ui.painter().layout_no_wrap(next_label.into(), crate::theme::semibold(12.0), next_ink);
                let (nr, next) = ui.allocate_exact_size(egui::vec2(ng.size().x + 28.0, 30.0), egui::Sense::click());
                next.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, next_label));
                let nfill = if next.hovered() { egui::Color32::from_rgb(0xf6, 0xd0, 0x82) } else { gold };
                ui.painter().rect_filled(nr, egui::CornerRadius::same(6), nfill);
                ui.painter().galley(egui::pos2(nr.center().x - ng.size().x * 0.5, nr.center().y - ng.size().y * 0.5), ng, next_ink);
                if next.clicked() {
                    next.surrender_focus();
                    if last {
                        tour.finish();
                    } else {
                        tour.step = clamp_step(step as f64 + 1.0);
                    }
                }
                let sm_enabled = app.document().is_some();
                let sm_ink = if sm_enabled { gold } else { p.disabled };
                let smg = ui.painter().layout_no_wrap("Show me".into(), crate::theme::medium(12.0), sm_ink);
                let (smr, show_me) =
                    ui.allocate_exact_size(egui::vec2(smg.size().x + 20.0, 30.0), if sm_enabled { egui::Sense::click() } else { egui::Sense::hover() });
                show_me.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, sm_enabled, "Show me"));
                let sm_fill = if !sm_enabled {
                    egui::Color32::from_rgb(0x32, 0x32, 0x32)
                } else if show_me.hovered() {
                    egui::Color32::from_rgb(0x4a, 0x4a, 0x4a)
                } else {
                    back_bg
                };
                ui.painter().rect(
                    smr,
                    egui::CornerRadius::same(6),
                    sm_fill,
                    egui::Stroke::new(1.0, if sm_enabled { gold } else { pill_off }),
                    egui::StrokeKind::Inside,
                );
                ui.painter().galley(egui::pos2(smr.center().x - smg.size().x * 0.5, smr.center().y - smg.size().y * 0.5), smg, sm_ink);
                if sm_enabled && show_me.clicked() {
                    show_me.surrender_focus();
                    asked = Some(ask_for_step(step));
                } else if !sm_enabled {
                    show_me.on_hover_text("Open a map first to try this step.");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let sg = ui.painter().layout_no_wrap("Skip tour".into(), egui::FontId::proportional(12.0), p.muted);
                    let (sr, skip) = ui.allocate_exact_size(egui::vec2(sg.size().x + 12.0, 26.0), egui::Sense::click());
                    skip.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Skip tour"));
                    let sink = if skip.hovered() { p.text } else { p.muted };
                    ui.painter().galley(egui::pos2(sr.center().x - sg.size().x * 0.5, sr.center().y - sg.size().y * 0.5), sg, sink);
                    if skip.clicked() {
                        skip.surrender_focus();
                        tour.finish();
                    }
                });
            });
        });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_quick_start_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/quick-start.json")).unwrap();
        for x in c["steps"].as_array().unwrap() {
            let steps = steps_for(x[0].as_str());
            for (got, want) in steps.iter().zip(x[1].as_array().unwrap()) {
                assert_eq!((got.0, got.1.as_str()), (want["title"].as_str().unwrap(), want["body"].as_str().unwrap()), "{x}");
            }
        }
        for x in c["clamp"].as_array().unwrap() {
            // JS `Number("3")` is 3; null and NaN are 1.
            let input = x[0].as_f64().or_else(|| x[0].as_str().and_then(|s| s.parse().ok())).unwrap_or(f64::NAN);
            let step = clamp_step(input);
            assert_eq!(step as u64, x[1].as_u64().unwrap(), "{x}");
            assert_eq!(clamp_step(step as f64 + 1.0) as u64, x[2].as_u64().unwrap(), "{x}");
            assert_eq!(clamp_step(step as f64 - 1.0) as u64, x[3].as_u64().unwrap(), "{x}");
            assert_eq!(step == STEP_COUNT, x[4].as_bool().unwrap(), "{x}");
        }
        for x in c["auto"].as_array().unwrap() {
            let b = |i: usize| x[i].as_bool().unwrap();
            assert_eq!(should_auto_open(b(0), b(1), b(2), b(3)), b(4), "{x}");
        }
    }

    /// R-UX-START M3: samples are in the Side Panel on the right (it starts closed), and the
    /// button that gives a row its sound is Select.
    #[test]
    fn the_tour_names_the_side_panel_and_select() {
        let (_, body) = &steps_for(None)[0];
        assert!(body.contains("Side Panel") && body.contains("View › Side Panel"), "{body}");
        assert!(body.contains("then Select"), "{body}");
        assert!(!body.contains("Browser on the left") && !body.contains("Use in active lane"), "{body}");
    }
}
