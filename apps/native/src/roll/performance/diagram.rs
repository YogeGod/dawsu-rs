//! The cells edit the same draft the Assign button submits.
use super::*;

pub(super) fn split(ui: &mut egui::Ui, notes: &[&Note], choices: &[Value], mapping: &mut [usize], count: usize) {
    let p = crate::theme::palette();
    let slots = choices.iter().map(|k| k[2].as_u64().unwrap_or(1) as usize).collect::<Vec<_>>();
    let height = |i: usize| mapping.iter().filter(|&&m| m == i).count();
    let rows = (0..choices.len()).map(height).max().unwrap_or(1);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{count}K   /   {} voices", notes.len())).strong().color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new((0..choices.len()).map(|i| height(i).to_string()).collect::<Vec<_>>().join(" + ")).monospace().color(p.teal));
        });
    });
    let mut move_index = None;
    egui::ScrollArea::both().id_salt("key-matrix").max_height(172.).show(ui, |ui| {
        let width = (ui.available_width() / count as f32).max(38.);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width * count as f32, rows as f32 * 25. + 30.), egui::Sense::hover());
        for col in 1..=count {
            let x = rect.left() + (col - 1) as f32 * width;
            let area = Rect::from_min_size(egui::pos2(x + 1., rect.top()), egui::vec2(width - 2., rect.height()));
            let active = slots.iter().position(|&s| s == col);
            let ink = if active.is_some() { key_color(col) } else { p.muted };
            let paint = ui.painter_at(area);
            paint.rect_filled(area, crate::theme::RADIUS_SMALL, if active.is_some() { p.canvas.lerp_to_gamma(ink, 0.08) } else { p.canvas });
            let edge = area.bottom() - 23.;
            paint.line_segment([egui::pos2(area.left(), edge), egui::pos2(area.right(), edge)], Stroke::new(1., ink));
            paint.text(
                egui::pos2(area.center().x, edge + 11.),
                Align2::CENTER_CENTER,
                if width > 44. { format!("Key {col}") } else { col.to_string() },
                crate::theme::semibold(11.),
                ink,
            );
            let Some(key) = active else {
                for j in -5..20 {
                    let start = egui::pos2(area.left(), area.top() + j as f32 * 8.);
                    if start.y + width < edge {
                        paint.line_segment([start, start + egui::vec2(width, width)], Stroke::new(1., p.border));
                    }
                }
                continue;
            };
            for (row, (i, note)) in notes.iter().enumerate().filter(|(i, _)| mapping[*i] == key).enumerate() {
                let r = Rect::from_min_size(egui::pos2(x + 3., edge - 25. * (row + 1) as f32), egui::vec2(width - 6., 22.));
                let label = ks::pitch_name(note.pitch);
                let button = egui::Button::new(RichText::new(label).color(ink).strong())
                    .fill(p.panel.lerp_to_gamma(ink, 0.12))
                    .stroke(Stroke::new(1., ink.gamma_multiply(0.52)));
                if ui.push_id(i, |ui| ui.put(r, button)).inner.on_hover_text("Move this voice to the next playable key").clicked() {
                    move_index = Some(i);
                }
            }
        }
    });
    if let Some(i) = move_index {
        mapping[i] = (mapping[i] + 1) % choices.len();
    }
    if choices.len() == 2 && notes.len() <= 8 {
        ui.horizontal_wrapped(|ui| {
            for left in 1..notes.len() {
                let selected = mapping.iter().enumerate().all(|(i, &m)| m == usize::from(i >= left));
                if ui.selectable_label(selected, format!("{left} + {}", notes.len() - left)).clicked() {
                    for (i, m) in mapping.iter_mut().enumerate() {
                        *m = usize::from(i >= left);
                    }
                }
            }
        });
    }
}

pub(super) fn strum(ui: &mut egui::Ui, notes: &[&Note], anchor: f64) {
    let p = crate::theme::palette();
    let duration = notes.iter().map(|n| n.end_ms - anchor).fold(1., f64::max);
    ui.horizontal(|ui| {
        ui.label(RichText::new("One hit").strong().color(p.text));
        ui.label(RichText::new(format!("{duration:.0} ms")).monospace().color(p.teal));
    });
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, notes.len().min(8) as f32 * 24. + 23.), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, crate::theme::RADIUS_SMALL, p.canvas);
    let line = rect.shrink(4.);
    let x = |ms: f64| line.left() + line.width() * (ms / duration) as f32;
    for i in 0..=4 {
        let at = duration * i as f64 / 4.;
        let left = x(at);
        painter.line_segment([egui::pos2(left, line.top() + 15.), egui::pos2(left, line.bottom())], Stroke::new(1., p.border));
        painter.text(
            egui::pos2(left, line.top()),
            if i == 0 {
                Align2::LEFT_TOP
            } else if i == 4 {
                Align2::RIGHT_TOP
            } else {
                Align2::CENTER_TOP
            },
            format!("{at:.0}"),
            FontId::monospace(9.),
            p.muted,
        );
    }
    for (i, n) in notes.iter().take(8).enumerate() {
        let offset = n.start_ms - anchor;
        let y = line.bottom() - i as f32 * 24.;
        let r = Rect::from_min_max(egui::pos2(x(offset), y - 20.), egui::pos2(x(n.end_ms - anchor), y));
        let color = p.hat.lerp_to_gamma(p.teal, i as f32 / (notes.len() - 1).max(1) as f32);
        painter.rect_filled(r, crate::theme::RADIUS_MARK, color);
        let label = if r.width() > 72. { format!("+{offset:.0} ms  /  {}", n.velocity) } else { format!("+{offset:.0}") };
        if r.width() > 20. {
            painter.text(r.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(10.), p.accent_ink);
        }
    }
    ui.label(RichText::new("Start time  /  Velocity").size(11.).color(p.muted));
}

pub(super) fn styles(ui: &mut egui::Ui, s: &Summary, notes: &[&Note]) {
    let p = crate::theme::palette();
    let Some(t) = s.active() else { return };
    let Some(first) = notes.first() else { return };
    let lo = first.index.saturating_sub(2);
    let rows = t.notes.iter().skip(lo).take(8).collect::<Vec<_>>();
    ui.label(RichText::new("Playing style").strong().color(p.text));
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 49.), egui::Sense::hover());
    let w = r.width() / rows.len().max(1) as f32;
    for (i, n) in rows.iter().enumerate() {
        let is_plucked = plucked(s, n.start_ms);
        let ink = if is_plucked { p.warning } else { p.accent };
        let rect = Rect::from_min_size(r.min + egui::vec2(i as f32 * w, 16.), egui::vec2((w - 1.).max(1.), 30.));
        ui.painter().text(rect.center_top() - egui::vec2(0., 8.), Align2::CENTER_CENTER, (n.index + 1).to_string(), FontId::monospace(10.), p.muted);
        ui.painter().rect_filled(rect, crate::theme::RADIUS_MARK, p.panel.lerp_to_gamma(ink, 0.16));
        if w > 20. {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, if is_plucked { "Piz" } else { "Bow" }, crate::theme::semibold(10.), ink);
        }
        if notes.iter().any(|a| a.index == n.index) {
            ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(2., p.clap));
        }
    }
}
