//! The helper's mascot (owner decision 2026-12-11: the owner's own edited Nano Banana picture of a
//! pink snare drum, shipped as a small PNG; replaces the earlier "drawn by the app" rule). It is still unless the panel is open (it blinks)
//! or a reply just arrived (a 1 s bounce), so a closed helper never asks for a repaint.

use crate::theme::Palette;
use eframe::egui::{self, Color32, pos2, vec2};
use std::time::Duration;

/// Side of the mascot's square, in points.
pub(crate) const SIZE: f32 = 44.0;
/// How long the mascot bounces after a reply.
pub(crate) const BOUNCE_SECS: f64 = 1.0;
/// While the panel is open the mascot blinks every `BLINK_EVERY` s, eyes shut for `BLINK_SHUT` s.
const BLINK_EVERY: f64 = 4.0;
const BLINK_SHUT: f64 = 0.15;

/// How the mascot looks at time `now` (egui input time, seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    /// Upward offset in points.
    pub(crate) lift: f32,
    pub(crate) eyes_shut: bool,
    /// Rotation in radians around the mascot's centre (hover wiggle).
    pub(crate) tilt: f32,
}

/// How long the wiggle runs after the pointer comes onto the mascot.
const WIGGLE_SECS: f64 = 0.6;
/// How long the jump runs after a click.
const JUMP_SECS: f64 = 0.4;

/// Pointer contact with the mascot: the hover wiggle and the click jump (owner request 2026-12-11).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Touch {
    /// When the pointer last came onto the mascot.
    pub(crate) hover_from: Option<f64>,
    /// When the mascot was last clicked.
    pub(crate) jump_from: Option<f64>,
    hovered: bool,
}

impl Touch {
    /// Records this frame's hover state; a new hover starts the wiggle.
    pub(crate) fn hover(&mut self, now: f64, hovered: bool) {
        if hovered && !self.hovered {
            self.hover_from = Some(now);
        }
        self.hovered = hovered;
    }

    /// True while the wiggle or the jump still runs, so the caller asks for the next frame.
    pub(crate) fn moving(&self, now: f64) -> bool {
        running(self.hover_from, now, WIGGLE_SECS) || running(self.jump_from, now, JUMP_SECS)
    }
}

fn running(from: Option<f64>, now: f64, secs: f64) -> bool {
    from.is_some_and(|t| (0.0..secs).contains(&(now - t)))
}

/// `bounce_from`: when the last reply arrived. `open`: the panel is open.
pub(crate) fn pose(now: f64, open: bool, bounce_from: Option<f64>) -> Pose {
    let lift = match bounce_from.map(|t| now - t) {
        Some(t) if (0.0..BOUNCE_SECS).contains(&t) => ((t * std::f64::consts::TAU * 2.0).sin().abs() * 6.0 * (1.0 - t / BOUNCE_SECS)) as f32,
        _ => 0.0,
    };
    Pose { lift, eyes_shut: open && now.rem_euclid(BLINK_EVERY) >= BLINK_EVERY - BLINK_SHUT, tilt: 0.0 }
}

impl Pose {
    /// Adds the hover wiggle (a fading side-to-side tilt) and the click jump (one hop) to this pose.
    pub(crate) fn touched(mut self, now: f64, touch: &Touch) -> Pose {
        if let Some(t) = touch.hover_from.map(|t| now - t).filter(|t| (0.0..WIGGLE_SECS).contains(t)) {
            self.tilt = ((t * std::f64::consts::TAU * 3.0).sin() * 0.14 * (1.0 - t / WIGGLE_SECS)) as f32;
        }
        if let Some(t) = touch.jump_from.map(|t| now - t).filter(|t| (0.0..JUMP_SECS).contains(t)) {
            self.lift = self.lift.max(((t / JUMP_SECS * std::f64::consts::PI).sin() * 10.0) as f32);
        }
        self
    }
}

/// When the mascot needs the next frame: every frame while it bounces, at the next blink edge
/// while the panel is open, never otherwise (the app can idle).
pub(crate) fn next_repaint(now: f64, open: bool, bounce_from: Option<f64>) -> Option<Duration> {
    if bounce_from.is_some_and(|t| (0.0..BOUNCE_SECS).contains(&(now - t))) {
        return Some(Duration::ZERO);
    }
    if !open {
        return None;
    }
    let phase = now.rem_euclid(BLINK_EVERY);
    let edge = if phase < BLINK_EVERY - BLINK_SHUT { BLINK_EVERY - BLINK_SHUT } else { BLINK_EVERY };
    Some(Duration::from_secs_f64((edge - phase).max(0.001)))
}

/// The owner's own mascot picture (Nano Banana, edited by the owner), background cut out, 176 px.
const PICTURE: &[u8] = include_bytes!("../../assets/test_helper/mascot.png");

/// The mascot texture, made once per egui context and kept in its memory.
fn texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("dawsu-test-helper-mascot-texture");
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(handle);
    }
    let rgba = image::load_from_memory(PICTURE).ok()?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let picture = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let handle = ctx.load_texture("test_helper_mascot", picture, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    Some(handle)
}

/// Paints the mascot into the square `rect`. A blink is a small squash, since a picture cannot shut its eyes.
pub(crate) fn paint(painter: &egui::Painter, rect: egui::Rect, _palette: &Palette, pose: Pose) {
    let Some(texture) = texture(painter.ctx()) else { return };
    let rect = rect.translate(vec2(0.0, -pose.lift));
    let rect = if pose.eyes_shut { egui::Rect::from_min_max(pos2(rect.min.x, rect.min.y + rect.height() * 0.06), rect.max) } else { rect };
    let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    if pose.tilt != 0.0 {
        mesh.rotate(egui::emath::Rot2::from_angle(pose.tilt), rect.center_bottom());
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_mascot_with_no_recent_reply_never_asks_for_a_frame() {
        for now in [0.0, 1.0, 3.9, 100.0] {
            assert_eq!(next_repaint(now, false, None), None);
            assert_eq!(next_repaint(now, false, Some(now - 5.0)), None, "an old reply does not keep it moving");
            assert_eq!(pose(now, false, None), Pose { lift: 0.0, eyes_shut: false, tilt: 0.0 }, "still: no bounce, no blink");
        }
    }

    #[test]
    fn a_reply_bounces_the_mascot_for_one_second_then_it_stops() {
        assert_eq!(next_repaint(10.2, false, Some(10.0)), Some(Duration::ZERO));
        assert!(pose(10.1, false, Some(10.0)).lift > 0.0);
        assert_eq!(next_repaint(11.01, false, Some(10.0)), None);
        assert_eq!(pose(11.01, false, Some(10.0)).lift, 0.0);
    }

    #[test]
    fn an_open_panel_blinks_and_waits_for_the_next_blink_edge() {
        assert!(!pose(1.0, true, None).eyes_shut);
        assert!(pose(3.9, true, None).eyes_shut);
        let wait = next_repaint(1.0, true, None).unwrap();
        assert!((wait.as_secs_f64() - 2.85).abs() < 1e-6, "{wait:?}");
        let wait = next_repaint(3.9, true, None).unwrap();
        assert!((wait.as_secs_f64() - 0.1).abs() < 1e-6, "{wait:?}");
    }

    #[test]
    fn hovering_starts_one_short_wiggle_then_it_rests() {
        let mut touch = Touch::default();
        touch.hover(5.0, true);
        assert!(touch.moving(5.1));
        assert!(pose(5.05, false, None).touched(5.05, &touch).tilt != 0.0, "it tilts while wiggling");
        touch.hover(5.2, true);
        assert_eq!(touch.hover_from, Some(5.0), "staying on the mascot does not restart the wiggle");
        assert!(!touch.moving(5.7), "the wiggle ends after 0.6 s");
        assert_eq!(pose(5.7, false, None).touched(5.7, &touch).tilt, 0.0);
        touch.hover(6.0, false);
        touch.hover(6.5, true);
        assert_eq!(touch.hover_from, Some(6.5), "coming back starts a new wiggle");
    }

    #[test]
    fn a_click_jumps_once() {
        let touch = Touch { jump_from: Some(2.0), ..Touch::default() };
        assert!(pose(2.2, false, None).touched(2.2, &touch).lift > 9.0, "top of the hop");
        assert!(touch.moving(2.3));
        assert!(!touch.moving(2.41));
        assert_eq!(pose(2.41, false, None).touched(2.41, &touch).lift, 0.0);
    }
}
