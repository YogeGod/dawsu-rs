use super::*;
use egui::{Align2, Color32, Painter, Pos2};

pub(super) fn preset(ui: &mut Ui, kit: ClickKit, selected: bool, width: f32) -> egui::Response {
    let response = ui.add_sized([width, 28.], toggle("", selected)).accessible_name(format!("Set {}", kit.name()));
    let (color, note) = match kit {
        ClickKit::Classic => (INK, "A clear pitched tick that rises with each accent."),
        ClickKit::Block => (BRIGHT, "A sharp, hollow wooden clack."),
        ClickKit::Clave => (BRIGHT, "A short, rounded wooden tap."),
        ClickKit::Rim => (INK, "A snare rim crack with a hard attack."),
        ClickKit::Oak => (BRIGHT, "A compact, muted knock."),
        ClickKit::Stick => (BRIGHT, "A thin, bright pair of stick taps."),
        ClickKit::Spring => (INK, "A metallic tick with a springy ring."),
        ClickKit::Bell => (BRIGHT, "Two hollow tones that ring out together."),
        ClickKit::Hat => (TEAL, "A tight burst of cymbal hiss."),
        ClickKit::Shaker => (TEAL, "A short, grainy shake."),
        ClickKit::Tambourine => (TEAL, "A loose cluster of ringing jingles."),
        ClickKit::DrumKit => (INK, "Kick on Strong, closed hat on Accent, open hat on Normal and snare on Soft."),
        ClickKit::Tom => (INK, "A low drum tone that bends downward."),
        ClickKit::Digital => (TEAL, "A short electronic blip with a nasal edge."),
        ClickKit::Pulse => (TEAL, "A very short, muted pulse."),
    };
    let left = response.rect.left_center();
    let ink = if selected { CYAN } else { INK };
    glyph(ui.painter(), left + vec2(19., 0.), kit, if selected || response.hovered() { ink } else { color.gamma_multiply(0.82) });
    ui.painter().text(left + vec2(37., 0.), Align2::LEFT_CENTER, kit.name(), egui::FontId::proportional(13.), ink);
    response.on_hover_text(note)
}

fn glyph(p: &Painter, center: Pos2, kit: ClickKit, ink: Color32) {
    let at = |x: i8, y: i8| center + vec2(f32::from(x), f32::from(y));
    let pen = Stroke::new(1.45, ink);
    let path = |points: &[(i8, i8)]| {
        p.add(egui::Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    };
    let ring = |x, y, r| {
        p.circle_stroke(at(x, y), r, pen);
    };
    let dot = |x, y| {
        p.circle_filled(at(x, y), 1.4, ink);
    };
    match kit {
        ClickKit::Classic => {
            path(&[(-6, 8), (-2, -8), (2, -8), (6, 8), (-6, 8)]);
            path(&[(0, 5), (7, -6)]);
            dot(5, -3);
        }
        ClickKit::Block => {
            path(&[(-9, -3), (4, -6), (9, -3), (9, 4), (-4, 7), (-9, 4), (-9, -3), (-4, 0), (9, -3)]);
            path(&[(-4, 0), (-4, 7)]);
            path(&[(-1, 3), (6, 1)]);
        }
        ClickKit::Clave => {
            for x in [-8, 0] {
                path(&[(x, 5), (x + 5, -7), (x + 8, -5), (x + 3, 7), (x, 5)]);
            }
        }
        ClickKit::Rim => {
            path(&[(-9, 0), (-5, 3), (5, 3), (9, 0), (9, 4), (5, 7), (-5, 7), (-9, 4), (-9, 0)]);
            path(&[(-7, -8), (4, 1)]);
            path(&[(5, -3), (8, -6)]);
            path(&[(2, -5), (2, -8)]);
        }
        ClickKit::Oak => {
            ring(0, 0, 8.);
            ring(-1, 1, 4.5);
            dot(-2, 1);
            path(&[(3, -3), (6, -6)]);
        }
        ClickKit::Stick => {
            path(&[(-7, 8), (6, -6)]);
            path(&[(7, 8), (-6, -6)]);
            dot(-7, -7);
            dot(7, -7);
        }
        ClickKit::Spring => {
            path(&[(-5, -8), (5, -8), (5, -6), (-5, -3), (-5, -1), (5, -4), (5, -1), (-5, 2), (-5, 4), (5, 1), (5, 4), (-5, 7), (5, 7)]);
        }
        ClickKit::Bell => {
            path(&[(-3, -5), (-8, 5), (0, 8), (8, 5), (3, -5), (-3, -5)]);
            path(&[(-8, 5), (0, 3), (8, 5)]);
            path(&[(-2, -5), (-2, -8), (2, -8), (2, -5)]);
        }
        ClickKit::Hat => {
            path(&[(0, -8), (0, 8)]);
            path(&[(-9, 0), (-3, -2), (0, -4), (3, -2), (9, 0), (-9, 0)]);
            path(&[(-9, 3), (9, 3)]);
        }
        ClickKit::Shaker => {
            path(&[(-8, 2), (2, -8), (6, -7), (8, -3), (8, -1), (-2, 8), (-6, 7), (-8, 4), (-8, 2)]);
            path(&[(-5, -1), (1, 5)]);
            path(&[(-1, -5), (5, 1)]);
        }
        ClickKit::Tambourine => {
            ring(0, 0, 6.);
            for (x, y) in [(-8, 0), (8, 0), (0, -8), (0, 8)] {
                ring(x, y, 1.7);
            }
        }
        ClickKit::DrumKit => {
            ring(0, 3, 5.);
            path(&[(-9, -6), (-2, -6), (-2, -3), (-9, -3), (-9, -6)]);
            path(&[(3, -6), (9, -6)]);
            path(&[(7, -8), (7, 5)]);
            path(&[(-7, -3), (-7, 5)]);
        }
        ClickKit::Tom => {
            path(&[(-8, -4), (-4, -7), (4, -7), (8, -4), (4, -1), (-4, -1), (-8, -4), (-7, 5), (-3, 7), (3, 7), (7, 5), (8, -4)]);
            for x in [-4, 4] {
                path(&[(x, 0), (x, 4)]);
            }
        }
        ClickKit::Digital => {
            path(&[(-6, -6), (6, -6), (6, 6), (-6, 6), (-6, -6)]);
            for x in [-3, 0, 3] {
                path(&[(x, -9), (x, -6)]);
                path(&[(x, 6), (x, 9)]);
            }
            hit_diamond(p, center, 3., ink, Stroke::NONE);
        }
        ClickKit::Pulse => {
            hit_diamond(p, center, 4., ink, Stroke::NONE);
            for sign in [-1, 1] {
                path(&[(sign * 6, -5), (sign * 9, 0), (sign * 6, 5)]);
            }
        }
    }
}
