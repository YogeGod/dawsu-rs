use super::{Pick, TimingApp};
use crate::theme::*;
use eframe::egui::{self, Color32 as C, Mesh, Painter, Pos2, RichText, Shape, Stroke, Ui, Vec2, vec2};
use std::f32::consts::{PI, TAU};

impl TimingApp {
    pub(super) fn start(&mut self, ui: &mut Ui) {
        let bounds = ui.available_rect_before_wrap();
        let scale = (bounds.width() / 1010.).min((bounds.height() - 225.) / 270.).clamp(0.65, 1.52);
        let y = bounds.center().y - 105.;
        score(ui.painter(), egui::pos2(bounds.center().x, y), scale);
        ui.add_space((y + 126. * scale - bounds.top()).max(0.));
        let hovering = self.picker.is_none() && !self.help && ui.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            ui.painter().rect_filled(bounds, 0, CYAN.gamma_multiply(0.07));
            ui.painter().rect_stroke(bounds.shrink(8.), RADIUS_PANEL, (2., CYAN), egui::StrokeKind::Inside);
        }
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            ui.label(RichText::new(crate::APP).font(semibold(38. + (scale - 1.) * 12.)));
            ui.add_space(3.);
            let prompt = if hovering { "Release to open" } else { "Drop a song or map here" };
            ui.label(RichText::new(prompt).size(20.).color(if hovering { CYAN } else { INK }));
            ui.label(RichText::new("MP3, OGG, WAV, FLAC, .osu or a mapset folder").size(14.).color(DIM));
            ui.add_space(19.);
            ui.allocate_ui_with_layout(vec2(484., 42.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                if Symbol::File.button(ui, "Open song or map", 186., 42., CYAN, true).on_hover_text("Ctrl+O").clicked() {
                    self.pick(ui.ctx(), Pick::Song);
                }
                if Symbol::Folder.button(ui, "Open folder", 138., 42., CARD, true).clicked() {
                    self.pick(ui.ctx(), Pick::Folder);
                }
                if Symbol::Play.button(ui, "Try example", 136., 42., CARD, true).on_hover_text("Practise timing a tempo change").clicked() {
                    self.session.demo();
                    self.sync_song();
                }
            });
        });
    }
}

// A stereo pair winds in towards the same downbeat. Keep the sample count
// independent of window size and render the soft light as a single mesh.
fn score(p: &Painter, center: Pos2, s: f32) {
    let point = |x, y| center + vec2(x, y) * s;
    for side in [-1., 1.] {
        let ink = if side < 0. { VIOLET } else { CYAN };
        let origin = point(side * 101., 0.);
        let mut light = Mesh::default();
        light.colored_vertex(origin, ink.gamma_multiply(0.17));
        for n in 0..=64 {
            let v = Vec2::angled(n as f32 * TAU / 64.);
            light.colored_vertex(origin + vec2(v.x * 344., v.y * 140.) * s, C::TRANSPARENT);
            if n > 0 {
                light.add_triangle(0, n, n + 1);
            }
        }
        p.add(Shape::mesh(light));
        for i in 1..=94 {
            let x = i as f32 * 5.;
            let h = if i % 16 == 0 {
                9.
            } else if i % 4 == 0 {
                5.
            } else {
                1.8
            };
            let c = ink.gamma_multiply(0.44 * (1. - x / 480.));
            p.line_segment([point(side * x, -h), point(side * x, h)], (1., c));
        }
        for i in 0..32 {
            let f = i as f32 / 31.;
            let weight = (f - 0.5).abs() * 2.;
            let color = ink.lerp_to_gamma(if side < 0. { CYAN } else { TEAL }, f * 0.68);
            let mut line = Vec::with_capacity(221);
            for j in 0..=116 {
                let t = j as f32 / 116.;
                let x = 470. - 390. * t * (1. + t.powi(5) * (1. - t));
                let wave = (t * PI).sin();
                let phase = t * TAU * 1.62 + f * 2.35 + side * 0.45;
                let crest = phase.sin() * (18. + 59. * t) + 27. * (f - 0.5);
                let y = wave * egui::lerp(crest..=73., t.powi(8)) + 11. * (t * TAU * 3. + f).sin() * (1. - t) * t;
                line.push(point(side * x, side * y));
            }
            // The fan opens out as it meets the dial, then narrows again.
            for j in 1..=104 {
                let t = j as f32 / 104.;
                let a = -t * TAU * 0.89;
                let r = 80. - 52. * t + (f - 0.5) * 39. * (PI * t).sin();
                line.push(point(side * r * a.cos(), side * r * a.sin()));
            }
            p.add(Shape::line(line, Stroke::new(0.75 + 0.38 * weight, color.gamma_multiply(0.25 + 0.48 * weight.powi(3)))));
        }
    }
    for (r, alpha) in [(25., 0.28), (94., 0.16), (106., 0.22)] {
        p.circle_stroke(center, r * s, (1., VIOLET.gamma_multiply(alpha)));
    }
    for i in 0..96 {
        let dir = Vec2::angled(i as f32 * TAU / 96.) * s;
        let (len, ink) = if i % 24 == 0 {
            (13., INK)
        } else if i % 6 == 0 {
            (8., CYAN)
        } else {
            (3., DIM.gamma_multiply(0.6))
        };
        p.line_segment([center + dir * 98., center + dir * (98. + len)], (1.2, ink));
    }
    for (x, h) in [(-240., 66.), (0., 118.), (240., 66.)] {
        let tip = point(x, -h);
        let color = if x == 0. { RED } else { RED.gamma_multiply(0.83) };
        p.line_segment([tip, point(x, h)], (1.4, color));
        p.add(Shape::convex_polygon(vec![tip + vec2(-5., 0.) * s, tip + vec2(5., 0.) * s, tip + vec2(0., 7.) * s], color, Stroke::NONE));
        p.circle_filled(point(x, 0.), 4.5 * s, BG);
        p.circle_stroke(point(x, 0.), 4.5 * s, (1.8, color));
    }
    p.circle_filled(center, 24. * s, TOP);
    pulse(p, center, 1.52 * s);
}
