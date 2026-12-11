//! The helper's mascot: the owner's drum (owner design 2026-12-11, `dawsu-mascot.zip`). Two idle
//! frames swap every 500 ms (alternating stick hits). On top of the frames, small code motion keeps
//! it alive and a bit goofy (owner request 2026-12-11, "Konosuba-like, tiny movements in between"):
//! it bobs to the beat, squashes on each stick hit and springs back, breathes, leans toward the
//! hitting stick, sways slowly, and every few seconds does a random little double hop. A click shows
//! the "both sticks hit" frame with a pop; hovering starts a wiggle; a reply bounces it for 1 s.
//! It moves on every frame the app draws anyway (mouse, playback) and asks for 30 frames per second
//! of its own only while the owner is active or the helper is open; an idle app stays idle.
//! Pictures load with the `image` crate the app already uses (no `egui_extras`).

use crate::theme::Palette;
use eframe::egui::{self, Color32, Vec2, pos2, vec2};
use std::f64::consts::{PI, TAU};
use std::time::Duration;

/// On-screen size in points (the frames are 432 x 346).
pub(crate) const SIZE: Vec2 = vec2(120.0, 96.0);
/// The small face in the collapsed recording bar.
pub(crate) const SMALL: Vec2 = vec2(44.0, 35.2);
/// How long the mascot bounces after a reply.
pub(crate) const BOUNCE_SECS: f64 = 1.0;
/// Time each idle frame is shown (one stick hit).
const IDLE_FRAME_SECS: f64 = 0.5;
/// How long the click reaction stays on screen.
const CLICK_SECS: f64 = 0.35;
/// How much the mascot grows when clicked (8 %, easing back).
const CLICK_POP: f32 = 0.08;
/// How long the wiggle runs after the pointer comes onto the mascot.
const WIGGLE_SECS: f64 = 0.6;
/// One random goofy double hop happens once in every window of this many seconds.
const GOOF_EVERY: f64 = 7.0;
/// How long the goofy double hop lasts.
const GOOF_SECS: f64 = 0.7;
/// Redraw rate while the mascot asks for its own frames.
const FRAME_SECS: f64 = 1.0 / 30.0;
/// How long after the owner's last input (mouse, keys) the mascot keeps asking for its own frames.
pub(crate) const AWAKE_SECS: f64 = 1.0;

/// Which picture the mascot shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    Idle1,
    Idle2,
    Click,
}

/// How the mascot looks at time `now` (egui input time, seconds). Distances are in points at full
/// size; `paint` scales them down for the small face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    pub(crate) frame: Frame,
    /// Upward offset.
    pub(crate) lift: f32,
    /// Sideways offset.
    pub(crate) shift: f32,
    /// Size factor (the click pop).
    pub(crate) scale: f32,
    /// Width and height factors, anchored at the bottom (squash, stretch, breathing).
    pub(crate) stretch: Vec2,
    /// Rotation in radians around the bottom centre (lean, sway, wiggle).
    pub(crate) tilt: f32,
}

/// Pointer contact with the mascot: the hover wiggle and the click reaction.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Touch {
    /// When the pointer last came onto the mascot.
    pub(crate) hover_from: Option<f64>,
    /// When the mascot was last clicked.
    pub(crate) click_from: Option<f64>,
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

    /// True while the wiggle or the click reaction still runs, so the caller asks for the next frame.
    pub(crate) fn moving(&self, now: f64) -> bool {
        running(self.hover_from, now, WIGGLE_SECS) || running(self.click_from, now, CLICK_SECS)
    }
}

fn running(from: Option<f64>, now: f64, secs: f64) -> bool {
    from.is_some_and(|t| (0.0..secs).contains(&(now - t)))
}

/// A repeatable number in 0..1 for goof window `n`, so the hops look random but tests stay exact.
fn noise(n: f64) -> f64 {
    ((n * 12.9898).sin() * 43_758.545_3).rem_euclid(1.0)
}

/// The idle pose with its life motion. `bounce_from`: when the last reply arrived.
pub(crate) fn pose(now: f64, bounce_from: Option<f64>) -> Pose {
    let beat = now / IDLE_FRAME_SECS;
    let hit = beat.floor();
    let phase = beat - hit; // 0 at a stick hit, 1 just before the next one
    let since_hit = phase * IDLE_FRAME_SECS;
    let frame = if hit.rem_euclid(2.0) == 0.0 { Frame::Idle1 } else { Frame::Idle2 };
    let side = if frame == Frame::Idle1 { -1.0 } else { 1.0 };

    // Bob up between hits, land on each hit.
    let mut lift = 3.0 * (PI * phase).sin();
    // Squash on the hit, then a quick springy rebound.
    let spring = (-since_hit * 14.0).exp() * (since_hit * 38.0).cos();
    // Slow breathing.
    let breath = (TAU * now / 2.8).sin();
    let mut stretch_y = 1.0 - 0.08 * spring + 0.012 * breath;
    let stretch_x = 1.0 + 0.06 * spring - 0.008 * breath;
    // Lean toward the hitting stick (continuous across hits), plus a slow sway.
    let mut tilt = 0.045 * side * (PI * phase).cos() + 0.02 * (TAU * now / 3.7).sin();
    let shift = 1.5 * (TAU * now / 5.3).sin();

    // Goofy double hop at a random moment in each window.
    let window = (now / GOOF_EVERY).floor();
    let goof_at = window * GOOF_EVERY + 1.0 + noise(window) * (GOOF_EVERY - GOOF_SECS - 1.5);
    let g = (now - goof_at) / GOOF_SECS;
    if (0.0..1.0).contains(&g) {
        lift += 7.0 * (TAU * g).sin().abs() * (1.0 - 0.4 * g);
        tilt += 0.16 * (2.0 * TAU * g).sin() * (1.0 - g);
        stretch_y += 0.05 * (TAU * g).sin().abs();
    }

    // Reply bounce.
    if let Some(t) = bounce_from.map(|t| now - t).filter(|t| (0.0..BOUNCE_SECS).contains(t)) {
        lift += (t * TAU * 2.0).sin().abs() * 6.0 * (1.0 - t / BOUNCE_SECS);
    }

    Pose { frame, lift: lift as f32, shift: shift as f32, scale: 1.0, stretch: vec2(stretch_x as f32, stretch_y as f32), tilt: tilt as f32 }
}

impl Pose {
    /// Adds the hover wiggle (a fading side-to-side tilt) and the click reaction (click frame + pop).
    pub(crate) fn touched(mut self, now: f64, touch: &Touch) -> Pose {
        if let Some(t) = touch.hover_from.map(|t| now - t).filter(|t| (0.0..WIGGLE_SECS).contains(t)) {
            self.tilt += ((t * TAU * 3.0).sin() * 0.14 * (1.0 - t / WIGGLE_SECS)) as f32;
        }
        if let Some(p) = touch.click_from.map(|t| (now - t) / CLICK_SECS).filter(|p| (0.0..1.0).contains(p)) {
            self.frame = Frame::Click;
            self.scale = 1.0 + CLICK_POP * (1.0 - p as f32).powi(2);
        }
        self
    }
}

/// When the mascot needs the next frame: every frame while it bounces, else at 30 frames per second.
pub(crate) fn next_repaint(now: f64, bounce_from: Option<f64>) -> Duration {
    if running(bounce_from, now, BOUNCE_SECS) {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(FRAME_SECS)
}

const IDLE_1: &[u8] = include_bytes!("../../assets/test_helper/mascot-idle-1.png");
const IDLE_2: &[u8] = include_bytes!("../../assets/test_helper/mascot-idle-2.png");
const CLICK: &[u8] = include_bytes!("../../assets/test_helper/mascot-click.png");

/// The texture for `frame`, made once per egui context and kept in its memory.
fn texture(ctx: &egui::Context, frame: Frame) -> Option<egui::TextureHandle> {
    let (name, bytes) = match frame {
        Frame::Idle1 => ("dawsu-test-helper-mascot-idle-1", IDLE_1),
        Frame::Idle2 => ("dawsu-test-helper-mascot-idle-2", IDLE_2),
        Frame::Click => ("dawsu-test-helper-mascot-click", CLICK),
    };
    let id = egui::Id::unique(name);
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(handle);
    }
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let picture = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let handle = ctx.load_texture(name, picture, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    Some(handle)
}

/// Paints the mascot into `rect`, standing on its bottom edge.
pub(crate) fn paint(painter: &egui::Painter, rect: egui::Rect, _palette: &Palette, pose: Pose) {
    let Some(texture) = texture(painter.ctx(), pose.frame) else { return };
    let k = rect.height() / SIZE.y;
    let feet = rect.center_bottom() + vec2(pose.shift * k, -pose.lift * k);
    let size = rect.size() * pose.scale * pose.stretch;
    let drawn = egui::Rect::from_min_max(pos2(feet.x - size.x / 2.0, feet.y - size.y), pos2(feet.x + size.x / 2.0, feet.y));
    let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(drawn, uv, Color32::WHITE);
    if pose.tilt != 0.0 {
        mesh.rotate(egui::emath::Rot2::from_angle(pose.tilt), feet);
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `pose` sampled every 1/240 s from `from` to `to`.
    fn samples(from: f64, to: f64) -> impl Iterator<Item = (f64, Pose)> {
        let steps = ((to - from) * 240.0) as usize;
        (0..=steps).map(move |i| {
            let now = from + i as f64 / 240.0;
            (now, pose(now, None))
        })
    }

    #[test]
    fn idle_frames_swap_every_half_second() {
        assert_eq!(pose(0.1, None).frame, Frame::Idle1);
        assert_eq!(pose(0.6, None).frame, Frame::Idle2);
        assert_eq!(pose(1.1, None).frame, Frame::Idle1);
        assert_eq!(pose(0.1, None), pose(0.1, None), "the motion is repeatable");
    }

    #[test]
    fn each_stick_hit_squashes_then_springs_back() {
        let on_hit = pose(2.5, None).stretch.y;
        let rebound = pose(2.58, None).stretch.y;
        assert!(on_hit < 0.94, "squashed on the hit: {on_hit}");
        assert!(rebound > on_hit + 0.06, "springs back: {rebound}");
        assert!(pose(2.5, None).lift.abs() < 0.01, "lands on the hit");
        assert!(pose(2.75, None).lift > 2.5, "bobs up between hits");
    }

    #[test]
    fn the_motion_stays_small_and_never_jumps() {
        let mut last: Option<Pose> = None;
        for (now, p) in samples(0.0, 60.0) {
            assert!((-0.01..20.0).contains(&p.lift), "lift at {now}: {}", p.lift);
            assert!(p.tilt.abs() < 0.3, "tilt at {now}: {}", p.tilt);
            assert!((0.85..1.15).contains(&p.stretch.x) && (0.85..1.15).contains(&p.stretch.y), "stretch at {now}: {:?}", p.stretch);
            if let Some(prev) = last {
                assert!((p.lift - prev.lift).abs() < 1.0, "lift jumps at {now}");
                assert!((p.tilt - prev.tilt).abs() < 0.03, "tilt jumps at {now}");
                assert!((p.shift - prev.shift).abs() < 0.1, "shift jumps at {now}");
            }
            last = Some(p);
        }
    }

    #[test]
    fn a_goofy_hop_happens_in_every_window() {
        for window in 0..8 {
            let from = f64::from(window) * GOOF_EVERY;
            let highest = samples(from, from + GOOF_EVERY).map(|(_, p)| p.lift).fold(0.0_f32, f32::max);
            assert!(highest > 5.0, "window {window} has a hop: {highest}");
        }
    }

    #[test]
    fn it_redraws_at_30_fps_and_every_frame_during_a_reply_bounce() {
        assert_eq!(next_repaint(10.2, Some(10.0)), Duration::ZERO);
        assert!((next_repaint(11.01, Some(10.0)).as_secs_f64() - FRAME_SECS).abs() < 1e-9);
        assert!((next_repaint(100.0, None).as_secs_f64() - FRAME_SECS).abs() < 1e-9);
    }

    #[test]
    fn a_reply_bounces_the_mascot_for_one_second_then_it_stops() {
        assert!(pose(10.1, Some(10.0)).lift > pose(10.1, None).lift + 1.0);
        assert_eq!(pose(11.01, Some(10.0)), pose(11.01, None));
    }

    #[test]
    fn hovering_starts_one_short_wiggle_then_it_rests() {
        let mut touch = Touch::default();
        touch.hover(5.0, true);
        assert!(touch.moving(5.1));
        assert!(pose(5.05, None).touched(5.05, &touch).tilt != pose(5.05, None).tilt, "it tilts while wiggling");
        touch.hover(5.2, true);
        assert_eq!(touch.hover_from, Some(5.0), "staying on the mascot does not restart the wiggle");
        assert!(!touch.moving(5.7), "the wiggle ends after 0.6 s");
        assert_eq!(pose(5.7, None).touched(5.7, &touch), pose(5.7, None));
        touch.hover(6.0, false);
        touch.hover(6.5, true);
        assert_eq!(touch.hover_from, Some(6.5), "coming back starts a new wiggle");
    }

    #[test]
    fn a_click_shows_both_sticks_with_a_pop_then_idles_again() {
        let touch = Touch { click_from: Some(2.0), ..Touch::default() };
        let p = pose(2.0, None).touched(2.0, &touch);
        assert_eq!(p.frame, Frame::Click);
        assert!((p.scale - 1.08).abs() < 1e-6, "full pop at the click");
        assert!(pose(2.3, None).touched(2.3, &touch).scale < 1.01, "the pop eases back");
        assert!(touch.moving(2.3));
        assert!(!touch.moving(2.36));
        assert_eq!(pose(2.36, None).touched(2.36, &touch), pose(2.36, None));
    }

    #[test]
    fn all_three_frames_decode() {
        for bytes in [IDLE_1, IDLE_2, CLICK] {
            let picture = image::load_from_memory(bytes).expect("frame decodes");
            assert_eq!((picture.width(), picture.height()), (432, 346));
        }
    }
}
