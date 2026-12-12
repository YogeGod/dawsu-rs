//! Cubase-style waveform painting: a light peak band from the true min/max of each pixel column,
//! a stronger RMS core inside it, and outline lines on both edges. Shapes only, no textures.

use dawsu_application::media_facets::Role;
use dawsu_application::media_pool_wave::{AttackTimes, WaveColumns, WavePixel};
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, Stroke};

/// Widest waveform painted at full detail; wider rects reuse this many columns.
const MAX_PIXELS: usize = 4_096;
/// A hit later than this (osu! "late impact") is marked.
pub const LATE_IMPACT_MS: f32 = 5.0;

/// A role's color, used to tint its waveform and its label.
pub fn role_color(role: Role) -> Color32 {
    let p = crate::theme::palette();
    match role {
        Role::Kick => p.kick,
        Role::Snare => p.clap,
        Role::Clap => Color32::from_rgb(0xff, 0x7b, 0x8a),
        Role::Hat => p.hat,
        Role::Cymbal => p.teal,
        Role::Tom => p.percussion,
        Role::Perc => Color32::from_rgb(0xc8, 0xb0, 0x7a),
        Role::Other => p.accent,
    }
}

fn band(mesh: &mut Mesh, xs: &[f32], top: &[f32], bottom: &[f32], color: impl Fn(usize) -> Color32) {
    let base = mesh.vertices.len() as u32;
    for i in 0..xs.len() {
        mesh.colored_vertex(Pos2::new(xs[i], top[i]), color(i));
        mesh.colored_vertex(Pos2::new(xs[i], bottom[i]), color(i));
        if i > 0 {
            let a = base + 2 * (i as u32 - 1);
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 3, a + 2);
        }
    }
}

/// Paints `wave` into `rect` in `color`. `gain` zooms the amplitude (1.0 = full scale).
pub fn paint_wave(painter: &egui::Painter, rect: Rect, wave: &WaveColumns, color: Color32, gain: f32) {
    let p = crate::theme::palette();
    let mid = rect.center().y;
    let half = (rect.height() * 0.5 - 1.0).max(1.0);
    painter.line_segment([Pos2::new(rect.left(), mid), Pos2::new(rect.right(), mid)], Stroke::new(1.0, p.border));
    let width = (rect.width().round() as usize).clamp(1, MAX_PIXELS);
    if wave.is_empty() {
        return;
    }
    let step = rect.width() / width as f32;
    let px = wave.fold(width);
    let xs: Vec<f32> = (0..width).map(|i| rect.left() + (i as f32 + 0.5) * step).collect();
    paint_pixels(painter, mid, half, &xs, &px, gain, |_| color, color.gamma_multiply(0.95));
}

/// Paints folded pixel columns `px` at `xs` around the line `mid`, `half` px each way at full
/// scale: the peak band and the RMS core in each column's `color`, and the `edge` outlines.
/// `gain` zooms the amplitude; peaks past `half` are cut there.
#[allow(clippy::too_many_arguments)]
pub fn paint_pixels(painter: &egui::Painter, mid: f32, half: f32, xs: &[f32], px: &[WavePixel], gain: f32, color: impl Fn(usize) -> Color32, edge: Color32) {
    if xs.is_empty() {
        return;
    }
    let y = |v: f32| mid - (v * gain).clamp(-1.0, 1.0) * half;
    let top: Vec<f32> = px.iter().map(|c| y(c.max)).collect();
    // Keep at least a hairline, so a quiet tail still reads as sound, not as silence.
    let bottom: Vec<f32> = px.iter().zip(&top).map(|(c, t)| y(c.min).max(t + 0.5)).collect();
    let rms_top: Vec<f32> = px.iter().map(|c| y(c.rms.min(c.max.max(0.0)))).collect();
    let rms_bottom: Vec<f32> = px.iter().map(|c| y(-c.rms.min((-c.min).max(0.0)))).collect();
    let mut mesh = Mesh::default();
    band(&mut mesh, xs, &top, &bottom, |i| color(i).gamma_multiply(0.42));
    band(&mut mesh, xs, &rms_top, &rms_bottom, |i| color(i).gamma_multiply(0.92));
    painter.add(Shape::mesh(mesh));
    let edge = Stroke::new(1.0, edge);
    painter.add(Shape::line(xs.iter().zip(&top).map(|(x, y)| Pos2::new(*x, *y)).collect(), edge));
    painter.add(Shape::line(xs.iter().zip(&bottom).map(|(x, y)| Pos2::new(*x, *y)).collect(), edge));
}

/// Shades the silence before the attack and marks a late hit, for a waveform of `duration_ms`
/// (only the first `shown_ms` of it drawn, for a thumbnail of a long file).
pub fn paint_attack(painter: &egui::Painter, rect: Rect, attack: AttackTimes, shown_ms: f32) {
    if shown_ms <= 0.0 || attack.impact_ms <= LATE_IMPACT_MS {
        return;
    }
    let p = crate::theme::palette();
    let x = |ms: f32| rect.left() + (ms / shown_ms).clamp(0.0, 1.0) * rect.width();
    let lead = Rect::from_min_max(rect.left_top(), Pos2::new(x(attack.lead_ms), rect.bottom()));
    painter.rect_filled(lead, 0.0, p.warning.gamma_multiply(0.16));
    let hit = x(attack.impact_ms);
    painter.line_segment([Pos2::new(hit, rect.top()), Pos2::new(hit, rect.bottom())], Stroke::new(1.0, p.warning.gamma_multiply(0.8)));
}

/// "+12 ms" for a late hit, else nothing.
pub fn late_label(attack: AttackTimes) -> Option<String> {
    (attack.impact_ms > LATE_IMPACT_MS).then(|| format!("+{:.0} ms", attack.impact_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_hit_gets_a_label_and_an_on_time_one_does_not() {
        assert_eq!(late_label(AttackTimes { lead_ms: 10.0, impact_ms: 12.4 }), Some("+12 ms".into()));
        assert_eq!(late_label(AttackTimes { lead_ms: 0.0, impact_ms: 5.0 }), None, "5 ms is still on time");
    }

    #[test]
    fn every_role_has_its_own_color() {
        let colors: Vec<Color32> = Role::ALL.iter().map(|r| role_color(*r)).collect();
        for (i, a) in colors.iter().enumerate() {
            assert!(colors[i + 1..].iter().all(|b| b != a), "{:?} shares its color", Role::ALL[i]);
        }
    }
}
