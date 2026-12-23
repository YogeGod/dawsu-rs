//! What falls in an osu!catch difficulty: every fruit, droplet and banana with the time and the
//! place it lands.
//! Follows osu!lazer (ppy/osu) at 131fe72a15581049401a588a13684938d4d0e0c7; copyright (c) ppy Pty Ltd
//! <contact@ppy.sh>, MIT Licence (ADR 0027, THIRD-PARTY-NOTICES.md):
//!   osu.Game.Rulesets.Catch/Objects/JuiceStream.cs (CreateNestedHitObjects)
//!   osu.Game.Rulesets.Catch/Objects/BananaShower.cs (createBananas)
//!   osu.Game.Rulesets.Catch/Beatmaps/CatchBeatmapProcessor.cs (ApplyPositionOffsets, without Hard Rock)
//!   osu.Game/Rulesets/Objects/SliderEventGenerator.cs (the legacy last tick)

use std::collections::HashMap;

use super::{LATEST_VERSION, OBJECT_RADIUS, geometry, position, scale_and_preempt};
use crate::lazer::legacy_random::LegacyRandom;
use crate::lazer::slider_path::SliderGeometry;
use crate::rules::{self, Answer, ObjectAnswer, PartKind, SliderAnswer};
use dawsu_osu_format::number::parse_int;
use dawsu_osu_format::{LineId, ObjectKind, OsuFile};

/// `CatchPlayfield.WIDTH`.
const WIDTH: f32 = 512.0;
/// `CatchBeatmapProcessor.RNG_SEED`.
const RNG_SEED: i32 = 1337;
/// `SliderEventGenerator.TAIL_LENIENCY`.
const TAIL_LENIENCY: f64 = -36.0;
/// Streams and showers of hours would make millions of drops: no more are added to a difficulty
/// that has this many objects. More than two hours of drops without a gap.
const MOST: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatchKind {
    Fruit,
    Droplet,
    TinyDroplet,
    Banana,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatchObject {
    /// The hit object it belongs to.
    pub line: LineId,
    pub kind: CatchKind,
    /// When it lands.
    pub time: f64,
    /// `EffectiveX`, 0 to 512.
    pub x: f32,
    /// Whether the map plays a hitsound when it lands. Tiny droplets have none, and a banana
    /// shower plays its own at its end.
    pub sounds: bool,
}

/// What falls in one osu!catch difficulty, in time order.
#[derive(Debug, Clone, PartialEq)]
pub struct CatchField {
    /// A fruit's radius, in playfield pixels.
    pub radius: f32,
    /// How long an object falls over the playfield's height.
    pub preempt: f64,
    pub objects: Vec<CatchObject>,
}

/// The falling objects of `file`, or `None` when it is not an osu!catch difficulty.
pub fn catch_field(file: &OsuFile) -> Option<CatchField> {
    if file.general("Mode").and_then(|m| parse_int(&m).ok()) != Some(2) {
        return None;
    }
    let Answer::Objects(answers) = rules::answer(file, &[]) else { return None };
    let version = file.format_version().unwrap_or(LATEST_VERSION);
    let hit_objects = file.hit_objects();
    let raw: HashMap<LineId, &dawsu_osu_format::HitObject> = hit_objects.iter().map(|o| (o.line(), o)).collect();
    let (scale, preempt) = scale_and_preempt(file);
    let mut rng = LegacyRandom::new(RNG_SEED);
    let mut objects = Vec::new();
    for answer in &answers {
        let Some(o) = raw.get(&answer.line) else { continue };
        let at = position(o, version);
        match (o.kind(), &answer.slider) {
            (ObjectKind::Circle, _) => {
                objects.push(CatchObject { line: answer.line, kind: CatchKind::Fruit, time: answer.start_time, x: at.x, sounds: true });
            }
            (ObjectKind::Slider(fields), Some(slider)) => {
                if let Some(path) = geometry(fields, at, version) {
                    juice_stream(answer, slider, &path, at.x, &mut rng, &mut objects);
                }
            }
            (ObjectKind::Slider(_), None) => {}
            (ObjectKind::Spinner { .. } | ObjectKind::Hold { .. }, _) => banana_shower(answer, &mut rng, &mut objects),
        }
    }
    objects.sort_by(|a, b| a.time.total_cmp(&b.time));
    Some(CatchField { radius: OBJECT_RADIUS * scale, preempt, objects })
}

/// Fruits at the slider's head, repeats and end, droplets at its ticks, and tiny droplets between.
fn juice_stream(answer: &ObjectAnswer, slider: &SliderAnswer, path: &SliderGeometry, x: f32, rng: &mut LegacyRandom, objects: &mut Vec<CatchObject>) {
    let (start, duration) = (answer.start_time, slider.span_duration);
    let spans = slider.repeat_count + 1;
    let along = |span: usize, time: f64| {
        let progress = if duration > 0.0 { (time - start - span as f64 * duration) / duration } else { 0.0 };
        if span % 2 == 1 { 1.0 - progress } else { progress }
    };
    // Each part with how far along the path it is; `None` is the legacy last tick.
    let mut events: Vec<(Option<PartKind>, f64, f64)> = Vec::with_capacity(slider.parts.len() + 1);
    let mut span = 0;
    for part in &slider.parts {
        let progress = match part.kind {
            PartKind::Head => 0.0,
            PartKind::Tick => along(span, part.time),
            PartKind::Repeat => {
                span += 1;
                (span % 2) as f64
            }
            PartKind::Tail => {
                let total = spans as f64 * duration;
                let last_tick = (start + total / 2.0).max(start + total + TAIL_LENIENCY);
                events.push((None, last_tick, along(spans - 1, last_tick)));
                (spans % 2) as f64
            }
        };
        events.push((Some(part.kind), part.time, progress));
    }

    let already = objects.len();
    let place = |progress: f64| x + path.position_at(progress).x;
    let mut add = |kind, time, x: f32, sounds| objects.push(CatchObject { line: answer.line, kind, time, x: x.clamp(0.0, WIDTH), sounds });
    let mut made = already;
    let mut last: Option<(f64, f64)> = None;
    for (kind, time, progress) in events {
        if let Some((from, from_progress)) = last {
            let since = time.trunc() - from.trunc();
            if since > 80.0 && since.is_finite() {
                let mut between = since;
                while between > 100.0 {
                    between /= 2.0;
                }
                let mut t = between;
                while t < since && made < MOST {
                    let x = place(from_progress + t / since * (progress - from_progress));
                    let offset = (rng.next_between(-20, 20) as f32).max(-x).min(WIDTH - x);
                    add(CatchKind::TinyDroplet, from + t, x + offset, false);
                    made += 1;
                    t += between;
                }
            }
        }
        last = Some((time, progress));
        match kind {
            Some(PartKind::Tick) => {
                // osu!stable took a random droplet rotation here.
                rng.next_int();
                add(CatchKind::Droplet, time, place(progress), true);
            }
            Some(PartKind::Head | PartKind::Repeat | PartKind::Tail) => add(CatchKind::Fruit, time, place(progress), true),
            None => {}
        }
    }
}

/// Bananas at random places from the spinner's start to its end.
fn banana_shower(answer: &ObjectAnswer, rng: &mut LegacyRandom, objects: &mut Vec<CatchObject>) {
    let end = answer.end_time.unwrap_or(answer.start_time);
    let mut spacing = (end - answer.start_time) as f32;
    if !spacing.is_finite() || spacing <= 0.0 {
        return;
    }
    while spacing > 100.0 {
        spacing /= 2.0;
    }
    let first = objects.len();
    let mut time = answer.start_time.trunc() as f32;
    while time <= end.trunc() as f32 && objects.len() < MOST {
        let x = (rng.next_double() * f64::from(WIDTH)) as f32;
        // osu!stable took a random banana, rotation and colour here.
        for _ in 0..3 {
            rng.next_int();
        }
        objects.push(CatchObject { line: answer.line, kind: CatchKind::Banana, time: f64::from(time), x, sounds: false });
        time += spacing;
    }
    if let Some(last) = objects[first..].last_mut() {
        last.sounds = true;
    }
}
