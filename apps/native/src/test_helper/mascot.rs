//! The helper's mascot: the owner's drum (owner design 2026-12-11, `dawsu-mascot.zip`). Every
//! helper state has its own face (owner decision 2026-12-11, six cutouts). At rest the drawn arms
//! alternate strikes. The pointer on it rolls its eyes up (tongue out), it holds a magnifier
//! while Claude answers, cries while a bug records, is angry while "Point at it" waits, and shows
//! two short reactions over the state's face, happy tears when a bug is saved and a grin when a
//! "What to test" step passes ([`Reaction`]).
//! On top of the face, small code motion keeps it alive and a bit goofy (owner request 2026-12-11,
//! "Konosuba-like, tiny movements in between"): it bobs to the stick beat, squashes on each hit and
//! springs back, breathes, leans toward the hitting stick, sways slowly, and every few seconds does
//! a random little double hop. Every state moves in its own way ([`Mood`]): a slow beat with a
//! tilting head while thinking, fast drumming while a bug records, tiptoes toward the pointer while
//! "Point at it" waits. Hovering perks it up after a wiggle, a click makes it jump, dragging swings
//! it, a reply bounces it, and a reaction hops, squashes and settles.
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
    /// This reaction's face.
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
mod tests {
    use super::*;

    const MOODS: [Mood; 5] = [Mood::Idle, Mood::Thinking, Mood::Recording, Mood::Picking { toward: 1.0 }, Mood::Picking { toward: -1.0 }];
    const REACTIONS: [Reaction; 2] = [Reaction::BugSaved, Reaction::StepPassed];
    const FACES: [Face; 9] =
        [Face::Idle1, Face::Idle2, Face::Hover, Face::Thinking, Face::Recording, Face::Picking, Face::BugSaved, Face::StepPassed, Face::Click];

    /// `pose_in` sampled every 1/240 s from `from` to `to`.
    fn samples_in(from: f64, to: f64, mood: Mood) -> impl Iterator<Item = (f64, Pose)> {
        let steps = ((to - from) * 240.0) as usize;
        (0..=steps).map(move |i| {
            let now = from + i as f64 / 240.0;
            (now, pose_in(now, None, mood))
        })
    }

    fn samples(from: f64, to: f64) -> impl Iterator<Item = (f64, Pose)> {
        samples_in(from, to, Mood::Idle)
    }

    #[test]
    fn active_drum_moves_at_sixty_hz_without_snapping_at_the_beat() {
        assert!(next_repaint(1.0, None) <= Duration::from_secs_f64(1.0 / 60.0));
        for mood in MOODS {
            let hit = mood.beat_secs();
            let before = pose_in(hit - 0.0001, None, mood);
            let after = pose_in(hit, None, mood);
            assert!((before.stretch - after.stretch).length() < 0.005, "{mood:?} snaps at impact");
        }
    }

    #[test]
    fn each_mood_shows_its_own_face_all_the_time() {
        let expected = [Face::Thinking, Face::Recording, Face::Picking, Face::Picking];
        for (mood, face) in MOODS.into_iter().skip(1).zip(expected) {
            assert!(samples_in(0.0, 10.0, mood).all(|(now, p)| p.face == face && mood.face(now) == face), "{mood:?} keeps its face between beats");
        }
        assert!(samples(0.0, 10.0).all(|(_, p)| matches!(p.face, Face::Idle1 | Face::Idle2)), "idle shows only the two idle frames");
        assert_eq!(Reaction::BugSaved.face(), Face::BugSaved);
        assert_eq!(Reaction::StepPassed.face(), Face::StepPassed);
    }

    #[test]
    fn idle_frames_swap_every_half_second() {
        assert_eq!(pose(0.1, None).face, Face::Idle1);
        assert_eq!(pose(0.6, None).face, Face::Idle2);
        assert_eq!(pose(1.1, None).face, Face::Idle1);
        assert_eq!(hit_side(0.1, Mood::Idle), -1.0);
        assert_eq!(hit_side(0.6, Mood::Idle), 1.0);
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
    fn the_motion_stays_small_and_never_jumps_in_any_mood() {
        for mood in MOODS {
            let mut last: Option<Pose> = None;
            for (now, p) in samples_in(0.0, 60.0, mood) {
                assert!((-0.01..20.0).contains(&p.lift), "{mood:?} lift at {now}: {}", p.lift);
                assert!(p.tilt.abs() < 0.3, "{mood:?} tilt at {now}: {}", p.tilt);
                assert!((0.85..1.15).contains(&p.stretch.x) && (0.85..1.15).contains(&p.stretch.y), "{mood:?} stretch at {now}: {:?}", p.stretch);
                if let Some(prev) = last {
                    assert!((p.lift - prev.lift).abs() < 1.0, "{mood:?} lift jumps at {now}");
                    assert!((p.tilt - prev.tilt).abs() < 0.03, "{mood:?} tilt jumps at {now}");
                    assert!((p.shift - prev.shift).abs() < 0.1, "{mood:?} shift jumps at {now}");
                }
                last = Some(p);
            }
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
    fn thinking_beats_slowly_and_tilts_its_head_without_goofing() {
        assert_eq!(hit_side(0.1, Mood::Thinking), -1.0);
        assert_eq!(hit_side(0.6, Mood::Thinking), -1.0, "still the first hit at 0.6 s");
        assert_eq!(hit_side(1.0, Mood::Thinking), 1.0);
        let tilts: Vec<f32> = samples_in(0.0, 1.8, Mood::Thinking).map(|(_, p)| p.tilt).collect();
        let (low, high) = tilts.iter().fold((f32::MAX, f32::MIN), |(l, h), t| (l.min(*t), h.max(*t)));
        assert!(high - low > 0.15, "the head tilts side to side: {low}..{high}");
        let highest = samples_in(0.0, 7.0 * GOOF_EVERY, Mood::Thinking).map(|(_, p)| p.lift).fold(0.0_f32, f32::max);
        assert!(highest < 2.0, "no goofy hops while thinking: {highest}");
    }

    #[test]
    fn the_squash_follows_each_moods_own_beat() {
        // (mood, a stick hit of this mood, the most it may stand there, a time that is a hit only at the idle beat)
        for (mood, hit, squashed, off) in [(Mood::Thinking, 1.8, 0.97, 0.5), (Mood::Recording, 0.75, 0.92, 0.6)] {
            let on_hit = pose_in(hit, None, mood).stretch.y;
            let between = pose_in(off, None, mood).stretch.y;
            assert!(on_hit < squashed, "{mood:?} squashes on its hit at {hit}: {on_hit}");
            assert!(between > 0.975, "{mood:?} does not squash at {off}: {between}");
        }
    }

    #[test]
    fn thinking_dots_hop_in_turn() {
        let highest = |i| (0..216).map(|s| dot_hop(f64::from(s) / 240.0, i)).fold(0.0_f32, f32::max);
        for i in 0..3 {
            assert!(highest(i) > 3.5, "dot {i} hops");
        }
        assert!(dot_hop(0.1, 0) > dot_hop(0.1, 2), "the first dot leads");
    }

    #[test]
    fn recording_drums_fast_and_stays_focused() {
        assert_eq!(hit_side(0.1, Mood::Recording), -1.0);
        assert_eq!(hit_side(0.3, Mood::Recording), 1.0, "a hit every 0.25 s");
        let highest = samples_in(0.0, 7.0 * GOOF_EVERY, Mood::Recording).map(|(_, p)| p.lift).fold(0.0_f32, f32::max);
        assert!(highest < 2.0, "no goofy hops while recording: {highest}");
    }

    #[test]
    fn picking_stands_on_tiptoes_and_leans_toward_the_pointer() {
        let now = 3.3;
        let right = pose_in(now, None, Mood::Picking { toward: 1.0 });
        let left = pose_in(now, None, Mood::Picking { toward: -1.0 });
        let middle = pose_in(now, None, Mood::Picking { toward: 0.0 });
        assert!(right.tilt > middle.tilt + 0.1 && left.tilt < middle.tilt - 0.1, "leans toward the pointer");
        assert!(middle.lift > pose(now, None).lift + 2.0, "on tiptoes");
        assert_eq!(pose_in(now, None, Mood::Picking { toward: 9.0 }), right, "the lean has a limit");
    }

    #[test]
    fn it_redraws_at_60_fps_and_every_frame_during_a_reply_bounce() {
        assert_eq!(next_repaint(10.2, Some(10.0)), Duration::ZERO);
        assert!((next_repaint(11.01, Some(10.0)).as_secs_f64() - FRAME_SECS).abs() < 1e-9);
        assert!((next_repaint(100.0, None).as_secs_f64() - FRAME_SECS).abs() < 1e-9);
    }

    #[test]
    fn a_reply_bounces_the_mascot_for_one_second_then_it_stops() {
        assert!(pose(10.1, Some(10.0)).lift > pose(10.1, None).lift + 1.0);
        assert!(pose(10.1, Some(10.0)).stretch.y > pose(10.1, None).stretch.y, "stretches on the way up");
        assert_eq!(pose(11.01, Some(10.0)), pose(11.01, None));
    }

    #[test]
    fn hovering_wiggles_then_perks_up_until_the_pointer_leaves() {
        let mut touch = Touch::default();
        touch.hover(5.0, true);
        assert!(touch.moving(5.1));
        assert!(pose(5.05, None).touched(5.05, &touch).tilt != pose(5.05, None).tilt, "it tilts while wiggling");
        touch.hover(5.2, true);
        assert_eq!(touch.hover_from, Some(5.0), "staying on the mascot does not restart the wiggle");
        assert!(!touch.moving(5.7), "the wiggle ends after 0.6 s");
        let held = pose(5.7, None).touched(5.7, &touch);
        assert_eq!(held.tilt, pose(5.7, None).tilt, "no wiggle after 0.6 s");
        assert!((held.lift - pose(5.7, None).lift - 2.0).abs() < 1e-4, "stands taller while hovered");
        for mood in MOODS {
            assert_eq!(pose_in(5.7, None, mood).touched(5.7, &touch).face, Face::Hover, "the hover face over {mood:?}");
        }
        let saved = Some(React { kind: Reaction::BugSaved, from: 5.5 });
        assert_eq!(pose(5.7, None).reacted(5.7, saved).touched(5.7, &touch).face, Face::BugSaved, "a reaction keeps its face under the pointer");
        touch.hover(6.0, false);
        assert_eq!(pose(6.0, None).touched(6.0, &touch), pose(6.0, None), "rests once the pointer leaves");
        touch.hover(6.5, true);
        assert_eq!(touch.hover_from, Some(6.5), "coming back starts a new wiggle");
    }

    #[test]
    fn a_click_shows_both_sticks_with_a_pop_and_a_jump_then_idles_again() {
        let touch = Touch { click_from: Some(2.0), ..Touch::default() };
        let p = pose(2.0, None).touched(2.0, &touch);
        assert_eq!(p.face, Face::Click);
        assert!((p.scale - 1.08).abs() < 1e-6, "full pop at the click");
        assert!(pose(2.175, None).touched(2.175, &touch).lift > pose(2.175, None).lift + 8.0, "jumps");
        assert!(pose(2.3, None).touched(2.3, &touch).scale < 1.01, "the pop eases back");
        assert!(touch.moving(2.3));
        assert!(!touch.moving(2.36));
        assert_eq!(pose(2.36, None).touched(2.36, &touch), pose(2.36, None));
        let reacting = Some(React { kind: Reaction::BugSaved, from: 1.5 });
        assert_eq!(pose(2.0, None).reacted(2.0, reacting).touched(2.0, &touch).face, Face::Click, "a click shows over a reaction");
    }

    #[test]
    fn dragging_swings_it_within_limits() {
        let base = pose(4.0, None);
        assert!((base.dangled(0.2).tilt - base.tilt - 0.2).abs() < 1e-6);
        assert!((base.dangled(5.0).tilt - base.tilt - MAX_SWING).abs() < 1e-6, "the swing has a limit");
        assert!(base.dangled(-0.3).stretch.y > base.stretch.y, "stretches as it swings");
        assert_eq!(base.dangled(0.0), base);
    }

    #[test]
    fn a_saved_bug_makes_it_cheer_then_it_stops() {
        let saved = Some(React { kind: Reaction::BugSaved, from: 20.0 });
        let cheer = pose(20.3, None).reacted(20.3, saved);
        assert_eq!(cheer.face, Face::BugSaved, "happy tears");
        assert!(cheer.lift > pose(20.3, None).lift + 8.0, "a big hop");
        assert_eq!(pose(21.6, None).reacted(21.6, saved), pose(21.6, None), "stops after 1.6 s");
        assert_eq!(pose(21.3, None).reacted(21.3, None), pose(21.3, None));
    }

    #[test]
    fn each_reaction_shows_its_face_over_every_mood_then_the_mood_face_returns() {
        for kind in REACTIONS {
            let started = React { kind, from: 30.0 };
            assert!(started.running(30.0) && started.running(31.59) && !started.running(31.6));
            let react = Some(started);
            for mood in MOODS {
                for now in [30.0, 30.1, 30.4, 31.0, 31.59] {
                    assert_eq!(pose_in(now, None, mood).reacted(now, react).face, kind.face(), "{kind:?} over {mood:?} at {now}");
                }
                for now in [29.99, 30.0 + REACT_SECS, 32.0, 40.0] {
                    assert_eq!(pose_in(now, None, mood).reacted(now, react), pose_in(now, None, mood), "{kind:?} over {mood:?} is over at {now}");
                }
            }
        }
    }

    #[test]
    fn a_reaction_crouches_hops_and_settles_without_jumps() {
        let steps = (REACT_SECS * 240.0) as usize;
        let motion: Vec<(f64, f64, f64)> = (0..=steps).map(|i| react_motion(i as f64 / 240.0)).collect();
        let near_zero = |m: (f64, f64, f64)| m.0.abs() < 0.05 && m.1.abs() < 0.005 && m.2.abs() < 0.005;
        assert!(near_zero(motion[0]) && near_zero(react_motion(REACT_SECS)), "starts and ends at rest");
        assert!(react_motion(REACT_CROUCH / 2.0).1 > 0.08, "crouches first");
        assert!(react_motion(REACT_CROUCH + REACT_HOP / 2.0).0 > 10.0, "then hops");
        assert!(react_motion(REACT_CROUCH + REACT_HOP + 0.06).1 > 0.05, "lands with a squash");
        for (i, pair) in motion.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            assert!((a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 0.02 && (a.2 - b.2).abs() < 0.03, "jumps at step {i}: {a:?} -> {b:?}");
            assert!((-0.01..15.0).contains(&b.0) && b.1.abs() < 0.12 && b.2.abs() < 0.15, "stays small at step {i}: {b:?}");
        }
    }

    #[test]
    fn every_face_is_fitted_into_the_same_box_on_its_bottom_centre() {
        let rect = egui::Rect::from_min_size(pos2(10.0, 20.0), SIZE);
        for face in FACES {
            let picture = image::load_from_memory(picture(face).1).expect("face decodes");
            let fitted = fit(rect, vec2(picture.width() as f32, picture.height() as f32));
            assert!(rect.expand(1e-3).contains_rect(fitted), "{face:?} stays in the box: {fitted:?}");
            assert!((fitted.center_bottom() - rect.center_bottom()).length() < 1e-3, "{face:?} stands on the bottom centre");
            assert!((fitted.width() - SIZE.x).abs() < 1e-3 || (fitted.height() - SIZE.y).abs() < 1e-3, "{face:?} fills one side");
            let shape = fitted.width() / fitted.height();
            assert!((shape - picture.width() as f32 / picture.height() as f32).abs() < 1e-3, "{face:?} keeps its shape");
        }
        let small = egui::Rect::from_min_size(pos2(0.0, 0.0), SMALL);
        assert!((fit(small, vec2(512.0, 345.0)).width() - SMALL.x).abs() < 1e-3, "the small face fits the same way");
    }

    #[test]
    fn all_faces_decode() {
        for face in FACES {
            let picture = image::load_from_memory(picture(face).1).expect("face decodes");
            let size = (picture.width(), picture.height());
            if matches!(face, Face::Idle1 | Face::Idle2 | Face::Click) {
                assert_eq!(size, (432, 346), "{face:?}");
            } else {
                assert!(size.0 == 512 && (300..=480).contains(&size.1), "{face:?} is a 512 px wide cutout: {size:?}");
            }
        }
    }

    /// Optional motion proof at 2x, using the same painter and egui clock as the live mascot.
    #[test]
    #[cfg(feature = "test-helper")]
    fn render_mascot_motion() {
        let Some(path) = std::env::var_os("DAWSU_DRUM_GIF") else { return };
        let _guard = crate::smoke_tests::warp_snapshot_guard();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(168., 142.)).with_pixels_per_point(2.).with_step_dt(1. / 30.).build_ui(|ui| {
            let rect = ui.ctx().content_rect();
            let now = ui.input(|i| i.time);
            let p = ui.painter();
            p.rect_filled(rect, 0., Color32::from_rgb(255, 227, 238));
            let spot = egui::Rect::from_center_size(rect.center() + vec2(0., 6.), SIZE);
            paint(p, spot, &crate::theme::palette(), pose(now, None));
        });
        h.run_steps(3);
        let mut bytes = Vec::new();
        {
            let mut gif = image::codecs::gif::GifEncoder::new_with_speed(&mut bytes, 10);
            gif.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
            for frame in 0..90 {
                h.step();
                let delay = image::Delay::from_numer_denom_ms(if frame % 3 == 2 { 40 } else { 30 }, 1);
                gif.encode_frame(image::Frame::from_parts(h.render().unwrap(), 0, 0, delay)).unwrap();
            }
        }
        dawsu_foundation::safe_write::create(std::path::Path::new(&path), &bytes).unwrap();
    }

    /// Renders the faces (idle frame 1, hover, the moods, the reactions) as the app draws them into
    /// the PNG `DAWSU_MASCOT_STRIP` names. Without that variable it does nothing, so a normal test
    /// run does no GPU work. Named `render_` so nextest keeps it in the serialized `gpu` group.
    #[test]
    fn render_mascot_faces_strip() {
        let Some(path) = std::env::var_os("DAWSU_MASCOT_STRIP") else { return };
        let _guard = crate::smoke_tests::warp_snapshot_guard();
        let faces = [Face::Idle1, Face::Hover, Face::Thinking, Face::Recording, Face::Picking, Face::BugSaved, Face::StepPassed];
        let gap = 16.0;
        let size = vec2(faces.len() as f32 * (SIZE.x + gap) + gap, SIZE.y + 2.0 * gap);
        let mut harness = egui_kittest::Harness::builder().with_size(size).build_ui(move |ui| {
            let palette = crate::theme::palette();
            // The app's own canvas behind the faces, so light fringes on the cutouts would show.
            ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, palette.canvas);
            let top = ui.max_rect().min;
            for (i, face) in faces.into_iter().enumerate() {
                let rect = egui::Rect::from_min_size(top + vec2(gap + i as f32 * (SIZE.x + gap), gap), SIZE);
                let rest = Pose { face, lift: 0.0, shift: 0.0, scale: 1.0, stretch: vec2(1.0, 1.0), tilt: 0.0 };
                paint(ui.painter(), rect, &palette, rest);
            }
        });
        harness.run_steps(3);
        let img = harness.render().expect("wgpu render");
        img.save(&path).expect("save the strip");
        eprintln!("saved {} {}x{}", std::path::Path::new(&path).display(), img.width(), img.height());
    }
}
