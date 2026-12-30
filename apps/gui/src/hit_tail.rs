use crate::{chrome, controls, theme, transport::clock};
use dawsu_application::{Application, hit_tail::HitTail};
use eframe::egui::{self, Align2, FontId, Rect, RichText, Stroke, pos2, vec2};

fn occurrence(ui: &mut egui::Ui, tail: &HitTail, end: &mut usize, selected: bool) {
    let p = theme::palette();
    let pink = p.hit_selection_text(p.canvas);
    let wave = tail.waveform();
    let heading = if selected {
        let (at, level) = tail.occurrence();
        format!("This hit · {} · {level}%", clock(at))
    } else if let Some((at, level)) = tail.next_occurrence() {
        format!("Next hit · {} · {level}%", clock(at))
    } else {
        "Original sample".to_owned()
    };
    let ink = if selected { pink } else { p.secondary };
    ui.label(RichText::new(heading).strong().color(ink));
    let sense = if selected { egui::Sense::click_and_drag() } else { egui::Sense::hover() };
    let height = if ui.ctx().content_rect().height() < 610. { 92. } else { 142. };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    if selected {
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, ui.is_enabled(), "Crash cutoff"));
        if (response.dragged() || response.clicked())
            && let Some(point) = response.interact_pointer_pos()
        {
            *end = (((point.x - rect.left()) / rect.width() * wave.frames as f32).round() as usize).clamp(tail.min_end(), wave.frames - 1);
        }
        if response.has_focus() {
            let step = ui.input(|i| i.key_pressed(egui::Key::ArrowRight) as isize - i.key_pressed(egui::Key::ArrowLeft) as isize);
            *end = end.saturating_add_signed(step).clamp(tail.min_end(), wave.frames - 1);
        }
        controls::focus_ring(ui, rect.expand(2.), &response);
        response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    }
    let paint = ui.painter();
    let kept = if selected { *end } else { wave.frames };
    let x = |frac: f32| rect.left() + frac * rect.width();
    let stop = x(kept as f32 / wave.frames as f32);
    let fade = x((kept - tail.min_end()) as f32 / wave.frames as f32);
    let top = rect.top() + 22.;
    let bottom = rect.bottom() - 21.;
    let mid = (top + bottom) * 0.5;
    let band = |l, r| Rect::from_min_max(pos2(l, top), pos2(r, bottom));
    paint.rect_filled(rect, theme::RADIUS_SMALL, p.canvas);
    paint.rect_filled(band(rect.left(), stop), 0., p.hat.gamma_multiply(0.13));
    for i in 0..=4 {
        let at = x(i as f32 * 0.25);
        paint.line_segment([pos2(at, top), pos2(at, bottom)], Stroke::new(1., p.major));
        if i % 2 == 0 || rect.width() > 350. {
            let align = match i {
                0 => Align2::LEFT_CENTER,
                4 => Align2::RIGHT_CENTER,
                _ => Align2::CENTER_CENTER,
            };
            let inset = match i {
                0 => 6.,
                4 => -6.,
                _ => 0.,
            };
            paint.text(
                pos2(at + inset, rect.top() + 11.),
                align,
                format!("{:.0}{}", wave.duration_ms() * i as f64 / 4., if i == 4 { " ms" } else { "" }),
                FontId::monospace(10.),
                p.secondary,
            );
        }
    }
    paint.line_segment([pos2(rect.left(), mid), pos2(rect.right(), mid)], Stroke::new(1., p.major));
    let y = |amp: f32| mid - amp.clamp(-1., 1.) * (bottom - top) * 0.49;
    for (i, &(lo, hi)) in wave.columns.iter().enumerate() {
        let at = x(i as f32 / wave.columns.len() as f32);
        let gain = if selected && at < stop { ((stop - at) / (stop - fade)).min(1.) } else { 1. };
        let color = if at < stop { p.hat } else { p.disabled.gamma_multiply(0.52) };
        paint.line_segment([pos2(at, y(lo * gain)), pos2(at, y(hi * gain))], Stroke::new(1., color));
    }
    let strip = Rect::from_min_max(pos2(rect.left(), bottom + 3.), pos2(stop, rect.bottom() - 3.));
    paint.rect_filled(strip, theme::RADIUS_MARK, p.teal.gamma_multiply(0.22));
    paint.line_segment([strip.left_top(), strip.right_top()], Stroke::new(1., p.teal));
    if strip.width() > 84. {
        paint.text(strip.center(), Align2::CENTER_CENTER, if selected { "Short copy" } else { "Original" }, theme::medium(11.), p.text);
    }
    if selected {
        paint.rect_filled(band(fade, stop), 0., pink.gamma_multiply(0.22));
        paint.line_segment([pos2(fade, top + 3.), pos2(stop, mid)], Stroke::new(1.5, pink));
        paint.line_segment([pos2(stop, top), pos2(stop, strip.bottom())], Stroke::new(2., pink));
        let grip = Rect::from_center_size(pos2(stop, mid), vec2(11., 26.));
        paint.rect_filled(grip.expand(1.5), theme::RADIUS_SMALL, p.canvas);
        paint.rect_filled(grip, theme::RADIUS_SMALL, pink);
        paint.line_segment([pos2(stop, mid - 6.), pos2(stop, mid + 6.)], Stroke::new(1., p.canvas));
    }
    ui.horizontal_wrapped(|ui| {
        let caption = if selected { format!("Ends at {}", clock((tail.occurrence().0 + tail.ms(kept)).round())) } else { "Full length".to_owned() };
        ui.label(RichText::new(caption).color(ink));
        ui.label(RichText::new(format!("{:.1} ms", tail.ms(kept))).monospace());
    });
}

mod rules;

pub(crate) fn rules_button(ui: &mut egui::Ui, app: &mut Application, busy: bool) {
    let available =
        !busy && !app.is_playing() && !app.tap_recording_armed() && !app.midi_recorder_armed() && app.cutoff_draft().is_none() && app.hit_tail().is_none();
    if crate::inspector::button(ui, available, "Cutoff rules…").on_hover_text("Stop a sample whenever another lane plays.").clicked()
        && let Err(e) = app.open_cutoff_rules(None)
    {
        app.set_error(Some(e));
    }
}

pub(crate) fn take_cut_row(app: &mut Application) -> Option<usize> {
    let row = app.take_tail_focus()?;
    if let Some(mut layout) = app.document().and_then(|d| d.lane_layout().cloned())
        && layout.collapsed_folders.remove(crate::lanes::OTHER_LANES_FOLDER)
        && let Err(error) = app.set_lane_layout(layout)
    {
        app.set_error(Some(error));
    }
    Some(row)
}

pub(crate) fn include_cut_lane(row: Option<usize>, scene: Option<&dawsu_application::view::SceneSnapshot>, options: &mut crate::popovers::LaneOptions) {
    let Some(lane) = row.and_then(|i| scene?.lanes.get(i)) else { return };
    // Used only is a snapshot. Add this one new sound without discarding the user's existing rows.
    if let Some(keys) = &mut options.used
        && !keys.contains(&lane.key)
    {
        keys.push(lane.key.clone());
    }
    options.kit_only = false;
    if !crate::popovers::lane_matches(&[&lane.name, lane.sample.as_deref().unwrap_or("")], &options.filter) {
        options.filter.clear();
    }
}

pub(crate) fn reveal_cut_lane(row: Option<usize>, lanes: &crate::timeline::Lanes, view: &mut crate::timeline::View, height: f32) {
    let Some(row) = row else { return };
    if let Some(index) = lanes.header.iter().position(|h| matches!(h,crate::lanes::HeaderRow::Lane(i) if lanes.rows[*i].members.contains(&row))) {
        view.row_scroll = index.saturating_sub(1) as f32 * height;
    }
}

pub(crate) fn show(ctx: &egui::Context, app: &mut Application, lanes: &crate::timeline::Lanes) {
    if app.cutoff_draft().is_some() {
        rules::show(ctx, app, lanes);
        return;
    }
    if app.hit_tail().is_none() {
        return;
    }
    if let Err(e) = app.poll_hit_tail() {
        app.set_error(Some(e));
        return;
    }
    let Some(tail) = app.hit_tail() else { return };
    let mut open = true;
    let mut cancel = false;
    let mut action = None;
    let mut every = false;
    let mut end = tail.end();
    let width = (ctx.content_rect().width() - 48.).clamp(240., 760.);
    egui::Window::new("Shorten one hit")
        .default_width(width)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0., 0.))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(width);
            let p = theme::palette();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Fade one occurrence").strong().size(16.));
                ui.label("Other hits keep the original sample.");
                every = chrome::secondary_button(ui, "Every use…", !tail.loading()).clicked();
            });
            ui.add_space(5.);
            if tail.loading() {
                ui.spinner();
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            if tail.waveform().frames > 0 {
                controls::enabled_ui(ui, !tail.loading(), |ui| {
                    if width >= 540. {
                        ui.columns(2, |cols| {
                            occurrence(&mut cols[0], tail, &mut end, true);
                            occurrence(&mut cols[1], tail, &mut end, false);
                        });
                    } else {
                        occurrence(ui, tail, &mut end, true);
                        occurrence(ui, tail, &mut end, false);
                    }
                    ui.add_space(5.);
                    ui.horizontal(|ui| {
                        let label = ui.label("End after");
                        ui.spacing_mut().slider_width = (ui.available_width() - 112.).max(40.);
                        controls::slider(ui, &mut end, tail.min_end()..=tail.waveform().frames - 1, |s| s.show_value(false)).labelled_by(label.id);
                        let mut ms = tail.ms(end);
                        if ui
                            .add(egui::DragValue::new(&mut ms).speed(0.1).suffix(" ms").max_decimals(3).update_while_editing(false))
                            .labelled_by(label.id)
                            .changed()
                        {
                            end = (ms * tail.waveform().sample_rate as f64 / 1000.).round() as usize;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("12 ms fade-out").color(p.hit_selection_text(p.panel)));
                        ui.weak(format!("Frame {end} · {} Hz", tail.waveform().sample_rate));
                    });
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Sample");
                    ui.add(egui::Label::new(RichText::new(tail.source()).monospace()).truncate());
                    ui.label("→");
                    ui.add(egui::Label::new(RichText::new(tail.name()).monospace().color(p.accent_text())).truncate());
                });
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if chrome::secondary_button(ui, "Audition cut", !tail.loading()).clicked() {
                    action = Some(false);
                }
                if width >= 360. {
                    ui.add_space(width - 342.);
                }
                cancel = chrome::secondary_button(ui, "Cancel", true).clicked();
                if chrome::primary_button(ui, "Apply to this hit", !tail.loading()).clicked() {
                    action = Some(true);
                }
            });
        });
    if !open || cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.cancel_hit_tail();
        return;
    }
    if every {
        if let Err(e) = app.open_cutoff_rules(Some(tail.source().to_owned())) {
            app.set_error(Some(e));
        }
        return;
    }
    if end != tail.end() {
        app.set_hit_tail_end(end);
    }
    if let Some(apply) = action
        && let Err(e) = app.render_hit_tail(apply)
    {
        app.set_error(Some(e));
    }
}
