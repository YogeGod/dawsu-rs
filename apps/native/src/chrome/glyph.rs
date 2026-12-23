//! Small toolbar symbols in the 16-unit coordinate system of the design.
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Ui, vec2};

pub(crate) fn draw(ui: &Ui, name: &str, center: Pos2, size: f32, ink: Color32) {
    let paint = ui.painter();
    let scale = size / 16.;
    let at = |x: f32, y: f32| center + vec2(x - 8., y - 8.) * scale;
    let stroke = Stroke::new(1.55 * scale, ink);
    let line = |pts: &[(f32, f32)]| {
        paint.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    match name {
        "Audition" => {
            let points = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 16.;
                    at(8. - 6. * a.cos(), 8. - 6. * a.sin())
                })
                .collect();
            paint.add(Shape::line(points, stroke));
            for x in [2., 11.] {
                line(&[(x, 8.), (x + 3., 8.), (x + 3., 14.), (x, 14.), (x, 8.)]);
            }
        }
        "Duplicate" => {
            line(&[(3., 11.), (1.5, 11.), (1.5, 1.5), (11., 1.5), (11., 3.)]);
            line(&[(5., 5.), (14.5, 5.), (14.5, 14.5), (5., 14.5), (5., 5.)]);
        }
        "LayerWave" => {
            for (x, height) in [(2., 2.), (5., 5.), (8., 7.), (11., 3.), (14., 1.5)] {
                line(&[(x, 8. - height), (x, 8. + height)]);
            }
        }
        "ObjectLines" => {
            for x in [3., 8., 13.] {
                line(&[(x, 1.), (x, 3.)]);
                line(&[(x, 6.), (x, 15.)]);
            }
        }
        "OverviewGrid" => {
            line(&[(2., 2.), (14., 2.), (14., 14.), (2., 14.), (2., 2.)]);
            line(&[(8., 2.), (8., 14.)]);
            line(&[(2., 8.), (14., 8.)]);
        }
        "Export" => {
            line(&[(2., 7.), (2., 14.), (14., 14.), (14., 7.)]);
            line(&[(8., 10.), (8., 1.)]);
            line(&[(4., 5.), (8., 1.), (12., 5.)]);
        }
        "Repeat2" => {
            line(&[(2., 8.), (2., 6.), (4., 4.), (14., 4.), (11., 1.)]);
            line(&[(14., 8.), (14., 10.), (12., 12.), (2., 12.), (5., 15.)]);
        }
        "Close" => {
            line(&[(3.5, 3.5), (12.5, 12.5)]);
            line(&[(12.5, 3.5), (3.5, 12.5)]);
        }
        "Play" => {
            paint.add(Shape::convex_polygon(vec![at(4., 2.), at(14., 8.), at(4., 14.)], ink, Stroke::NONE));
        }
        "Sync" => {
            for sign in [1., -1.] {
                let points = (0..=12)
                    .map(|i| {
                        let a = 0.16 + 2.28 * i as f32 / 12.;
                        at(8. - sign * 6. * a.cos(), 8. - sign * 6. * a.sin())
                    })
                    .chain([at(8. + 6. * sign, 8. - 2. * sign)])
                    .collect();
                paint.add(Shape::line(points, stroke));
            }
            line(&[(14., 2.), (14., 6.), (10., 6.)]);
            line(&[(2., 14.), (2., 10.), (6., 10.)]);
        }
        _ => {
            if let Some(texture) = super::icon(ui.ctx(), name) {
                paint.image(texture.id(), Rect::from_center_size(center, egui::Vec2::splat(size)), Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)), ink);
            }
        }
    }
}
