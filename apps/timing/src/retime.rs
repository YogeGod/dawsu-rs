//! One comparison per scope and focus. Only Apply commits a grid.
pub(crate) mod plot;
use super::{TimingApp, theme::*};
use dawsu_timing_session::{Comparison, FitStats, Focus, Method, OptionFit, Session};
use eframe::egui::{self, Button, RichText, Ui, vec2};
use plot::{Plot, Track};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Dialog {
    selection: Option<(f64, f64)>,
    pub(super) focus: Focus,
    chosen: Option<Method>,
    plot: Plot,
    listening: Option<Method>,
    error: Option<String>,
}

fn name(method: Method) -> &'static str {
    match method {
        Method::Auto => "Auto",
        Method::Tight => "Tight",
        Method::Flexible => "Flexible",
        Method::Steady => "Steady",
    }
}

impl TimingApp {
    pub(super) fn open_retime(&mut self) {
        let mut dialog = Dialog { selection: self.timeline.selection, ..Default::default() };
        dialog.scan(&mut self.session);
        self.retime = Some(dialog);
    }

    pub(super) fn show_retime(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.retime.take() else { return };
        let s = &mut self.session;
        let mut close = false;
        let response = modal(egui::Id::unique("re-time")).show(ctx, |ui| {
            ui.set_width(812.);
            ui.horizontal(|ui| {
                ui.heading("Re-time");
                ui.separator();
                let range = s.comparison().map(|c| c.range).or(dialog.selection);
                if let Some((a, b)) = range {
                    ui.monospace(format!("{} – {}", clock(a), clock(b)));
                }
                if dialog.selection.is_some() {
                    ui.colored_label(DIM, "First and last beats inside the selection stay fixed.");
                } else {
                    ui.colored_label(DIM, "Shift + drag on the timeline to select a passage.");
                }
            });
            if dialog.controls(ui, self.timeline.selection) {
                dialog.scan(s);
            }
            ui.separator();
            let monitor = s.drum_status() == dawsu_timing_session::DrumStatus::Ready;
            if monitor {
                super::drums::preview_monitor(ui, s, &mut self.filter);
            }
            let height = (ctx.content_rect().height() - if monitor { 204. } else { 170. }).clamp(180., 434.);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(p) = s.retime_progress() {
                    ui.add_space((height - 54.) * 0.5);
                    ui.vertical_centered(|ui| {
                        ui.label("Finding hits and comparing grids…");
                        ui.add(egui::ProgressBar::new(p).desired_width(340.).fill(CYAN).show_percentage());
                    });
                    ctx.request_repaint_after(Duration::from_millis(33));
                } else if let Some(c) = s.comparison() {
                    let listen = dialog.results(ui, c, s, height);
                    if let Some(method) = listen {
                        dialog.audition_result(method, s.audition_retime(method));
                    }
                } else {
                    ui.colored_label(AMBER, s.retime_error().or(dialog.error.as_deref()).unwrap_or("Timing changed. Scan again to compare."));
                    if ui.button("Scan again").clicked() {
                        dialog.scan(s);
                    }
                }
            });
            if s.comparison().is_some()
                && let Some(message) = &dialog.error
            {
                ui.add(egui::Label::new(RichText::new(message).color(AMBER)).truncate()).on_hover_text(message);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if add_enabled(ui, s.retime_playing(), Button::new("Stop preview")).clicked() {
                    s.stop_retime_audio();
                }
                if s.retime_playing() {
                    ui.colored_label(PLAY, format!("Listening to {}", dialog.listening.map_or("Current", name)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (selected, hint) = s.comparison().map(|c| footer(&c.choices, dialog.chosen)).unwrap_or_default();
                    if enabled_ui(ui, selected.is_some(), |ui| primary(ui, "Apply")).inner.clicked()
                        && let Some(method) = selected
                    {
                        match s.apply_retime(method) {
                            Ok(()) => close = true,
                            Err(e) => dialog.error = Some(e),
                        }
                    }
                    close |= ui.button("Cancel").clicked();
                    if !hint.is_empty() {
                        ui.colored_label(DIM, hint);
                    }
                });
            });
        });
        if close || response.should_close() {
            s.cancel_retime();
        } else {
            self.retime = Some(dialog);
        }
    }
}

fn footer(choices: &[OptionFit], chosen: Option<Method>) -> (Option<Method>, String) {
    if let Some(method) = chosen.filter(|m| choices.iter().any(|o| o.method == *m && o.sheet.is_some())) {
        return (Some(method), format!("{}  ·  One undo restores your grid", name(method)));
    }
    if choices.iter().any(|o| o.sheet.is_some()) {
        return (None, "Choose a grid to apply".into());
    }
    // Identical clicks retain their scores. A failed proposal has no sheet and no scores.
    if !choices.is_empty() && choices.iter().all(|o| o.stats != FitStats::default()) {
        (None, "Your current grid already matches these alternatives.".into())
    } else {
        (None, "No alternative grid is available.".into())
    }
}

impl Dialog {
    fn audition_result(&mut self, method: Option<Method>, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.listening = method;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Could not preview {}: {error}", method.map_or("Current", name))),
        }
    }

    fn scan(&mut self, s: &mut Session) {
        self.chosen = None;
        self.plot = Plot::default();
        self.listening = None;
        self.error = s.start_retime(self.selection, self.focus).err();
    }

    fn controls(&mut self, ui: &mut Ui, selection: Option<(f64, f64)>) -> bool {
        let old = (self.selection, self.focus);
        ui.horizontal(|ui| {
            if ui.add(toggle("Whole song", self.selection.is_none())).accessible_name("Scan whole song").clicked() {
                self.selection = None;
            }
            if add_enabled(ui, selection.is_some(), toggle("Selection", self.selection.is_some()))
                .on_disabled_hover_text("Shift + drag on the timeline first")
                .clicked()
            {
                self.selection = selection;
            }
            ui.separator();
            ui.colored_label(DIM, "Find hits in");
            for (focus, label) in [(Focus::All, "All sounds"), (Focus::Bass, "Bass drum"), (Focus::High, "Snare + hats")] {
                if ui.add(toggle(label, self.focus == focus)).accessible_name(format!("Scan {label}")).clicked() {
                    self.focus = focus;
                }
            }
        });
        old != (self.selection, self.focus)
    }

    fn results(&mut self, ui: &mut Ui, c: &Comparison, s: &Session, height: f32) -> Option<Option<Method>> {
        let mut listen = None;
        let old = self.chosen;
        let top = ui.cursor().top();
        if self.focus != Focus::All {
            ui.label(RichText::new("Each filter scans for attacks again, so it can find more hits than All sounds.").size(12.).color(DIM));
        }
        ui.label(if c.choices.iter().any(|o| o.sheet.is_some()) {
            "Hits within 5 ms of a beat, half, third or quarter beat. A doubled beat count can match more hits. Listen before applying."
        } else {
            "Hits within 5 ms of a beat, half, third or quarter beat. Try a different sound or passage to compare again."
        });
        ui.add_space(2.);
        egui::Grid::new("timing choices").spacing([15., 5.]).striped(true).show(ui, |ui| {
            for label in ["Grid", "How it fits", "Hits matched", "Beats", "Red lines", "Preview click"] {
                ui.colored_label(DIM, label);
            }
            ui.end_row();
            ui.label(RichText::new("Current").font(semibold(13.)));
            ui.label("Your grid before applying changes");
            numbers(ui, c.current, c.attacks.len(), false);

            if audition(ui, "Hear current", true, s.retime_playing() && self.listening.is_none()).clicked() {
                listen = Some(None);
            }
            ui.end_row();
            for choice in &c.choices {
                let method = choice.method;
                let label = name(method);
                let available = choice.sheet.is_some();
                let background = ui.painter().add(egui::Shape::Noop);
                let button = add_enabled(ui, available, toggle(label, self.chosen == Some(method)).min_size(vec2(72., 25.)));
                if button.clicked() {
                    self.chosen = Some(method);
                }
                let explanation = ui.vertical(|ui| {
                    ui.set_width(268.);
                    ui.spacing_mut().item_spacing.y = 1.;
                    ui.label(match method {
                        Method::Auto => "Finds a new pulse",
                        Method::Tight => "Follows strong hits",
                        Method::Flexible => "Fits nearby thirds and quarters of a beat",
                        Method::Steady => "Spaces beats evenly between fixed beats",
                    });
                    if !choice.note.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(&choice.note).size(12.).color(if available || choice.stats != FitStats::default() {
                                DIM
                            } else {
                                AMBER
                            }))
                            .wrap(),
                        )
                        .on_hover_text(&choice.note);
                    }
                });
                if available || choice.stats != FitStats::default() {
                    numbers(ui, choice.stats, c.attacks.len(), self.chosen == Some(method));
                } else {
                    for _ in 0..3 {
                        ui.colored_label(DIM, "—");
                    }
                }
                let hear = audition(ui, &format!("Hear {label}"), available, s.retime_playing() && self.listening == Some(method));
                if hear.clicked() {
                    self.chosen = Some(method);
                    listen = Some(Some(method));
                }
                if self.chosen == Some(method) {
                    let row = button.rect.union(explanation.response.rect).union(hear.rect).expand2(vec2(0., 2.));
                    ui.painter().set(background, egui::Shape::rect_filled(row, RADIUS_SMALL, CYAN.gamma_multiply(0.13)));
                }
                ui.end_row();
            }
        });
        if old != self.chosen {
            self.plot = Plot::default();
        }
        if let Some(doc) = &s.song {
            let choice = c.choices.iter().find(|o| Some(o.method) == self.chosen);
            let label = choice.map_or_else(String::new, |o| format!("{} lines", name(o.method)));
            let after = choice.and_then(|o| o.sheet.as_ref()).map_or(&[][..], |sheet| sheet.lines.as_slice());
            let tracks = [Track::new("Current lines", &doc.sheet.lines, 0.), Track::new(&label, after, 0.)];
            ui.add_space(3.);
            self.plot.show(ui, tracks, c.range, (height - (ui.cursor().top() - top) - 2.).clamp(110., 180.));
        }
        listen
    }
}

fn audition(ui: &mut Ui, label: &str, enabled: bool, active: bool) -> egui::Response {
    let response = icon_button(ui, Symbol::Ear, label, "Preview this grid with the click", enabled, active, true, 120., 25.);
    if active {
        ui.painter().rect_stroke(response.rect, RADIUS_SMALL, (1., PLAY), egui::StrokeKind::Inside);
    }
    response
}

fn numbers(ui: &mut Ui, stats: FitStats, total: usize, selected: bool) {
    ui.horizontal(|ui| {
        ui.set_min_width(166.);
        let (r, _) = ui.allocate_exact_size(vec2(44., 4.), egui::Sense::hover());
        if total > 0 {
            ui.painter().rect_filled(r, RADIUS_MARK, MAJOR);
            let fraction = stats.matched as f32 / total as f32;
            ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width() * fraction, r.height())), RADIUS_MARK, if selected { CYAN } else { DIM });
        }
        ui.monospace(format!("{} / {total}", stats.matched));
    });
    ui.monospace(stats.beats.to_string());
    ui.monospace(stats.red_lines.to_string());
}

#[test]
fn filtered_results_explain_the_new_hit_total_above_the_counts() {
    use egui_kittest::{Harness, kittest::Queryable};
    let session = Session::silent(std::env::temp_dir().join("timing-filter-hint"));
    let comparison = Comparison { range: (0., 1000.), current: FitStats::default(), attacks: vec![], choices: vec![] };
    let mut h = Harness::builder().with_size([812., 180.]).with_context_setup(crate::theme::apply).build_ui_state(
        move |ui, dialog: &mut Dialog| {
            dialog.controls(ui, None);
            let _ = dialog.results(ui, &comparison, &session, 140.);
        },
        Dialog::default(),
    );
    h.run();
    let hint = "Each filter scans for attacks again, so it can find more hits than All sounds.";
    assert!(h.query_by_label(hint).is_none());
    for label in ["Scan Bass drum", "Scan Snare + hats"] {
        h.get_by_label(label).click();
        h.run();
        let rect = h.get_by_label(hint).rect();
        assert!(rect.right() <= 812. && rect.bottom() <= h.get_by_label("Hits matched").rect().top());
    }
    h.get_by_label("Scan All sounds").click();
    h.run();
    assert!(h.query_by_label(hint).is_none());
}

#[test]
fn comparison_counts_share_a_baseline() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut h = Harness::builder().with_size([812., 100.]).with_context_setup(crate::theme::apply).build_ui(|ui| {
        egui::Grid::new("counts").show(ui, |ui| {
            numbers(ui, FitStats { matched: 8, beats: 17, red_lines: 3 }, 32, true);
            ui.end_row();
        });
    });
    h.run();
    let y = |text: &str| h.get_by_label(text).rect().center().y;
    assert!((y("17") - y("3")).abs() < 1.);
    assert!((y("17") - y("8 / 32")).abs() < 1.);
}

#[test]
fn matching_grids_need_no_selection_even_with_unmatched_hits() {
    let stats = FitStats { matched: 8, beats: 12, red_lines: 1 };
    let choices = [Method::Auto, Method::Tight, Method::Flexible, Method::Steady].map(|method| OptionFit {
        method,
        sheet: None,
        stats,
        note: "Same clicks as current.".into(),
    });
    assert_eq!(footer(&choices, Some(Method::Auto)), (None, "Your current grid already matches these alternatives.".into()));
}

#[test]
fn failed_proposals_do_not_count_as_matches_or_hide_ready_grids() {
    let failed = OptionFit { method: Method::Auto, sheet: None, stats: FitStats::default(), note: "No pulse found.".into() };
    let mut choices = vec![failed];
    assert_eq!(footer(&choices, None), (None, "No alternative grid is available.".into()));
    choices.push(OptionFit { method: Method::Steady, sheet: None, stats: FitStats { beats: 12, ..Default::default() }, note: String::new() });
    assert_eq!(footer(&choices, None), (None, "No alternative grid is available.".into()));
    choices[1].sheet = Some(Default::default());
    assert_eq!(footer(&choices, Some(Method::Auto)), (None, "Choose a grid to apply".into()));
    assert_eq!(footer(&choices, Some(Method::Steady)), (Some(Method::Steady), "Steady  ·  One undo restores your grid".into()));
}

#[test]
fn failed_audition_keeps_the_playing_grid_until_a_successful_switch() {
    let mut dialog = Dialog::default();
    dialog.audition_result(Some(Method::Steady), Ok(()));
    dialog.audition_result(Some(Method::Tight), Err("Grid unavailable".into()));
    assert_eq!(dialog.listening, Some(Method::Steady));
    assert_eq!(dialog.error.as_deref(), Some("Could not preview Tight: Grid unavailable"));
    dialog.audition_result(None, Ok(()));
    assert_eq!(dialog.listening, None);
    assert!(dialog.error.is_none());
}
