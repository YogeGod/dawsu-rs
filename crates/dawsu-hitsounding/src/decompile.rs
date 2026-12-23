//! Decompile (hitsound domain Responsibilities 7 and 8): the rules' one answer grouped into lanes,
//! hits and moments. Blocking, with a cancel check and a progress report (ADR 0035).

use crate::lazer::control_points::ControlPoints;
use crate::lazer::samples::LegacySample;
use crate::model::{Hitsounds, Lane, LaneSource, Moment, ObjectId, Place, SliderBody, TickOwner};
use crate::rules::{self, Answer, Kind, ObjectAnswer, PartKind, Plays, Sample};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, SongTime, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, BTreeSet};

/// The outcome of decompile.
#[derive(Debug, Clone, PartialEq)]
pub enum Decompiled {
    Done(Hitsounds),
    /// A taiko, catch or mania difficulty, as the rules answer it.
    UnsupportedMode {
        mode: i32,
    },
    /// The cancel check asked to stop; nothing is kept.
    Cancelled,
}

/// Decompiles `file`, given the names of the files in its folder (`dawsu_osu_format::list_folder`).
/// `cancel` is looked at between hit objects; `progress` gets (objects done, objects in total).
pub fn decompile(file: &OsuFile, folder_files: &[String], cancel: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Decompiled {
    if cancel() {
        return Decompiled::Cancelled;
    }
    // `rules::answer` runs without an internal cancel hook, so cancellation is checked before it
    // starts and again while grouping the returned objects.
    let objects = match rules::answer(file, folder_files) {
        Answer::Objects(objects) => objects,
        Answer::UnsupportedMode { mode } => return Decompiled::UnsupportedMode { mode },
    };

    let mut lanes: BTreeMap<SampleIdentity, LaneSource> = BTreeMap::new();
    for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] {
        for sound in [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap] {
            lanes.insert(SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }, LaneSource::Skin);
        }
    }
    // Sample files: every .wav, .mp3 and .ogg file, sub-folders included, except the song
    // (hitsound domain Responsibility 8), resolving duplicates by osu!lazer R12 (.wav > .mp3 > .ogg).
    let song = file.general("AudioFilename").map(|s| s.replace('\\', "/").to_lowercase());
    let mut folder_ranked: BTreeMap<SampleIdentity, (usize, String)> = BTreeMap::new();
    for name in folder_files {
        let lower = name.to_lowercase();
        let rank = if lower.ends_with(".wav") {
            Some(0)
        } else if lower.ends_with(".mp3") {
            Some(1)
        } else if lower.ends_with(".ogg") {
            Some(2)
        } else {
            None
        };
        if let Some(rank) = rank
            && Some(&lower) != song.as_ref()
        {
            let identity = rules::read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.clone()));
            folder_ranked
                .entry(identity)
                .and_modify(|entry| {
                    if rank < entry.0 {
                        *entry = (rank, name.clone());
                    }
                })
                .or_insert_with(|| (rank, name.clone()));
        }
    }
    for (identity, (_, name)) in folder_ranked {
        lanes.insert(identity, LaneSource::File(name));
    }

    let mut moments = Vec::new();
    let mut bodies = Vec::new();
    let object_xs = objects.iter().map(|o| (ObjectId(o.line), [o.x, o.slider.as_ref().map_or(o.x, |s| s.end_x)])).collect();
    let points = ControlPoints::from_file(file);
    let restores = std::cell::LazyCell::new(|| crate::tick_render::body_restores(file, &points));
    // Compile preserves mapper lines after the node lookup, including SV/kiai lines
    // whose samples were redundant until the edit. ControlPoints drops those duplicates.
    let offset = crate::lazer::control_points::offset_for(file.format_version());
    let mut times: Vec<_> = file.timing_points().into_iter().map(|p| p.time() + offset).collect();
    times.sort_unstable_by(f64::total_cmp);
    let through = |time: f64| times.partition_point(|&t| t <= time);
    const EPS: f64 = 1e-6; // Match compile_green's next timing point boundary.
    let total = objects.len();
    for (done, o) in objects.iter().enumerate() {
        if cancel() {
            return Decompiled::Cancelled;
        }
        let id = ObjectId(o.line);
        match o.kind {
            Kind::Circle => push_moment(&mut lanes, &mut moments, o.start_time, Place::Circle(id), &o.samples),
            Kind::Spinner => push_moment(&mut lanes, &mut moments, o.end_time.unwrap_or(o.start_time), Place::SpinnerEnd(id), &o.samples),
            Kind::Slider => {
                let Some(s) = &o.slider else { continue };
                let mut node = 0;
                let mut ticks = Vec::new();
                let mut tick_samples = Vec::new();
                let mut inherited = o.sample_point.as_ref();
                let mut span_start = through(o.lookup_time + EPS);
                let mut tail = o.end_time.unwrap_or(o.start_time);
                for p in &s.parts {
                    match p.kind {
                        PartKind::Head => push_moment(&mut lanes, &mut moments, p.time, Place::SliderNode { object: id, node: 0 }, &p.samples),
                        PartKind::Repeat => {
                            node += 1;
                            inherited = points.sample_point_at(s.node_lookup_times[node]);
                            span_start = through(s.node_lookup_times[node] + EPS);
                            push_moment(&mut lanes, &mut moments, p.time, Place::SliderNode { object: id, node }, &p.samples);
                        }
                        PartKind::Tick => {
                            if let Some(t) = p.samples.first() {
                                lanes.insert(identity(t), source(&t.plays));
                                ticks.push(SongTime::from_ms(p.time));
                                // A mapper's line owns its volume, even when equal to the start.
                                // A custom tick's +5 ms restore resumes the previous owner.
                                let current = points.sample_point_at(p.time.round());
                                let owner = if current != inherited || through(p.time.round()) > span_start {
                                    TickOwner::Timing(t.lazer.volume)
                                } else if node == 0 {
                                    TickOwner::Body(t.lazer.volume)
                                } else {
                                    TickOwner::Repeat { node, volume: t.lazer.volume }
                                };
                                tick_samples.push((identity(t), owner));
                                // The render can match its inherited sample and disappear from ControlPoints.
                                if let Some(&line) = times.get(span_start)
                                    && (line - p.time).abs() <= 1.0
                                    && let Some(&(prior, after)) = restores.get(&line.to_bits())
                                    // Resume only across the render and its restore, with no mapper lines.
                                    && through(after) == span_start + 2
                                    && inherited.is_some_and(|p| p.time == prior)
                                {
                                    inherited = points.sample_point_at(after);
                                    span_start += 2;
                                }
                            }
                        }
                        PartKind::Tail => tail = p.time,
                    }
                }
                push_moment(&mut lanes, &mut moments, tail, Place::SliderNode { object: id, node: s.repeat_count + 1 }, &s.tail_samples);

                let slide = s.sliding_samples.iter().find(|x| x.lazer.name == "sliderslide");
                let whistle = s.sliding_samples.iter().any(|x| x.lazer.name == "sliderwhistle");
                for x in &s.sliding_samples {
                    lanes.insert(identity(x), source(&x.plays));
                }
                let tick_sample = s.parts.iter().find(|p| p.kind == PartKind::Tick).and_then(|p| p.samples.first());
                if let Some(slide) = slide {
                    let slide_id = identity(slide);
                    let tick = tick_sample.map(identity).unwrap_or_else(|| crate::model::with_sound(&slide_id, Sound::Slider(SliderSound::Tick)));
                    let set = match &slide_id {
                        SampleIdentity::Standard { set, .. } => Some(*set),
                        SampleIdentity::File(_) => None,
                    };
                    let volume = slide.lazer.volume;
                    // Lanes that sound without a hit of their own. The folder is searched once for each.
                    let mut ensure_lane = |sample: &LegacySample| {
                        lanes.entry(lane_of(sample)).or_insert_with(|| source(&rules::resolve_one(sample, folder_files).plays));
                    };
                    if !ticks.is_empty() {
                        ensure_lane(&slide.lazer.renamed("slidertick"));
                    }
                    let slide_numbers = slide_numbers(&points, o, &slide.lazer);
                    for (_, sample) in &slide_numbers {
                        ensure_lane(sample);
                    }
                    let slide_numbers = slide_numbers.into_iter().filter_map(|(at, sample)| Some((at, index_of(&lane_of(&sample))?))).collect();
                    let whistle_lane = identity(&s.whistle_sample);
                    let whistle_set = match &whistle_lane {
                        SampleIdentity::Standard { set, .. } if !s.whistle_sample.lazer.editor_auto_bank => Some(*set),
                        _ => None,
                    };
                    bodies.push(SliderBody {
                        object: id,
                        start: SongTime::from_ms(o.start_time),
                        end: SongTime::from_ms(o.end_time.unwrap_or(o.start_time)),
                        volume,
                        own_line: false,
                        slide: slide_id,
                        decompiled_whistle: (whistle_set, whistle_lane.clone()),
                        whistle_lane,
                        whistle_set,
                        whistle,
                        slide_numbers,
                        ticks,
                        tick_samples,
                        tick,
                        decompiled: (set, volume, whistle),
                    });
                }
            }
        }
        progress(done + 1, total);
    }
    // Moments in time order, ties in object order (the rules' order).
    moments.sort_by(|a, b| a.time.ms().total_cmp(&b.time.ms()));
    let lanes = lanes.into_iter().map(|(identity, source)| Lane { identity, source }).collect();
    Decompiled::Done(Hitsounds {
        lanes,
        moments,
        bodies,
        folder_files: folder_files.to_vec(),
        lane_slots: BTreeMap::new(),
        hidden_lanes: BTreeSet::new(),
        placements: Vec::new(),
        lane_colors: BTreeMap::new(),
        object_xs: std::sync::Arc::new(object_xs),
    })
}

/// A slide that plays for less than this cannot be told from the one around it.
const SHORTEST_SLIDE_MS: f64 = 10.0;

/// The slide with each new number that a line inside the slider gives it, and when.
fn slide_numbers(points: &ControlPoints, o: &ObjectAnswer, slide: &LegacySample) -> Vec<(SongTime, LegacySample)> {
    let end = o.end_time.unwrap_or(o.start_time);
    let number = LegacySample::custom_sample_bank;
    let mut changes: Vec<(f64, LegacySample)> = Vec::new();
    for point in points.sample[points.sample.partition_point(|p| p.time <= o.lookup_time)..].iter().take_while(|p| p.time < end) {
        if point.custom_sample_bank != changes.last().map_or(number(slide), |(_, last)| number(last)) {
            changes.push((point.time, slide.at_tick(point)));
        }
    }
    let mut kept: Vec<(SongTime, LegacySample)> = Vec::new();
    for (i, (at, sample)) in changes.iter().enumerate() {
        // The line that dawsu! writes for one tick is over before the slide is heard.
        let holds = changes.get(i + 1).map_or(end, |(next, _)| *next) - at;
        if holds >= SHORTEST_SLIDE_MS && number(sample) != kept.last().map_or(number(slide), |(_, last)| number(last)) {
            kept.push((SongTime::from_ms(*at), sample.clone()));
        }
    }
    kept
}

fn index_of(lane: &SampleIdentity) -> Option<CustomIndex> {
    match lane {
        SampleIdentity::Standard { index, .. } => Some(*index),
        SampleIdentity::File(_) => None,
    }
}

fn push_moment(lanes: &mut BTreeMap<SampleIdentity, LaneSource>, moments: &mut Vec<Moment>, time: f64, place: Place, samples: &[Sample]) {
    let hits: BTreeSet<SampleIdentity> = samples
        .iter()
        .map(|s| {
            let identity = identity(s);
            lanes.insert(identity.clone(), source(&s.plays));
            identity
        })
        .collect();
    // All samples at one node share the object's bank volume in lazer (invariant 2).
    let volume = samples.first().map_or(100, |s| s.lazer.volume);
    moments.push(Moment::decoded(SongTime::from_ms(time), place, volume, hits));
}

fn source(plays: &Plays) -> LaneSource {
    match plays {
        Plays::BeatmapFile(name) => LaneSource::File(name.clone()),
        Plays::Skin { .. } => LaneSource::Skin,
    }
}

/// The lane a sample sounds on.
pub(crate) fn identity(s: &Sample) -> SampleIdentity {
    lane_of(&s.lazer)
}

pub(crate) fn lane_of(l: &crate::lazer::samples::LegacySample) -> SampleIdentity {
    if let Some(f) = &l.filename {
        // A named sample selects an exact file, even when its stem is a standard slot.
        return SampleIdentity::File(f.clone());
    }
    let sound = match l.name.as_str() {
        "hitwhistle" => Sound::Hit(Hitsound::Whistle),
        "hitfinish" => Sound::Hit(Hitsound::Finish),
        "hitclap" => Sound::Hit(Hitsound::Clap),
        "sliderslide" => Sound::Slider(SliderSound::Slide),
        "sliderwhistle" => Sound::Slider(SliderSound::Whistle),
        "slidertick" => Sound::Slider(SliderSound::Tick),
        _ => Sound::Hit(Hitsound::Normal),
    };
    let set = match l.bank.as_str() {
        "soft" => SampleSet::Soft,
        "drum" => SampleSet::Drum,
        // An out-of-range sample set keeps its numeric bank name from lazer, which does not map to
        // Soft or Drum, so its hits fall back to the Normal lanes in the model.
        _ => SampleSet::Normal,
    };
    SampleIdentity::Standard { set, sound, index: CustomIndex::new(l.custom_sample_bank().max(0) as u32) }
}
