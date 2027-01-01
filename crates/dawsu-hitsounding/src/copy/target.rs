use super::matching::{Matches, match_moments};
use super::mute::mute_ends;
use super::own_changes::Merged;
use super::silence::Under;
use super::*;
use crate::compile::mix_problem;
use crate::lazer::control_points::{CONTROL_POINT_LENIENCY, offset_for};
use crate::model::ObjectId;
use crate::rules::played_volume;
use std::collections::HashMap;

/// Plans one target; `None` when cancelled.
pub(super) fn plan_target(
    ctx: &CopyContext<'_>,
    target: &OsuFile,
    is_silent: &mut dyn FnMut(&str) -> bool,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Option<TargetOutcome> {
    let CopyContext { source, source_file, folder_files, options, index } = *ctx;
    let mut to = match decompile(target, folder_files, cancel, progress) {
        Decompiled::Done(h) => h,
        Decompiled::UnsupportedMode { mode } => return Some(TargetOutcome::UnsupportedMode { mode }),
        Decompiled::Cancelled => return None,
    };
    range::hold_ticks(options.range, &mut to);
    let (source_offset, target_offset) = (offset_for(source_file.format_version()), offset_for(target.format_version()));
    let (source_cp, target_cp) = (ControlPoints::from_file(source_file), ControlPoints::from_file(target));

    // Source moments in time order (moments added to the model come last in it).
    let mut from: Vec<&Moment> = source.moments().iter().filter(|m| range::holds(options.range, m.time().ms())).collect();
    // A deleted or moved hit leaves an empty moment behind, until the map is opened again.
    from.retain(|m| m.place() != Place::NoObject || m.hits().next().is_some());
    if options.range.is_some() && from.iter().all(|m| m.hits().next().is_none()) {
        return Some(TargetOutcome::Refused("the open difficulty has no hits in this section".into()));
    }
    from.sort_by(|a, b| a.time().ms().total_cmp(&b.time().ms()));
    let source_times: Vec<f64> = from.iter().map(|m| file_time(m, source_offset)).collect();
    let before: Vec<Moment> = to.moments().to_vec();
    let target_times: Vec<f64> = before.iter().map(|m| file_time(m, target_offset)).collect();

    let inside = range::of(options.range, &before);
    // Without copying hitsounds nothing is matched, and no source moment counts as dropped.
    let matches = if options.copy_hitsounds {
        match_moments(&source_times, &target_times[inside.clone()], options.leniency, options.collision_policy).moved(inside.start)
    } else {
        Matches::default()
    };
    let mut moments = matching::reports(&matches, &from, &before);
    let Matches { retained: matched, displaced, dropped, .. } = matches;
    let matched_count = matched.values().chain(displaced.values()).map(Vec::len).sum();
    let collisions = displaced
        .into_iter()
        .map(|(target, sources)| CopyCollision {
            target_time: before[target].time(),
            target_place: before[target].place(),
            winning_source_time: from[matched[&target][0]].time(),
            displaced_source_times: sources.into_iter().map(|index| from[index].time()).collect(),
        })
        .collect();
    let mut own = own_changes::Own::new(options, index, target);
    let mut problems = Vec::new();
    let mut changed = 0;
    let mut changed_moments: HashSet<usize> = HashSet::new();
    let mut kept_from_silent = 0;
    let mut merged = 0;
    let mut under = Under::new(options, &from, folder_files, is_silent);

    // What Overwrite everything gives a hit no source moment lands on.
    let plain = |i: usize| {
        let source_state = state_at(&source_cp, target_times[i] + source_offset + CONTROL_POINT_LENIENCY);
        let target_state = state_at(&target_cp, target_times[i] + target_offset + CONTROL_POINT_LENIENCY);
        let state = if options.copy_sample_sets { source_state } else { target_state };
        (hitnormal(state.set, state.index), source_state.volume)
    };
    // The ends that would be muted if the mapper had changed nothing. One with a sound of the mapper is
    // not empty, so it is never muted.
    let mutes = options.slider_end_mute.enabled || options.mute_slider_ends;
    let mut muted_ends = HashMap::new();
    if mutes && !own.is_empty() {
        let mut trial = to.clone();
        for (i, _) in before.iter().enumerate().filter(|(i, m)| !matched.contains_key(i) && own.keeps_hit(m.place())) {
            let (lane, volume) = plain(i);
            set_moment(&mut trial, MomentId(i), &[lane], volume);
        }
        let taken = matched.keys().copied().collect();
        let ends = mute_ends(&mut trial, target, &target_cp, target_offset, &taken, options, &mut 0, &mut HashSet::new()).1;
        for i in ends.into_iter().filter(|&i| !own.plays_own_sound(&before[i])) {
            let end = trial.moment(MomentId(i));
            muted_ends.insert(i, end.hits().map(|lane| (lane.clone(), end.volume())).collect::<Vec<_>>());
        }
    }

    for (i, m) in before.iter().enumerate().take(inside.end).skip(inside.start) {
        if cancel() {
            return None;
        }
        let time = target_times[i];
        // osu! reads a hit's sample state 5 ms after it (rules.rs), so both states are read there:
        // a hit just before a green line plays that line.
        let target_state = state_at(&target_cp, time + target_offset + CONTROL_POINT_LENIENCY);
        let source_state = state_at(&source_cp, time + source_offset + CONTROL_POINT_LENIENCY);
        if !options.copy_hitsounds && own.stays(m.place()) {
            continue;
        }
        let current: Vec<SampleIdentity> = m.hits().cloned().collect();
        let preserve_volume = options.copy_volumes && options.always_preserve_5_volume && m.volume() == MINIMUM_PLAYED_VOLUME;
        let mut overrides = None;
        let landing = matched.get(&i).map_or(&[][..], Vec::as_slice);
        let line = (target_state.set, target_state.index);
        let (lanes, volume) = match matched.get(&i) {
            found if (found.is_some() || options.mode == CopyMode::OverwriteEverything) && own.has_hit(m.place(), found.is_some()) => {
                let muted = muted_ends.get(&i);
                let planned = match (found, muted, options.fallback_sound) {
                    (Some(found), ..) => own_changes::layers(found.iter().map(|&s| from[s]), options, line),
                    (None, Some(muted), _) => muted.clone(),
                    (None, None, Some(fallback)) => fallback.lanes().into_iter().map(|lane| (lane, fallback.clamped_volume())).collect(),
                    (None, None, None) => vec![plain(i)],
                };
                match own.merge(m, &planned, (!options.copy_volumes || preserve_volume) && muted.is_none()) {
                    Merged::Stays => continue,
                    Merged::Mix(layers) => {
                        under.note(m.place(), landing, line, layers.iter().map(|(lane, _)| lane));
                        problems.push(SaveProblem { time: m.time(), place: m.place(), kind: mix_problem(&layers) });
                        continue;
                    }
                    Merged::Plays(mut lanes, volume) => {
                        under.complete(m.place(), landing, line, &mut lanes);
                        (lanes, volume)
                    }
                }
            }
            Some(sources) if sources.len() > 1 => {
                // Multiple source moments (simultaneous or merged within the leniency window) land on this target moment.
                let same_time = sources.iter().all(|&s| source_times[s] == source_times[sources[0]]);
                let mut layers: Vec<(SampleIdentity, i32)> = sources
                    .iter()
                    .flat_map(|&s| {
                        let moment = from[s];
                        let own: Vec<SampleIdentity> = moment.hits().cloned().collect();
                        let mapped = if options.copy_sample_sets { own } else { retarget(&own, target_state.set, target_state.index) };
                        moment.hits().cloned().zip(mapped).map(move |(orig, lane)| {
                            let gain = if options.copy_volumes && !preserve_volume { moment.hit_volume(&orig) } else { m.volume() };
                            (lane, played_volume(gain))
                        })
                    })
                    .collect();
                if !layers.is_empty() && layers.iter().all(|(lane, _)| under.is_unwanted(lane)) {
                    kept_from_silent += 1;
                    continue;
                }
                if !same_time {
                    merged += 1;
                    // Merging nearby moments (Merge/Union) collapses identical (lane, volume) entries
                    // so two ordinary circles (each carrying a hitnormal) form a plain union instead
                    // of doubling the hitnormal into a sample mix.
                    let mut seen: HashSet<(SampleIdentity, i32)> = HashSet::new();
                    layers.retain(|entry| seen.insert(entry.clone()));
                }
                let volumes: BTreeSet<i32> = layers.iter().map(|l| l.1).collect();
                let lanes: BTreeSet<SampleIdentity> = layers.iter().map(|l| l.0.clone()).collect();
                if volumes.len() > 1 || lanes.len() < layers.len() {
                    if !options.copy_sample_sets {
                        return Some(TargetOutcome::Refused(
                            "turn on copying sample sets and indexes to combine multiple source sounds on one target moment".into(),
                        ));
                    }
                    // Repeated lanes and incompatible gains need a sample mix.
                    under.note(m.place(), landing, line, layers.iter().map(|(lane, _)| lane));
                    problems.push(SaveProblem { time: m.time(), place: m.place(), kind: mix_problem(&layers) });
                    continue;
                }
                let volume = if options.copy_volumes && !preserve_volume { layers.first().map_or(m.volume(), |(_, volume)| *volume) } else { m.volume() };
                let mut lanes_vec = lanes.into_iter().collect::<Vec<_>>();
                under.complete(m.place(), landing, line, &mut lanes_vec);
                (lanes_vec, volume)
            }
            Some(sources) => {
                let s = from[sources[0]];
                let own: Vec<SampleIdentity> = s.hits().cloned().collect();
                let mut lanes = if options.copy_sample_sets { own } else { retarget(&own, target_state.set, target_state.index) };
                let prev_len = lanes.len();
                under.complete(m.place(), landing, line, &mut lanes);
                let inserted_normal = lanes.len() > prev_len;
                let volume = if !options.copy_volumes || preserve_volume {
                    m.volume()
                } else if s.has_hit_volume_overrides() {
                    let mut gains: Vec<_> = s.hits().map(|lane| s.hit_volume(lane)).collect();
                    if inserted_normal {
                        gains.insert(0, s.volume());
                    }
                    let first = gains.first().copied().unwrap_or(s.volume());
                    if gains.iter().all(|gain| *gain == first) {
                        first
                    } else {
                        overrides = Some(gains);
                        s.volume()
                    }
                } else {
                    s.volume()
                };
                (lanes, volume)
            }
            None if options.mode == CopyMode::OverwriteEverything => {
                // The target's hitsounds are cleared: a hitnormal in the source's state at this time.
                let (set, index) = if options.copy_sample_sets { (source_state.set, source_state.index) } else { (target_state.set, target_state.index) };
                let lanes = if options.copy_hitsounds {
                    vec![hitnormal(set, index)]
                } else if options.copy_sample_sets {
                    retarget(&current, set, index)
                } else {
                    current.clone()
                };
                (lanes, if options.copy_volumes && !preserve_volume { source_state.volume } else { m.volume() })
            }
            None => continue,
        };
        if !matched.get(&i).is_some_and(|sources| sources.len() > 1) && !lanes.is_empty() && lanes.iter().all(|lane| under.is_unwanted(lane)) {
            kept_from_silent += 1;
            continue;
        }
        let id = MomentId(i);
        if let Some(gains) = overrides {
            let distinct: BTreeSet<_> = lanes.iter().collect();
            if distinct.len() < lanes.len() {
                let layers: Vec<_> = lanes.into_iter().zip(gains).collect();
                problems.push(SaveProblem { time: m.time(), place: m.place(), kind: mix_problem(&layers) });
                continue;
            }
            set_moment(&mut to, id, &lanes, volume);
            for (lane, gain) in lanes.iter().zip(gains) {
                to.set_hit_volume(id, lane, gain);
            }
            if changed_moments.insert(i) {
                changed += 1;
            }
        } else if set_moment(&mut to, id, &lanes, volume) && changed_moments.insert(i) {
            changed += 1;
        }
    }

    let silent = under.silent;

    // Muting and the fallback sound also leave the mapper's own changes and other sections alone.
    // Without copying hitsounds no end loses a sound to muting.
    let stays = |m: &Moment| own.keeps_hit(m.place()) || !options.copy_hitsounds && !own_changes::own_sounds(m.hits()).is_empty();
    let own_hits = before.iter().enumerate().filter(|(_, m)| stays(m)).map(|(i, _)| i);
    let matched_indices: HashSet<usize> = matched.keys().copied().chain(own_hits).chain(0..inside.start).chain(inside.end..before.len()).collect();
    let mute_candidates = crate::slider_end_mute::find_slider_end_mute_candidates(
        &to,
        target,
        &target_cp,
        target_offset,
        &matched_indices,
        &options.slider_end_mute,
        options.muted_sample_set,
        options.muted_index,
        true,
    )
    .len();
    let (mut muted, muted_indices) = if mutes {
        mute_ends(&mut to, target, &target_cp, target_offset, &matched_indices, options, &mut changed, &mut changed_moments)
    } else {
        (0, HashSet::new())
    };
    let mut fallback_applied = HashSet::new();
    if options.copy_hitsounds
        && options.mode == CopyMode::OverwriteEverything
        && let Some(fb) = options.fallback_sound
    {
        let fb_volume = fb.clamped_volume();
        let fb_lanes = fb.lanes();
        for (i, m) in before.iter().enumerate() {
            if matched_indices.contains(&i) || muted_indices.contains(&i) || matches!(m.place(), Place::NoObject) {
                continue;
            }
            fallback_applied.insert(i);
            let stays_quiet = options.always_preserve_5_volume && m.volume() == MINIMUM_PLAYED_VOLUME;
            let volume = if stays_quiet { MINIMUM_PLAYED_VOLUME } else { fb_volume };
            if set_moment(&mut to, MomentId(i), &fb_lanes, volume) && changed_moments.insert(i) {
                changed += 1;
            }
        }
    }
    let copied = if options.copy_hitsounds { copy_bodies(source, &mut to, &before, &matched, &from, options) } else { HashSet::new() };
    if options.copy_hitsounds {
        own.keep_bodies(&mut to, &copied, options.copy_volumes);
    }
    let own_changes::Finished { changes: mut own_changes, kept: mut kept_changes, mut gave_way } = own.finish(&before, &to, &problems);

    let storyboard = left_out::Storyboard { source_file, target_times: &target_times, folder_files, options };
    let left_out::Written { file, problems, left_out, pile_ups } = left_out::compile_target(target, &mut to, problems, &storyboard, Vec::new(), cancel)?;
    for (i, _) in before.iter().enumerate().filter(|(_, m)| left_out.iter().any(|problem| problem.place == m.place())) {
        changed -= usize::from(changed_moments.contains(&i));
        muted -= usize::from(muted_indices.contains(&i));
        fallback_applied.remove(&i);
    }
    own_changes::leave_out(&mut own_changes, &mut kept_changes, &mut gave_way, &left_out);
    matching::mark_left_out(&mut moments, &left_out);
    matching::mark_kept(&mut moments, &kept_changes);
    let (dropped, slider_placements, rescued) = slider::plan(dropped, &from, to.bodies(), target_offset - source_offset, options, cancel)?;
    matching::mark_rescued(&mut moments, rescued);
    let dropped = dropped.into_iter().map(|s| from[s].time()).collect();
    Some(TargetOutcome::Planned(Box::new(TargetPlan {
        file,
        problems,
        left_out,
        pile_ups,
        dropped,
        collisions,
        slider_placements,
        matched: matched_count,
        changed,
        muted,
        silent,
        mute_candidates,
        kept_from_silent,
        merged,
        fallback_applied: fallback_applied.len(),
        expected_hitsounds: to,
        moments,
        own_changes,
        kept_changes,
        gave_way,
    })))
}

/// Slider bodies (plan decision B): a target slider whose head took a source slider head's sounds
/// takes that slider's body whistle and set; under Overwrite everything an unmatched slider's body
/// loses its whistle and keeps the set its timing line gives. Under Copy volumes, when this copy
/// changes the head's volume, the body follows it (ADR 0042 point 6); a body whose volume already
/// differs from its head's keeps it while the head is untouched.
/// Answers with the sliders that got the whistle and sets of a source slider.
fn copy_bodies(
    source: &Hitsounds,
    to: &mut Hitsounds,
    before: &[Moment],
    matched: &HashMap<usize, Vec<usize>>,
    from: &[&Moment],
    o: &CopyOptions,
) -> HashSet<ObjectId> {
    let mut copied = HashSet::new();
    let head_of: HashMap<ObjectId, usize> = to
        .moments()
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match m.place() {
            Place::SliderNode { object, node: 0 } => Some((object, i)),
            _ => None,
        })
        .collect();
    for b in 0..to.bodies().len() {
        if !range::holds_body(o.range, &to.bodies()[b]) {
            continue;
        }
        let object = to.bodies()[b].object();
        let Some(&head) = head_of.get(&object) else { continue };
        let matched_source =
            matched.get(&head).and_then(|s| s.iter().rev().find(|&&idx| matches!(from[idx].place(), Place::SliderNode { node: 0, .. })).or_else(|| s.last()));
        match matched_source {
            Some(&s) => {
                if o.copy_body_hitsounds
                    && let Place::SliderNode { object: source_object, node: 0 } = from[s].place()
                    && let Some(src) = source.bodies().iter().find(|x| x.object() == source_object)
                {
                    to.set_body_whistle(b, src.whistle());
                    if o.copy_sample_sets {
                        copied.insert(object);
                        if let Some(set) = src.set()
                            && to.bodies()[b].set() != Some(set)
                        {
                            to.set_body_set(b, set);
                        }
                        if to.bodies()[b].whistle_set() != src.whistle_set() {
                            to.set_body_whistle_set(b, src.whistle_set());
                        }
                    }
                }
            }
            None if o.mode == CopyMode::OverwriteEverything => {
                if o.copy_body_hitsounds {
                    to.set_body_whistle(b, false);
                    if o.copy_sample_sets && to.bodies()[b].whistle_set().is_some() {
                        to.set_body_whistle_set(b, None);
                    }
                }
            }
            None => continue,
        }
        let head_volume = to.moments()[head].volume();
        if o.copy_volumes && !to.moments()[head].has_hit_volume_overrides() && head_volume != before[head].volume() && head_volume != to.bodies()[b].volume() {
            to.set_body_volume(b, head_volume);
        }
    }
    copied
}
