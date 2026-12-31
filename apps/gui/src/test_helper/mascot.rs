//! The helper's mascot, a drum. Every helper state has its own face and its own way of moving
//! ([`Mood`]); a [`Reaction`] shows over it for a moment. Hovering, clicking, dragging and a reply
//! move it too.
//! It moves on every frame the app draws anyway (mouse, playback) and asks for 60 frames per second
//! of its own only while the owner is active, the helper is open or Claude is thinking; an idle app
//! stays idle. Pictures load with the `image` crate the app already uses (no `egui_extras`), once
//! per face.

use crate::theme::Palette;
use eframe::egui::{self, Color32, Vec2, pos2, vec2};
use std::f64::consts::{PI, TAU};
use std::time::Duration;

mod drum;

/// On-screen box in points. Every face is fitted into it, standing on its bottom centre.
pub(crate) const SIZE: Vec2 = vec2(120.0, 96.0);
/// The small face in the collapsed recording bar.
#[cfg(any(test, feature = "test-helper"))]
pub(crate) const SMALL: Vec2 = vec2(44.0, 35.2);
/// How long the mascot bounces after a reply.
pub(crate) const BOUNCE_SECS: f64 = 1.0;
/// How long a reaction (bug saved, step passed) shows its face and moves.
pub(crate) const REACT_SECS: f64 = 1.6;
/// Time between two stick hits at rest.
const IDLE_FRAME_SECS: f64 = 0.5;
/// How long the click reaction stays on screen.
const CLICK_SECS: f64 = 0.35;
/// How much the mascot grows when clicked (8 %, easing back).
const CLICK_POP: f32 = 0.08;
/// How high the click jump goes, in points.
const CLICK_JUMP: f64 = 9.0;
/// How long the wiggle runs after the pointer comes onto the mascot.
const WIGGLE_SECS: f64 = 0.6;
/// How long the mascot takes to perk up (stand taller) while the pointer stays on it.
const PERK_SECS: f64 = 0.2;
/// One random goofy double hop happens once in every window of this many seconds.
const GOOF_EVERY: f64 = 7.0;
/// How long the goofy double hop lasts.
const GOOF_SECS: f64 = 0.7;
/// A reaction first crouches for this long, then hops for [`REACT_HOP`], then settles.
const REACT_CROUCH: f64 = 0.15;
const REACT_HOP: f64 = 0.5;
/// The most the mascot swings while dragged, in radians.
pub(crate) const MAX_SWING: f32 = 0.3;
/// Redraw rate while the mascot asks for its own frames.
const FRAME_SECS: f64 = 1.0 / 60.0;
/// How long after the owner's last input (mouse, keys) the mascot keeps asking for its own frames.
pub(crate) const AWAKE_SECS: f64 = 1.0;
/// osu! pink, for the thinking dots and the speech bubble's border.
pub(crate) const PINK: Color32 = Color32::from_rgb(255, 102, 170);

/// Which picture the mascot shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Face {
    /// The two idle frames: they swap on every stick hit.
    Idle1,
    Idle2,
    /// Eyes rolled up, tongue out: the pointer is on the mascot.
    Hover,
    /// The magnifier.
    Thinking,
    /// Crying.
    Recording,
    /// Angry, slamming a stick.
    Picking,
    /// Happy tears.
    BugSaved,
    /// A grin.
    StepPassed,
    /// Both sticks up (the click reaction).
    Click,
}

/// What the helper is doing; each state has its own face and moves the mascot in its own way.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
// Keep the full set of mascot states for animation and line tests.
#[cfg_attr(not(feature = "test-helper"), allow(dead_code))]
pub(crate) enum Mood {
    #[default]
    Idle,
    /// A message went to Claude and no reply came yet: a slow beat, the head tilts side to side
    /// ("hmm"), and three pink dots bounce above it.
    Thinking,
    /// A bug recording runs: fast, focused drumming, no goofing around.
    Recording,
    /// "Point at it" waits for a click: on tiptoes, leaning toward the pointer
    /// (`toward`: -1 far left .. 1 far right).
    Picking { toward: f32 },
}

impl Mood {
    /// Time between two stick hits in this mood.
    fn beat_secs(self) -> f64 {
        match self {
            Mood::Thinking => 0.9,
            Mood::Recording => 0.25,
            Mood::Idle | Mood::Picking { .. } => IDLE_FRAME_SECS,
        }
    }

    /// This mood's face at `now` (idle swaps its two frames on every stick hit).
    pub(crate) fn face(self, now: f64) -> Face {
        match self {
            Mood::Idle if hit_side(now, self) < 0.0 => Face::Idle1,
            Mood::Idle => Face::Idle2,
            Mood::Thinking => Face::Thinking,
            Mood::Recording => Face::Recording,
            Mood::Picking { .. } => Face::Picking,
        }
    }
}

/// A short reaction that shows its own face over the mood for [`REACT_SECS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Keep the full set of mascot states for animation and line tests.
#[cfg_attr(not(feature = "test-helper"), allow(dead_code))]
pub(crate) enum Reaction {
    /// A bug folder was saved.
    BugSaved,
    /// A "What to test" step got its pass mark.
    StepPassed,
}

impl Reaction {
    pub(crate) fn face(self) -> Face {
        match self {
            Reaction::BugSaved => Face::BugSaved,
            Reaction::StepPassed => Face::StepPassed,
        }
    }
}

/// A reaction and when it started (egui time).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct React {
    pub(crate) kind: Reaction,
    pub(crate) from: f64,
}

impl React {
    /// True while the reaction still shows.
    pub(crate) fn running(&self, now: f64) -> bool {
        running(Some(self.from), now, REACT_SECS)
    }
}

/// How the mascot looks at time `now` (egui input time, seconds). Distances are in points at full
/// size; `paint` scales them down for the small face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    pub(crate) face: Face,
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

    /// True while the wiggle, the perk-up or the click reaction still runs, so the caller asks for
    /// the next frame.
    pub(crate) fn moving(&self, now: f64) -> bool {
        running(self.hover_from, now, WIGGLE_SECS) || running(self.click_from, now, CLICK_SECS)
    }
}

pub(crate) fn running(from: Option<f64>, now: f64, secs: f64) -> bool {
    from.is_some_and(|t| (0.0..secs).contains(&(now - t)))
}

/// A repeatable number in 0..1 for goof window `n`, so the hops look random but tests stay exact.
fn noise(n: f64) -> f64 {
    ((n * 12.9898).sin() * 43_758.545_3).rem_euclid(1.0)
}

/// Which stick hits at `now` in `mood`: -1 left, 1 right. It swaps on every beat.
fn hit_side(now: f64, mood: Mood) -> f64 {
    if (now / mood.beat_secs()).floor().rem_euclid(2.0) == 0.0 { -1.0 } else { 1.0 }
}

/// The idle pose with its life motion. `bounce_from`: when the last reply arrived.
#[cfg(test)]
fn pose(now: f64, bounce_from: Option<f64>) -> Pose {
    pose_in(now, bounce_from, Mood::Idle)
}

/// The pose with its life motion in `mood`. `bounce_from`: when the last reply arrived.
pub(crate) fn pose_in(now: f64, bounce_from: Option<f64>, mood: Mood) -> Pose {
    let beat_secs = mood.beat_secs();
    let beat = now / beat_secs;
    let phase = beat - beat.floor(); // 0 at a stick hit, 1 just before the next one
    let since_hit = phase * beat_secs;
    let side = hit_side(now, mood);
    let (bob, squash) = match mood {
        Mood::Recording => (1.5, 0.11),
        Mood::Thinking => (1.5, 0.05),
        Mood::Idle | Mood::Picking { .. } => (3.0, 0.08),
    };

    // Bob up between hits, land on each hit.
    let mut lift = bob * (PI * phase).sin();
    // Squash on the hit, then a quick springy rebound.
    // Ease down into the next hit so the shell never jumps from full height to flat.
    let windup = (1.0 - (beat_secs - since_hit) / 0.075).clamp(0.0, 1.0);
    let press = windup * windup * (3.0 - 2.0 * windup);
    let spring = press + (1.0 - press) * (-since_hit * 14.0).exp() * (since_hit * 38.0).cos();
    // Slow breathing.
    let breath = (TAU * now / 2.8).sin();
    let mut stretch_y = 1.0 - squash * spring + 0.012 * breath;
    let stretch_x = 1.0 + 0.75 * squash * spring - 0.008 * breath;
    // Lean toward the hitting stick (continuous across hits), plus a slow sway.
    let mut tilt = 0.045 * side * (PI * phase).cos() + 0.02 * (TAU * now / 3.7).sin();
    let mut shift = 1.5 * (TAU * now / 5.3).sin();

    match mood {
        Mood::Idle => {
            // Goofy double hop at a random moment in each window.
            let window = (now / GOOF_EVERY).floor();
            let goof_at = window * GOOF_EVERY + 1.0 + noise(window) * (GOOF_EVERY - GOOF_SECS - 1.5);
            let g = (now - goof_at) / GOOF_SECS;
            if (0.0..1.0).contains(&g) {
                lift += 7.0 * (TAU * g).sin().abs() * (1.0 - 0.4 * g);
                tilt += 0.16 * (2.0 * TAU * g).sin() * (1.0 - g);
                stretch_y += 0.05 * (TAU * g).sin().abs();
            }
        }
        Mood::Thinking => {
            // "Hmm": the head tilts slowly from side to side and the body drifts with it.
            tilt += 0.09 * (TAU * now / 1.8).sin();
            shift += 2.0 * (TAU * now / 3.6).sin();
        }
        Mood::Recording => tilt *= 0.5,
        Mood::Picking { toward } => {
            lift += 2.5;
            stretch_y += 0.03;
            tilt += 0.14 * f64::from(toward.clamp(-1.0, 1.0));
        }
    }

    // Reply bounce, stretched a little on the way up.
    if let Some(t) = bounce_from.map(|t| now - t).filter(|t| (0.0..BOUNCE_SECS).contains(t)) {
        let up = (t * TAU * 2.0).sin().abs() * (1.0 - t / BOUNCE_SECS);
        lift += up * 6.0;
        stretch_y += up * 0.06;
    }

    Pose { face: mood.face(now), lift: lift as f32, shift: shift as f32, scale: 1.0, stretch: vec2(stretch_x as f32, stretch_y as f32), tilt: tilt as f32 }
}

/// A reaction's extra motion `t` seconds after it started: (lift, squash, tilt). A positive squash
/// makes the mascot shorter and wider. It crouches, hops, lands with a springy squash and rocks
/// once, then settles; every part starts and ends at 0, so nothing jumps.
fn react_motion(t: f64) -> (f64, f64, f64) {
    if t < REACT_CROUCH {
        // Crouch down and spring up again, ready to jump.
        (0.0, 0.1 * (PI * t / REACT_CROUCH).sin(), 0.0)
    } else if t < REACT_CROUCH + REACT_HOP {
        // The hop, stretched tall in the air.
        let phase = (t - REACT_CROUCH) / REACT_HOP;
        let up = 4.0 * phase * (1.0 - phase);
        (14.0 * up, -0.08 * up, 0.1 * up * (TAU * phase).sin())
    } else {
        // Land with a springy squash and rock once, fading out by the end.
        let s = t - REACT_CROUCH - REACT_HOP;
        let settle = REACT_SECS - REACT_CROUCH - REACT_HOP;
        let squash = 0.09 * (-s * 5.0).exp() * (s * 20.0).sin();
        let rock = 0.1 * (TAU * s / 0.5).sin() * (1.0 - s / settle).max(0.0);
        (0.0, squash, rock)
    }
}

impl Pose {
    /// Adds the hover reaction (the hover face over the mood's face, a fading wiggle, then it
    /// stands a little taller while the pointer stays) and the click reaction (click frame, a pop
    /// and a small jump). A running reaction keeps its face under the pointer.
    pub(crate) fn touched(mut self, now: f64, touch: &Touch) -> Pose {
        if let Some(t) = touch.hover_from.map(|t| now - t).filter(|t| *t >= 0.0) {
            if t < WIGGLE_SECS {
                self.tilt += ((t * TAU * 3.0).sin() * 0.14 * (1.0 - t / WIGGLE_SECS)) as f32;
            }
            if touch.hovered {
                if !matches!(self.face, Face::BugSaved | Face::StepPassed) {
                    self.face = Face::Hover;
                }
                let perk = (t / PERK_SECS).min(1.0) as f32;
                self.lift += 2.0 * perk;
                self.stretch.y += 0.03 * perk;
            }
        }
        if let Some(p) = touch.click_from.map(|t| (now - t) / CLICK_SECS).filter(|p| (0.0..1.0).contains(p)) {
            self.face = Face::Click;
            self.scale = 1.0 + CLICK_POP * (1.0 - p as f32).powi(2);
            self.lift += (CLICK_JUMP * (PI * p).sin()) as f32;
        }
        self
    }

    /// Adds the swing while the owner drags the mascot: `lean` in radians (the panel eases it
    /// toward the drag speed and back to 0 after the drop). It stretches a little as it swings.
    pub(crate) fn dangled(mut self, lean: f32) -> Pose {
        let lean = lean.clamp(-MAX_SWING, MAX_SWING);
        self.tilt += lean;
        self.stretch.y += 0.05 * lean.abs() / MAX_SWING;
        self
    }

    /// Adds a running reaction (bug saved, step passed): its face for the whole time, over the
    /// mood's face, and a crouch, a hop and a springy settle on top of the mood's motion.
    pub(crate) fn reacted(mut self, now: f64, react: Option<React>) -> Pose {
        let Some(react) = react.filter(|r| r.running(now)) else { return self };
        let (lift, squash, tilt) = react_motion(now - react.from);
        self.face = react.kind.face();
        self.lift += lift as f32;
        self.stretch.x += (0.75 * squash) as f32;
        self.stretch.y -= squash as f32;
        self.tilt += tilt as f32;
        self
    }
}

/// When the mascot needs the next frame: every frame while it bounces, else at 60 frames per second.
pub(crate) fn next_repaint(now: f64, bounce_from: Option<f64>) -> Duration {
    if running(bounce_from, now, BOUNCE_SECS) {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(FRAME_SECS)
}

/// The texture name and the PNG for `face`.
fn picture(face: Face) -> (&'static str, &'static [u8]) {
    match face {
        Face::Idle1 => ("dawsu-test-helper-mascot-idle-1", include_bytes!("../../assets/test_helper/mascot-idle-1.png")),
        Face::Idle2 => ("dawsu-test-helper-mascot-idle-2", include_bytes!("../../assets/test_helper/mascot-idle-2.png")),
        Face::Hover => ("dawsu-test-helper-mascot-hover", include_bytes!("../../assets/test_helper/face-1-idle.png")),
        Face::Thinking => ("dawsu-test-helper-mascot-thinking", include_bytes!("../../assets/test_helper/face-2-thinking.png")),
        Face::Recording => ("dawsu-test-helper-mascot-recording", include_bytes!("../../assets/test_helper/face-3-recording.png")),
        Face::Picking => ("dawsu-test-helper-mascot-picking", include_bytes!("../../assets/test_helper/face-4-picking.png")),
        Face::BugSaved => ("dawsu-test-helper-mascot-bug-saved", include_bytes!("../../assets/test_helper/face-5-bug-saved.png")),
        Face::StepPassed => ("dawsu-test-helper-mascot-step-passed", include_bytes!("../../assets/test_helper/face-6-step-passed.png")),
        Face::Click => ("dawsu-test-helper-mascot-click", include_bytes!("../../assets/test_helper/mascot-click.png")),
    }
}

/// The texture for `face`, made once per egui context and kept in its memory.
fn texture(ctx: &egui::Context, face: Face) -> Option<egui::TextureHandle> {
    let (name, bytes) = picture(face);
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

/// Where a picture of `size` pixels goes in `rect`: as large as fits, keeping its shape, standing
/// on the bottom centre. The faces differ in height; none grows past the box.
fn fit(rect: egui::Rect, size: Vec2) -> egui::Rect {
    let k = (rect.width() / size.x).min(rect.height() / size.y);
    let (w, h) = (size.x * k, size.y * k);
    let feet = rect.center_bottom();
    egui::Rect::from_min_max(pos2(feet.x - w / 2.0, feet.y - h), pos2(feet.x + w / 2.0, feet.y))
}

/// Paints the mascot into `rect`, standing on its bottom edge.
pub(crate) fn paint(painter: &egui::Painter, rect: egui::Rect, _palette: &Palette, pose: Pose) {
    if matches!(pose.face, Face::Idle1 | Face::Idle2) {
        drum::idle(painter, rect, pose, painter.ctx().input(|i| i.time));
        return;
    }
    let Some(texture) = texture(painter.ctx(), pose.face) else { return };
    let k = rect.height() / SIZE.y;
    let fitted = fit(rect, texture.size_vec2());
    let feet = fitted.center_bottom() + vec2(pose.shift * k, -pose.lift * k);
    let size = fitted.size() * pose.scale * pose.stretch;
    let drawn = egui::Rect::from_min_max(pos2(feet.x - size.x / 2.0, feet.y - size.y), pos2(feet.x + size.x / 2.0, feet.y));
    let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(drawn, uv, Color32::WHITE);
    if pose.tilt != 0.0 {
        mesh.rotate(egui::emath::Rot2::from_angle(pose.tilt), feet);
    }
    painter.add(mesh);
}

/// How high (points, full size) thinking dot `i` (0..3) rides at `now`: each hops in turn.
fn dot_hop(now: f64, i: usize) -> f32 {
    (4.0 * ((TAU * now / 0.9) - i as f64 * 0.7).sin().max(0.0)) as f32
}

/// Paints the three pink thinking dots just above the mascot's top-right corner.
pub(crate) fn paint_thinking(painter: &egui::Painter, rect: egui::Rect, now: f64) {
    let k = rect.height() / SIZE.y;
    let painter = painter.clone().with_clip_rect(painter.ctx().content_rect());
    for i in 0..3 {
        let at = rect.right_top() + vec2((-30.0 + 10.0 * i as f32) * k, (-4.0 - dot_hop(now, i)) * k);
        painter.circle_filled(at, 3.5 * k, PINK);
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/test_helper/mascot.rs"]
mod tests;
