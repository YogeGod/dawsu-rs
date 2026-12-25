use super::*;

const fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

// Draw only the visible portion of a full-scale gradient so quiet signals stay green.
fn gradient(p: &egui::Painter, rect: Rect, colors: &[Color32]) {
    let mut mesh = egui::Mesh::default();
    for (i, &color) in colors.iter().enumerate() {
        let y = rect.top() + rect.height() * i as f32 / (colors.len() - 1) as f32;
        mesh.colored_vertex(egui::pos2(rect.left(), y), color);
        mesh.colored_vertex(egui::pos2(rect.right(), y), color);
        if i > 0 {
            let k = 2 * i as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    p.add(mesh);
}

pub(super) fn stereo(p: &egui::Painter, rect: Rect, peaks: [f64; 2], horizontal: bool) {
    let well = Look::now().well;
    for (i, peak) in peaks.into_iter().enumerate() {
        let mut r = rect;
        if horizontal {
            r.min.y += i as f32 * (r.height() + 2.) / 2.;
            r.max.y = r.top() + (rect.height() - 2.) / 2.;
        } else {
            r.min.x += i as f32 * (r.width() + 2.) / 2.;
            r.max.x = r.left() + (rect.width() - 2.) / 2.;
        }
        p.rect_filled(r, crate::theme::RADIUS_MARK, well);
        let fill = meter_pct(peak) as f32 / 100.;
        if fill <= 0. {
            continue;
        }
        if horizontal {
            r.max.x = r.left() + r.width() * fill;
            p.rect_filled(r, crate::theme::RADIUS_MARK, meter_colour(peak));
        } else {
            let mut lit = r;
            lit.min.y = r.bottom() - r.height() * fill;
            gradient(&p.with_clip_rect(lit), r, &[rgb(0xffbd5b), rgb(0xc0e987), rgb(0x5be29a), rgb(0x36bd92), rgb(0x199782)]);
            if peak >= 0.98 {
                p.hline(r.x_range(), lit.top() + 1., Stroke::new(2., METER_CLIP));
            }
        }
    }
}

pub(super) fn fader_in_rect(
    ui: &mut egui::Ui,
    rect: Rect,
    (id, name): (impl std::hash::Hash + std::fmt::Debug, &str),
    gain: f64,
    (min, max): (f64, f64),
    peaks: [f64; 2],
    active: bool,
) -> (Option<f64>, bool) {
    let horizontal = rect.height() < 30. && rect.width() > 64.;
    let master = rect.width() >= 60. && !horizontal;
    let slot = if horizontal { rect } else { Rect::from_center_size(egui::pos2(rect.left() + 15., rect.center().y), egui::vec2(30., rect.height())) };
    let response = ui.interact(slot, ui.scope_id().with(("mixer-fader", id)), egui::Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::slider(true, to_db(gain), format!("{name} fader")));
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(if horizontal { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
    }
    let painter = ui.painter_at(rect);
    let travel = (if horizontal { slot.width() } else { slot.height() } - 14.).max(1.);
    let point = |fraction: f64| {
        if horizontal {
            egui::pos2(slot.right() - 7. - fraction as f32 * travel, slot.center().y)
        } else {
            egui::pos2(slot.center().x, slot.top() + 7. + fraction as f32 * travel)
        }
    };
    let center = point(fader_position(gain));
    let rail = Rect::from_two_pos(point(0.), point(1.)).expand(3.);
    let look = Look::now();
    let accent = look.p.accent;
    painter.rect(rail, crate::theme::RADIUS_MARK, look.well, Stroke::new(0.7, look.p.major), egui::StrokeKind::Inside);
    painter.line_segment([center, point(1.)], Stroke::new(2., if active { look.rail } else { look.p.disabled }));
    if !horizontal {
        let ticks = if travel > 180. { 20 } else { 10 };
        let (top, bottom) = fader_reach(min, max);
        for i in 0..=ticks {
            let x = slot.right() - 2.;
            let fraction = i as f64 / ticks as f64;

            painter.hline(
                x..=x + if i % 2 == 0 { 8. } else { 4. },
                point(fraction).y,
                Stroke::new(0.9, if (top..=bottom).contains(&fraction) { look.p.disabled } else { look.p.major }),
            );
        }
        // The 0 dB tick follows the actual gain curve at every height.
        painter.hline(slot.right() - 2. ..=slot.right() + 6., point(fader_position(1.)).y, Stroke::new(1.4, look.p.secondary));
        let meter = Rect::from_min_max(egui::pos2(rect.right() - if master { 18. } else { 12. }, rail.top()), egui::pos2(rect.right(), rail.bottom()));
        stereo(&painter, meter, peaks, false);
        response.clone().on_hover_ui_at_pointer(|ui| {
            ui.monospace(format!("{} dB · Peak {} dB", db_text(gain), peak_text(peaks[0].max(peaks[1]))));
        });
    }
    let cap = Rect::from_center_size(center, if horizontal { egui::vec2(12., 16.) } else { egui::vec2(26., 14.) });
    painter.rect_filled(cap.expand(1.).translate(egui::vec2(0., 1.)), crate::theme::RADIUS_MARK, Color32::from_black_alpha(155));
    let shine = |much| accent.lerp_to_gamma(Color32::WHITE, much);
    let colors = if active {
        [shine(0.65), accent, accent.lerp_to_gamma(Color32::BLACK, 0.3), shine(0.15)]
    } else {
        [rgb(0xe8eaf2), rgb(0xa8abb7), rgb(0x747a86), rgb(0xaeb3c1)]
    };
    gradient(&painter, cap, &colors);
    painter.rect_stroke(cap, crate::theme::RADIUS_MARK, Stroke::new(1., rgb(0x06070a)), egui::StrokeKind::Inside);
    let edge = Stroke::new(1., rgb(0x24252b));
    if horizontal {
        painter.vline(center.x, cap.y_range(), edge);
    } else {
        painter.hline(cap.x_range(), center.y, edge);
    }
    let mut next = None;
    // The smallest move that counts. A drag that hardly moves is left out.
    let mut least = 0.0005;
    if let Some(q) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        next = Some(position_gain(f64::from(if horizontal { (slot.right() - 7. - q.x) / travel } else { (q.y - slot.top() - 7.) / travel }), min, max));
    }
    if response.clicked() && volume::shift_click(ui) {
        next = Some(volume::unity_gain(min, max));
    }
    if response.hovered() {
        let pressed = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => fader_key(*key, *modifiers, gain, min, max),
                egui::Event::MouseWheel { delta, modifiers, .. } if modifiers.alt && delta.y != 0.0 => {
                    Some(step_gain(gain, if delta.y > 0.0 { 0.5 } else { -0.5 }, min, max))
                }
                _ => None,
            })
        });
        if pressed.is_some() {
            next = pressed;
            // Near silence a whole key or wheel step is smaller than that.
            least = 1e-6;
        }
    }
    let next = next.filter(|g| (g - gain).abs() >= least).map(|g| g.clamp(min, max));
    let committed = response.drag_stopped() || (next.is_some() && !response.dragged());
    (next, committed)
}
