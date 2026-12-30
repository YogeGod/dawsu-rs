//! Hand-inked idle drum. Each mallet pivots around its moving glove. In the upswing the
//! wrist leads, the mallet hangs in the air, then accelerates into the next hit.
use super::{IDLE_FRAME_SECS, Pose, SIZE};
use eframe::egui::{self, Color32, Painter, Rect, Shape, Stroke, vec2};

const INK: Color32 = Color32::from_rgb(63, 27, 60);
const CREAM: Color32 = Color32::from_rgb(255, 247, 235);
const SKIN: Color32 = Color32::from_rgb(255, 211, 217);
const SHELL: Color32 = Color32::from_rgb(255, 129, 158);
const SHADE: Color32 = Color32::from_rgb(207, 63, 114);
const SILVER: Color32 = Color32::from_rgb(200, 176, 199);

fn strike(beat: f32) -> f32 {
    let t = (beat + 1.0).rem_euclid(2.0) - 1.0;
    let u = (t / if t < 0.0 { 0.36 } else { 0.64 }).clamp(-1.0, 1.0).abs();
    (1.0 - u * u).powi(3)
}

pub(super) fn idle(p: &Painter, rect: Rect, pose: Pose, now: f64) {
    let k = rect.height() / SIZE.y;
    let beat = (now / IDLE_FRAME_SECS).rem_euclid(2.0) as f32;
    let feet = rect.center_bottom() + vec2(pose.shift, -pose.lift) * k;
    let rot = egui::emath::Rot2::from_angle(pose.tilt);
    let at = |x: f32, y: f32| feet + rot * (vec2(x, y - 96.) * pose.stretch * pose.scale * k);
    let line = |pts: &[(f32, f32)], w, color| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), Stroke::new(w * k, color)));
    };
    let oval = |x: f32, y: f32, rx: f32, ry: f32, fill, weight: f32| {
        let points = (0..32)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 32.0;
                at(x + rx * a.cos(), y + ry * a.sin())
            })
            .collect();
        p.add(Shape::convex_polygon(points, fill, Stroke::new(weight * k, INK)));
    };
    let arm = |side: f32| {
        let t = beat - if side > 0.0 { 1.0 } else { 0.0 };
        let hand = strike(t + 0.07);
        let x = side * (46.0 - 2.5 * hand);
        let y = 31.0 + 5.0 * hand + 2.0 * (t * std::f32::consts::PI).sin();
        (x, y, t)
    };
    for side in [-1., 1.] {
        let (x, y, _) = arm(side);
        let curve = [(side * 31., 65.), (side * 39., 60.), (side * 44., 52.), (x, y)];
        line(&curve, 6., INK);
        line(&curve, 3., SILVER);
    }
    // Rolled metal hoops, a blush shell and a single hard cel shadow.
    oval(0., 84., 35., 10., SILVER, 1.8);
    let body = [(-35., 41.), (35., 41.), (35., 81.), (31., 85.), (18., 89.), (0., 91.), (-18., 89.), (-31., 85.), (-35., 81.)];
    p.add(Shape::convex_polygon(body.iter().map(|&(x, y)| at(x, y)).collect(), SHELL, Stroke::new(1.7 * k, INK)));
    line(&[(31., 44.), (31., 82.), (26., 85.)], 5., SHADE);
    line(&[(-31., 48.), (-31., 76.)], 2.5, SKIN);
    oval(0., 42., 36., 11., SILVER, 1.8);
    oval(0., 39., 36., 10., CREAM, 1.8);
    oval(0., 39., 32., 7.6, SKIN, 1.1);
    p.text(at(0., 39.), egui::Align2::CENTER_CENTER, "osu!", egui::FontId::proportional(11. * k), SHADE);
    for side in [-1., 1.] {
        for y in [52., 83.] {
            oval(side * 26., y, 2.4, 4., CREAM, 1.1);
        }
        let x = side * 13.;
        line(&[(x - 6., 65.), (x - 2., 62.), (x + 2., 62.), (x + 6., 65.)], 2.6, INK);
        line(&[(x - 4., 57. - side), (x, 56.), (x + 4., 57. + side)], 1.35, INK);
        for i in [-1., 0., 1.] {
            let xx = 18. * side + 2.6 * i;
            line(&[(xx, 68.), (xx - 2., 72.)], 1.2, SHADE);
        }
    }
    let jaw = 1.8 * (beat * std::f32::consts::TAU - 0.9).sin();
    let smile = [(-8., 70.), (8., 70.), (6., 77.), (3., 81. + jaw), (-2., 81. + jaw), (-6., 78.)];
    p.add(Shape::convex_polygon(smile.iter().map(|&(x, y)| at(x, y)).collect(), INK, Stroke::NONE));
    oval(0., 78. + jaw, 4.2, 2.2, SHELL, 0.);
    for side in [-1., 1.] {
        let (x, y, t) = arm(side);
        let hit = strike(t);
        let angle = -1.08 + 1.25 * hit + 0.10 * (t * std::f32::consts::PI).sin();
        let dx = -side * angle.cos();
        let dy = angle.sin();
        let tip = (x + 26. * dx, y + 26. * dy);
        let stick = [(x - 10. * dx, y - 10. * dy), tip];
        line(&stick, 4.6, INK);
        line(&stick, 2.1, CREAM);
        oval(tip.0, tip.1, 3.8, 3.8, SHELL, 1.5);
        oval(tip.0 - 1., tip.1 - 1., 1.2, 1.1, CREAM, 0.);
        oval(x, y + 5., 6., 3., SILVER, 1.4);
        oval(x, y, 7., 6.5, CREAM, 1.7);
        for i in [-1., 0., 1.] {
            oval(x + 3.6 * i, y - 3., 2.55, 3.45, CREAM, 1.);
        }
        oval(x - 4. * side, y + 1., 3.4, 2.6, CREAM, 1.1);
        if hit > 0.6 {
            for i in [-1., 1.] {
                line(&[(tip.0 + 5. * i, tip.1 - 5.), (tip.0 + 8. * i, tip.1 - 10. * hit)], 1.7, SHADE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sticks_take_turns_and_rebound_more_slowly_than_they_fall() {
        assert_eq!((strike(0.), strike(1.), strike(2.)), (1., 0., 1.));
        assert!(strike(0.2) > strike(-0.2));
        for n in 0..120 {
            let beat = n as f32 / 30.;
            assert!((strike(beat + 1. / 30.) - strike(beat)).abs() < 0.18);
        }
    }
}
