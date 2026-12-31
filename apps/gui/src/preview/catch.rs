//! osu!catch in the map preview: fruits, droplets and bananas fall to the line where the catcher
//! stands, and each one lights up there when its hitsound plays. No skin and no catcher.

use super::{Model, Object, PLAYFIELD, SCREEN, clamp01, colour, combo_colour, white};
use eframe::egui::{self, Pos2, Stroke};

/// How long the light of a landed object takes to fade.
const LIGHT: f64 = 200.0;
const BANANA: &str = "#fff000";

/// One object on screen: how far down the playfield it is, and how bright its light is (0 while
/// it falls).
#[derive(Debug, PartialEq)]
pub struct Falling<'a> {
    pub object: &'a Object,
    pub y: f64,
    pub light: f64,
}

/// What is on screen at `time`, the last to land first, so the next one is drawn on top.
pub fn falling(model: &Model, time: f64) -> Vec<Falling<'_>> {
    // They come in over the top edge of the preview, above the playfield.
    let way = PLAYFIELD.1 + (SCREEN.1 - PLAYFIELD.1) / 2.0 + model.radius;
    let start = model.objects.partition_point(|o| o.time <= time - LIGHT);
    let mut shown: Vec<_> = model.objects[start..]
        .iter()
        .take_while(|o| (o.time - time) * PLAYFIELD.1 <= way * model.preempt)
        .filter(|o| o.time > time || o.sounds)
        .map(|object| {
            let left = object.time - time;
            let landed = left <= 0.0;
            Falling {
                object,
                y: if landed { PLAYFIELD.1 } else { PLAYFIELD.1 * (1.0 - left / model.preempt) },
                light: if landed { 1.0 + left / LIGHT } else { 0.0 },
            }
        })
        .collect();
    shown.reverse();
    shown
}

/// Draws the catcher's line and what falls to it. `at` is a playfield point on screen.
pub fn paint(painter: &egui::Painter, model: &Model, time: f64, scale: f64, at: impl Fn((f64, f64)) -> Pos2) {
    painter.line_segment([at((0.0, PLAYFIELD.1)), at(PLAYFIELD)], Stroke::new(2.0, white(0.35)));
    for Falling { object, y, light } in falling(model, time) {
        let (size, fill) = match object.kind.as_str() {
            "droplet" => (0.4, combo_colour(model, object)),
            "tinyDroplet" => (0.2, combo_colour(model, object)),
            "banana" => (0.6, BANANA),
            _ => (1.0, combo_colour(model, object)),
        };
        let centre = at((object.x, y));
        let r = (model.radius * scale * size) as f32;
        if light > 0.0 {
            painter.circle(centre, r * (1.5 - 0.5 * light as f32), white(light), Stroke::new(2.0, colour(fill, clamp01(light))));
        } else {
            painter.circle(centre, r, colour(fill, 0.85), Stroke::new(if size < 1.0 { 1.0 } else { 2.0 }, white(1.0)));
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/preview/catch.rs"]
mod tests;
