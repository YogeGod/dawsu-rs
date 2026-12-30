use super::*;
use crate::timeline::Lanes;
use dawsu_application::{hit_tail::CutoffDraft, presentation::scene_lane_key};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::rules::lane_name;

enum Action {
    Target(String),
    Toggle(SampleIdentity),
    Select(usize),
    Audition,
    Apply,
    Remove,
    Cancel,
}

fn waveform(ui: &mut egui::Ui, d: &CutoffDraft) {
    let p = theme::palette();
    let pink = p.hit_selection_text(p.canvas);
    let wave = &d.wave;
    let current = d.examples.get(d.current);
    let cut = current.and_then(|e| e.cut.as_ref());
    let kept = current.map_or(wave.frames, |e| e.frames);
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 118.), egui::Sense::hover());
    let paint = ui.painter_at(r);
    let x = |ms: f64| r.left() + r.width() * (ms / wave.duration_ms()) as f32;
    let stop = x(kept as f64 * 1000. / wave.sample_rate as f64);
    let top = r.top() + 21.;
    let mid = r.center().y;
    let base = r.bottom() - 20.;
    let fade = (stop - r.width() * (12. / wave.duration_ms()) as f32).max(r.left());
    paint.rect_filled(r, theme::RADIUS_SMALL, p.canvas);
    paint.rect_filled(Rect::from_min_max(pos2(r.left(), top), pos2(stop, base)), 0., p.hat.gamma_multiply(0.12));
    for n in 0..=4 {
        if n % 2 == 1 && r.width() < 390. {
            continue;
        }
        let ms = n as f64 * wave.duration_ms() / 4.;
        let xx = x(ms);
        paint.line_segment([pos2(xx, top), pos2(xx, base)], Stroke::new(1., p.major));
        let (align, dx) = match n {
            0 => (Align2::LEFT_CENTER, 6.),
            4 => (Align2::RIGHT_CENTER, -6.),
            _ => (Align2::CENTER_CENTER, 0.),
        };
        paint.text(pos2(xx + dx, r.top() + 10.), align, format!("{ms:.0} ms"), FontId::monospace(10.), p.secondary);
    }
    for (i, &(lo, hi)) in wave.columns.iter().enumerate() {
        let xx = r.left() + r.width() * i as f32 / wave.columns.len() as f32;
        let gain = if cut.is_some() && xx < stop { ((stop - xx) / (stop - fade)).min(1.) } else { 1. };
        let ink = if xx < stop { p.hat } else { p.disabled.gamma_multiply(0.5) };
        paint.line_segment([pos2(xx, mid - lo * 36. * gain), pos2(xx, mid - hi * 36. * gain)], Stroke::new(1., ink));
    }
    if cut.is_some() {
        paint.rect_filled(Rect::from_min_max(pos2(fade, top), pos2(stop, base)), 0., pink.gamma_multiply(0.24));
        paint.line_segment([pos2(fade, top), pos2(stop, mid)], Stroke::new(1.7, pink));
        paint.line_segment([pos2(stop, top), pos2(stop, base + 5.)], Stroke::new(2., pink));
        paint.circle_filled(pos2(stop, mid), 4., pink);
    }
    let caption = if let Some(c) = cut { format!("Stop at +{:.2} ms", c.after_ms) } else { "Natural decay".into() };
    paint.text(pos2(r.left() + 6., base + 10.), Align2::LEFT_CENTER, &caption, theme::medium(11.), if cut.is_some() { pink } else { p.teal });
    if r.width() > 310. {
        paint.text(pos2(r.right() - 6., base + 10.), Align2::RIGHT_CENTER, format!("{kept} frames"), FontId::monospace(11.), p.secondary);
    }
    response.on_hover_text(caption);
}

fn row_list(ui: &egui::Ui, id: &str, height: f32, rows: usize) -> egui::ScrollArea {
    // Match show_rows: spacing falls between rows only. The outer body scrolls on short screens.
    let gap = ui.spacing().item_spacing.y;
    let viewport = rows as f32 * (height + gap) - gap;
    egui::ScrollArea::vertical().id_salt(id).min_scrolled_height(viewport).max_height(viewport).auto_shrink([false, true])
}

fn triggers(ui: &mut egui::Ui, d: &CutoffDraft, action: &mut Option<Action>) {
    let p = theme::palette();
    ui.horizontal(|ui| {
        ui.strong("Stop on the next hit");
        ui.colored_label(p.accent_text(), format!("· {}", d.triggers.len()));
    });
    ui.add_space(3.);
    const ROW: f32 = 25.;
    row_list(ui, "cutoff-lanes", ROW, 8).show_rows(ui, ROW, d.lanes.len(), |ui, range| {
        for i in range {
            let (id, label) = &d.lanes[i];
            let checked = d.triggers.contains(id);
            let title = label.as_str();
            ui.horizontal(|ui| {
                let (mark, tick) = ui.allocate_exact_size(vec2(13., 13.), egui::Sense::click());
                let painter = ui.painter();
                painter.rect_filled(mark, theme::RADIUS_SMALL, if checked { p.teal } else { p.canvas });
                if checked {
                    let c = mark.center();
                    painter.line_segment([c + vec2(-4., 0.), c + vec2(-1., 3.)], Stroke::new(1.7, p.canvas));
                    painter.line_segment([c + vec2(-1., 3.), c + vec2(4., -3.)], Stroke::new(1.7, p.canvas));
                }
                let response = ui.add_sized([ui.available_width(), ROW], controls::toggle(checked, title).truncate());
                if tick.clicked() || response.on_hover_text(title).clicked() {
                    *action = Some(Action::Toggle(id.clone()));
                }
            });
        }
    });
}

fn examples(ui: &mut egui::Ui, d: &CutoffDraft, action: &mut Option<Action>) {
    let p = theme::palette();
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("{} of {} hits shortened", d.affected, d.examples.len()));
        if let Some(e) = d.examples.get(d.current) {
            ui.label(RichText::new(clock(e.at)).monospace().color(p.accent_text()));
        }
    });
    ui.add_space(3.);
    waveform(ui, d);
    ui.add_space(3.);
    const ROW: f32 = 24.;
    row_list(ui, "cutoff-hits", ROW, 4).show_rows(ui, ROW, d.examples.len(), |ui, range| {
        for i in range {
            let e = &d.examples[i];
            ui.horizontal(|ui| {
                let label = RichText::new(clock(e.at)).monospace();
                if ui.add_sized([86., ROW], controls::toggle(i == d.current, label)).clicked() {
                    *action = Some(Action::Select(i));
                }
                if ui.available_width() > 230. {
                    let (r, _) = ui.allocate_exact_size(vec2(65., 6.), egui::Sense::hover());
                    ui.painter().rect_filled(r, theme::RADIUS_MARK, p.major);
                    let end = r.left() + r.width() * e.frames as f32 / d.wave.frames as f32;
                    ui.painter().rect_filled(Rect::from_min_max(r.min, pos2(end, r.bottom())), theme::RADIUS_MARK, p.teal);
                }
                if let Some(c) = &e.cut {
                    ui.label(RichText::new(format!("{:.0} ms", c.after_ms)).monospace().color(p.hit_selection_text(p.panel)));
                    ui.add(egui::Label::new(format!("→ {}", lane_name(&c.trigger))).truncate());
                } else {
                    ui.colored_label(p.secondary, "Full length");
                }
            });
        }
    });
    if d.examples.is_empty() {
        ui.weak("No hits for this sample yet.");
    }
}

pub(super) fn show(ctx: &egui::Context, app: &mut Application, lanes: &Lanes) {
    if let Err(e) = app.poll_cutoff_rules() {
        app.set_error(Some(e));
        return;
    }
    app.label_cutoff_lanes(|entries| {
        let mut names = std::collections::HashMap::new();
        for row in &lanes.rows {
            names.insert(row.source_key.as_str(), row.name.as_str());
            for key in &row.keys {
                names.entry(key.as_str()).or_insert(row.name.as_str());
            }
        }
        for (id, label) in entries {
            if let Some(&name) = names.get(scene_lane_key(id).as_str())
                && name != label.as_str()
                && !name.is_empty()
            {
                *label = format!("{name} · {label}");
            }
        }
    });
    let Some(d) = app.cutoff_draft() else { return };
    let p = theme::palette();
    let mut open = true;
    let mut action = None;
    let width = (ctx.content_rect().width() - 48.).clamp(240., 716.);
    let ready = !d.loading() && d.problem.is_none();
    egui::Window::new("Cutoff rules").open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0., 0.)).show(ctx, |ui| {
        ui.set_width(width);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Every use of").strong().size(15.));
            controls::combo("cutoff-target").width((width - 130.).clamp(122., 310.)).selected_text(RichText::new(&d.source).color(p.accent_text())).show_ui(
                ui,
                |ui| {
                    for (name, saved) in &d.targets {
                        let text = if *saved { format!("{name} · rule") } else { name.clone() };
                        if ui.selectable_label(*name == d.source, text).clicked() {
                            action = Some(Action::Target(name.clone()));
                        }
                    }
                },
            );
            ui.weak("This difficulty");
            if d.loading() {
                ui.spinner();
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        });
        ui.separator();
        if let Some(message) = &d.problem {
            ui.label(message);
        } else if d.wave.frames > 0 {
            controls::enabled_ui(ui, ready, |ui| {
                ui.spacing_mut().scroll =
                    egui::style::ScrollStyle { bar_width: 6., bar_inner_margin: 4., bar_outer_margin: 1., ..egui::style::ScrollStyle::solid() };
                egui::ScrollArea::vertical().id_salt("cutoff-body").max_height((ctx.content_rect().height() - 225.).max(96.)).show(ui, |ui| {
                    if width >= 570. {
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(width * 0.34);
                                triggers(ui, d, &mut action);
                            });
                            ui.add_space(4.);
                            ui.vertical(|ui| examples(ui, d, &mut action));
                        });
                    } else {
                        triggers(ui, d, &mut action);
                        ui.separator();
                        examples(ui, d, &mut action);
                    }
                });
            });
            ui.label(RichText::new("The first later hit ends the fade. Without one, the sample rings out.").color(p.secondary));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if chrome::secondary_button(ui, "Audition hit", ready && !d.examples.is_empty()).clicked() {
                action = Some(Action::Audition);
            }
            if d.saved && chrome::danger_button(ui, "Remove rule", false, !d.loading()).clicked() {
                action = Some(Action::Remove);
            }
            if chrome::secondary_button(ui, "Cancel", true).clicked() {
                action = Some(Action::Cancel);
            }
            if chrome::primary_button(ui, "Apply rule", ready && !d.triggers.is_empty()).clicked() {
                action = Some(Action::Apply);
            }
        });
    });
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        action = Some(Action::Cancel);
    }
    let result = match action {
        Some(Action::Target(name)) => app.open_cutoff_rules(Some(name)),
        Some(Action::Toggle(id)) => app.toggle_cutoff_lane(id),
        Some(Action::Select(i)) => {
            app.select_cutoff_example(i);
            Ok(())
        }
        Some(Action::Audition) => app.run_cutoff_rule(false),
        Some(Action::Apply) => app.run_cutoff_rule(true),
        Some(Action::Remove) => app.remove_cutoff_rule(),
        Some(Action::Cancel) => {
            app.cancel_cutoff_rules();
            Ok(())
        }
        None => return,
    };
    if let Err(e) = result {
        app.set_error(Some(e));
    }
}
