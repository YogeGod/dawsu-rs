use super::*;

/// Sticky bottom footer pinned at the bottom of the Inspector in Keysounds mode (`.insp-ks-foot`):
/// yellow-bordered chord alert banner + the blue 32 px Export to Hitsounds with its ▾.
pub fn inspector_footer(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll) {
    let p = &crate::theme::palette();
    let Some(summary) = roll.summary.clone() else { return };
    let any_notes = summary.tracks.iter().any(|t| t.note_count > 0);
    let disabled = ks::generate_is_off(any_notes, roll.generating);
    roll.checks.update(app, summary.revision);
    let checks_banner = chord_check::banner(roll.checks.rows.len());
    let mut export_to_hitsounds = false;
    let mut generate_diff = false;

    let top_rect = ui.available_rect_before_wrap();
    ui.painter().hline(top_rect.left()..=top_rect.right(), top_rect.top() + 0.5, Stroke::new(1.0, p.border));
    egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 10 }).show(ui, |ui| {
        let full_w = ui.available_width().max(120.0);
        if !checks_banner.is_empty() {
            let (cr, cresp) = ui.allocate_exact_size(egui::vec2(full_w, 30.0), egui::Sense::click());
            let fill = p.warning.gamma_multiply(if cresp.hovered() { 0.11 } else { 0.06 });
            let border = p.warning.gamma_multiply(0.45);
            ui.painter().rect(cr, RADIUS_SMALL, fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
            ui.painter().text(
                Pos2::new(cr.left() + 10.0, cr.center().y),
                Align2::LEFT_CENTER,
                format!("⚠ {checks_banner}"),
                crate::theme::semibold(12.0),
                p.warning,
            );
            ui.painter().text(Pos2::new(cr.right() - 10.0, cr.center().y), Align2::RIGHT_CENTER, "›", crate::theme::semibold(14.0), p.warning);
            if cresp.on_hover_text("Open timing & duplicate checks").clicked() {
                roll.chords_open = !roll.chords_open;
            }
            ui.add_space(6.0);
        }
        // The main button, blue like every other one (owner, 2026-12-23), 32 px high, with a 30 px arrow.
        let (cta_r, _) = ui.allocate_exact_size(egui::vec2(full_w, 32.0), egui::Sense::hover());
        let more_w = 30.0;
        let go_r = Rect::from_min_max(cta_r.min, Pos2::new((cta_r.right() - more_w).max(cta_r.left() + 40.0), cta_r.bottom()));
        let more_r = Rect::from_min_max(Pos2::new(go_r.right(), cta_r.top()), cta_r.max);
        let go_sense = if disabled { egui::Sense::hover() } else { egui::Sense::click() };
        let go_resp = ui.interact(go_r, ui.scope_id().with("ks-gen-go"), go_sense);
        let performance = summary.performance["edited"] == true;
        let label = if performance { "Generate [Keysounds]" } else { "Export to Hitsounds" };
        go_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, label));
        let go_resp = go_resp.on_hover_text(if performance {
            "Generate a new [Keysounds] difficulty with the chosen keys, strums and playing styles."
        } else {
            "Export one sound per note at its original time."
        });
        let more_resp = ui.interact(more_r, ui.scope_id().with("ks-gen-more"), go_sense);
        more_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, "More Export options"));
        let more_resp = more_resp.on_hover_text("More Export options");

        let fill = |part: &egui::Response| match (disabled, part.hovered()) {
            (true, _) => Color32::TRANSPARENT,
            (false, true) => p.focus,
            (false, false) => p.accent,
        };
        let (go_fill, more_fill) = (fill(&go_resp), fill(&more_resp));
        let ink = if disabled { p.disabled } else { p.accent_ink };

        if disabled {
            crate::chrome::off_edge(ui, go_r.union(more_r));
        }
        ui.painter().rect_filled(go_r, egui::CornerRadius { nw: RADIUS_SMALL, ne: 0, sw: RADIUS_SMALL, se: 0 }, go_fill);
        ui.painter().text(go_r.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(12.0), ink);
        ui.painter().rect_filled(more_r, egui::CornerRadius { nw: 0, ne: RADIUS_SMALL, sw: 0, se: RADIUS_SMALL }, more_fill);
        ui.painter().vline(more_r.left() + 0.5, more_r.top()..=more_r.bottom(), Stroke::new(1.0, Color32::from_black_alpha(89)));
        crate::chrome::chevron(ui.painter(), more_r.center(), true, ink);

        if !disabled && go_resp.clicked() {
            generate_diff = performance;
            export_to_hitsounds = !performance;
        }
        if !disabled {
            egui::Popup::menu(&more_resp).show(|ui| {
                crate::theme::menu(ui);
                ui.set_min_width(180.0);
                if ui
                    .button(if performance { "Export original notes" } else { "Export to Hitsounds" })
                    .on_hover_text("One sound per original note on the open map. Skips key assignments and playing styles.")
                    .clicked()
                {
                    export_to_hitsounds = true;
                    ui.close();
                }
                if ui.button("Generate [Keysounds]").clicked() {
                    generate_diff = true;
                    ui.close();
                }
                if ui.button("Bounce & Deduplicate…").clicked() {
                    roll.bounce = true;
                    ui.close();
                }
            });
        }
    });

    if export_to_hitsounds {
        if summary.performance["edited"] == true {
            roll.export_notes(ui, app, true);
        } else {
            roll.spawn_hitsound_export(ui, app);
        }
    }
    if generate_diff {
        roll.spawn_generate_diff(ui, app);
    }
}
