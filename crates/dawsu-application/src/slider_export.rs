//! Optional timed slider audio for Generate. Existing hitsound circles keep their own samples.

use crate::{
    mixes::{self, StagedMix},
    output::Source,
    sample_path,
};
use dawsu_audio::{AudioClip, ScheduledSound, decode_with_cancel};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    Compiled, Decompiled, Hitsounds, MomentId, Place, Placement, compile, decompile, lazer::control_points::offset_for, rules::played_volume,
};
use dawsu_osu_format::OsuFile;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Arc,
};

// The optional integer holds the exact bit representation of a loop duration in milliseconds.
type Layer = (SampleIdentity, i32, Option<u64>);

pub(super) struct StageInput<'a> {
    pub source: &'a Source,
    pub root: &'a Path,
    pub defaults: &'a Path,
    pub previous: &'a [u8],
    pub already_staged: &'a [StagedMix],
    pub format: mixes::MixFormat,
}

pub(super) fn stage(input: &StageInput<'_>, file: &mut OsuFile, cancel: &dyn Fn() -> bool) -> Result<(Vec<StagedMix>, Option<Hitsounds>), String> {
    let StageInput { source, root, defaults, previous, already_staged, format } = *input;
    let offset = offset_for(file.format_version());
    let mut groups = BTreeMap::<i64, Vec<Layer>>::new();
    for body in source.hits.bodies() {
        if cancel() {
            return Err("Slider audio preparation cancelled".into());
        }
        let file_time = |ms: f64| (ms - offset).round_ties_even() as i64;
        let volume = played_volume(body.volume());
        let duration = body.end().ms() - body.start().ms();
        if duration > 0.0 {
            let layers = groups.entry(file_time(body.start().ms())).or_default();
            layers.push((body.slide().clone(), volume, Some(duration.to_bits())));
            if body.whistle() {
                layers.push((body.whistle_lane(), volume, Some(duration.to_bits())));
            }
        }
        for (tick, lane, tick_volume) in body.tick_events() {
            groups.entry(file_time(tick.ms())).or_default().push((lane.clone(), played_volume(tick_volume), None));
        }
    }
    if groups.is_empty() {
        return Ok((Vec::new(), None));
    }

    let previous_file = OsuFile::from_bytes(previous.to_vec());
    let existing: Vec<_> = previous_file.hit_objects().iter().filter_map(|obj| obj.hit_sample()?.filename.clone()).collect();
    let pending = &source.pending;
    let listing = crate::pending::listing(root, pending)?;
    let defaults_list = crate::pending::sample_folder(defaults);
    let mut clips = HashMap::<SampleIdentity, Arc<AudioClip>>::new();
    let mut rendered = BTreeMap::<Vec<Layer>, String>::new();
    let mut staged = Vec::new();
    let mut names = mixes::reserved_mix_names(root, already_staged, pending)?;

    // Keep existing object lines verbatim. On a tie write the separate passive circle first.
    let mut objects: Vec<_> = file
        .hit_objects()
        .iter()
        .map(|obj| {
            let line = file.line_text(obj.line()).ok_or("Generated circle text is unreadable")?;
            Ok((obj.time() as i64, None, line))
        })
        .collect::<Result<_, String>>()?;
    for (time, mut layers) in groups {
        if cancel() {
            return Err("Slider audio preparation cancelled".into());
        }
        layers.sort_unstable();
        let name = if let Some(name) = rendered.get(&layers) {
            name.clone()
        } else {
            let mut cues = Vec::with_capacity(layers.len());
            for (sample, volume, duration) in &layers {
                let lane = source.hits.lane(sample).ok_or("Slider audio lane is no longer available")?;
                let source = lane.plays_as();
                let clip = match clips.entry(source) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let path = sample_path(lane, root, pending, defaults, &defaults_list)?;

                        let clip = decode_with_cancel(&path, cancel).map_err(|error| format!("Opening slider audio {}: {error}", path.display()))?;
                        entry.insert(clip)
                    }
                };
                cues.push(ScheduledSound {
                    at_ms: 0.0,
                    end_ms: duration.map(f64::from_bits),
                    gain: *volume as f32 / 100.0,
                    clip: clip.clone(),
                    strip_id: 0,
                    shape: Default::default(),
                });
            }
            // One default sound alone is encoded as it is, never mastered.
            let default_only = matches!(layers.as_slice(), [(sample, ..)] if source.hits.lane(sample).is_some_and(|lane| matches!(lane.source, dawsu_hitsounding::LaneSource::Skin)));
            let on_disk = |mixed: &dawsu_export::mixdown::RenderedMix| StagedMix::on_disk(root, &mixed.bytes, mixed.extension, existing.iter()).is_some();
            let mixed = mixes::keep::slider_file(cues, default_only, format, cancel, on_disk)?;
            let (name, mix) = StagedMix::new_generated_ext(root, mixed.bytes, mixed.notes, mixed.extension, existing.iter(), &mut names)?;
            staged.push(mix);
            rendered.insert(layers, name.clone());
            name
        };
        objects.push((time, Some(name), format!("256,192,{time},1,0,0:0:0:0:")));
    }
    objects.sort_by_key(|(time, sample, _)| (*time, sample.is_none()));
    let mut trial = file.clone();
    trial.remove_all_hit_objects();
    trial.append_hit_objects(&objects.iter().map(|(_, _, line)| line.clone()).collect::<Vec<_>>());
    let mut hits = match decompile(&trial, &listing, cancel, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        Decompiled::Cancelled => return Err("Slider audio preparation cancelled".into()),
        Decompiled::UnsupportedMode { .. } => {
            return Err("Cannot export slider audio for this mode".into());
        }
    };
    if hits.moments().len() != objects.len() {
        return Err("Generated circle order changed while preparing slider audio".into());
    }
    for (index, (time, name, _)) in objects.into_iter().enumerate() {
        let Some(name) = name else { continue };
        let id = MomentId(index);
        let moment = hits.moment(id);
        if !matches!(moment.place(), Place::Circle(_)) || moment.time().ms() != time as f64 + offset {
            return Err("Generated circle time changed while preparing slider audio".into());
        }
        for hit in moment.hits().cloned().collect::<Vec<_>>() {
            hits.remove_hit(id, &hit);
        }
        hits.add_hit(id, SampleIdentity::File(name));
        // The mixer has already applied the loop and tick gains.
        hits.set_volume(id, 100);
    }
    match compile(&trial, &hits, Placement::OnObjects, cancel, &mut |_, _| {}) {
        Compiled::Done { file: compiled, problems } if problems.is_empty() => {
            *file = compiled;
            Ok((staged, Some(hits)))
        }
        Compiled::Done { problems, .. } => Err(format!("Slider audio could not be placed on {} circles", problems.len())),
        Compiled::Cancelled => Err("Slider audio preparation cancelled".into()),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/slider_export.rs"]
mod tests;
