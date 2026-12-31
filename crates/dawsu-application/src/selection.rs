use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Hitsounds, LaneSource, Place, SetMergeGroup, SetMergeInfo, rules};
use serde::Serialize;
use std::collections::HashSet;

const MAX_RESOLVED_SOUNDS: usize = 8;

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Where a resolved osu! hitsound sample comes from at playback time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SoundOrigin {
    /// Custom `.wav`/`.ogg`/`.mp3` file in the mapset folder.
    Custom,
    /// Built-in osu! skin sound (or forced by `Skin sounds only`).
    Skin,
    /// Missing custom sample or numbered index that osu! falls back to a skin default for.
    AutoFallback,
}

/// One resolved sound playing at the inspected moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedSoundSummary {
    pub name: String,
    pub origin: SoundOrigin,
    pub volume: i32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub muted_by_mixer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vst_note: Option<u8>,
}

/// Compact "What plays here?" snapshot for the earliest selected moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentPlaybackSummary {
    pub time_ms: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sounds: Vec<ResolvedSoundSummary>,
    #[serde(skip_serializing_if = "is_zero")]
    pub overflow_count: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub extra_moments: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set_merge_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionAdditions {
    pub clap: &'static str,
    pub finish: &'static str,
    pub whistle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SelectionSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additions: Option<SelectionAdditions>,
    pub count: usize,
    #[serde(rename = "hasCustomFile", skip_serializing_if = "std::ops::Not::not")]
    pub has_custom_file: bool,
    pub object: String,
    #[serde(rename = "sampleSet", skip_serializing_if = "Option::is_none")]
    pub sample_set: Option<&'static str>,
    /// The index of the one slider body every selected hit is on.
    #[serde(rename = "sliderBody", skip_serializing_if = "Option::is_none")]
    pub slider_body: Option<usize>,
    #[serde(rename = "playbackSummary", skip_serializing_if = "Option::is_none")]
    pub playback_summary: Option<MomentPlaybackSummary>,
    pub start: f64,
    /// The lowest and highest volume of the selected hits themselves, muted ones too.
    #[serde(skip)]
    pub volumes: (i32, i32),
    /// The volume of the earliest selected hit, the lowest one when several start together.
    #[serde(skip)]
    pub first_volume: i32,
    /// The scene rows of the selected hits, from top to bottom.
    #[serde(skip)]
    pub rows: Vec<usize>,
    /// Changes with the selection and the open map, so text typed for other hits can be dropped.
    #[serde(skip)]
    pub id: (u64, u64),
    /// A volume edit also reaches hits that are not selected: osu!'s own sounds at one time share
    /// one volume in the default hitsound mode.
    #[serde(skip)]
    pub shares_volume: bool,
    /// A selected hit plays a file dawsu! made on a Save or an Export.
    #[serde(skip)]
    pub rendered: bool,
}

pub fn summary<'a>(hits: &Hitsounds, selection: impl Iterator<Item = (usize, &'a SampleIdentity)>) -> Option<SelectionSummary> {
    let mut count = 0;
    let mut start = f64::INFINITY;
    let mut anchored = HashSet::new();
    let mut selected_moments = HashSet::new();
    let mut sets = HashSet::new();
    let mut has_custom_file = false;
    let mut volumes = (i32::MAX, i32::MIN);
    let mut first_volume = i32::MAX;
    for (index, lane) in selection {
        let Some(moment) = hits.moments().get(index).filter(|moment| moment.has_hit(lane)) else {
            continue;
        };
        count += 1;
        let (time, volume) = (moment.time().ms(), moment.hit_volume(lane));
        if time < start || (time == start && volume < first_volume) {
            (start, first_volume) = (time, volume);
        }
        volumes = (volumes.0.min(volume), volumes.1.max(volume));
        selected_moments.insert(index);
        if moment.place() != Place::NoObject {
            anchored.insert(index);
        }
        match lane {
            SampleIdentity::Standard { set, .. } => {
                sets.insert(*set);
            }
            SampleIdentity::File(_) => {
                has_custom_file = true;
            }
        }
    }
    if count == 0 {
        return None;
    }
    let sample_set = match sets.len() {
        0 => None,
        1 => sets.into_iter().next().map(|set| match set {
            SampleSet::Normal => "normal",
            SampleSet::Soft => "soft",
            SampleSet::Drum => "drum",
        }),
        _ => Some("mixed"),
    };
    let addition_state = |kind: Hitsound| -> &'static str {
        let mut with = 0usize;
        for &idx in &selected_moments {
            let has = hits.moments()[idx].hits().any(|lane| matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == Sound::Hit(kind)));
            if has {
                with += 1;
            }
        }
        if with == 0 {
            "off"
        } else if with == selected_moments.len() {
            "on"
        } else {
            "mixed"
        }
    };
    let additions =
        Some(SelectionAdditions { whistle: addition_state(Hitsound::Whistle), finish: addition_state(Hitsound::Finish), clap: addition_state(Hitsound::Clap) });
    let object = match anchored.len() {
        0 => "No object".into(),
        1 => {
            if let Some(&idx) = anchored.iter().next() {
                let moment = &hits.moments()[idx];
                match moment.place() {
                    Place::Circle(_) => "Circle",
                    Place::SpinnerEnd(_) => "Spinner end",
                    Place::SliderNode { node: 0, .. } => "Slider head",
                    Place::SliderNode { object, .. }
                        if hits.bodies().iter().any(|body| body.object() == object && (body.end().ms() - moment.time().ms()).abs() < 0.001) =>
                    {
                        "Slider end"
                    }
                    Place::SliderNode { .. } => "Slider repeat",
                    Place::NoObject => "No object",
                }
                .into()
            } else {
                "No object".into()
            }
        }
        count => format!("{count} object moments"),
    };
    Some(SelectionSummary {
        count,
        object,
        slider_body: None,
        playback_summary: None,
        start,
        sample_set,
        additions,
        has_custom_file,
        volumes,
        first_volume,
        rows: Vec::new(),
        id: (0, 0),
        shares_volume: false,
        rendered: false,
    })
}

fn standard_skin_name(set: SampleSet, sound: Sound) -> String {
    rules::sample_file_name(set, sound, CustomIndex::new(1)).unwrap_or_else(|| "normal-hitnormal.wav".into())
}

/// Builds the full [`SelectionSummary`] for `SceneSnapshot`, including `"What plays here?"`
/// live playback resolution and any selected slider-body state.
pub(crate) fn build_view_selection<'a>(
    app: &crate::Application,
    doc: &crate::Document,
    hits: &Hitsounds,
    selected: &HashSet<(usize, &'a SampleIdentity)>,
    listen_muted: &HashSet<(usize, &'a SampleIdentity)>,
) -> Option<SelectionSummary> {
    let mut selection = summary(hits, selected.iter().copied())?;
    selection.playback_summary = moment_playback_for_app(app, hits, selected.iter().copied(), listen_muted);
    selection.slider_body = doc.selected_slider_body_index();
    let composer = &doc.composer;
    let lanes: HashSet<_> =
        selected.iter().filter(|(index, lane)| hits.moments().get(*index).is_some_and(|m| m.has_hit(lane))).map(|(_, lane)| *lane).collect();
    selection.rows = composer.lanes.iter().enumerate().filter(|(_, lane)| lanes.contains(lane)).map(|(row, _)| row).collect();
    selection.id = (app.document_generation(), composer.selected.version());
    selection.rendered = lanes.iter().any(|lane| doc.is_rendered_lane(lane));
    let skin = |lane: &SampleIdentity| dawsu_editor_composer::default_mode::is_default_skin_lane(hits, lane);
    selection.shares_volume = composer.default_hitsound_mode
        && selected.iter().any(|&(index, lane)| {
            skin(lane) && hits.moments().get(index).is_some_and(|m| m.has_hit(lane) && m.hits().any(|other| skin(other) && !selected.contains(&(index, other))))
        });
    Some(selection)
}

impl crate::Document {
    /// Whether `lane` plays a file dawsu! made on a Save or an Export. No longer once the mapper put
    /// another sample in its place.
    pub(crate) fn is_rendered_lane(&self, lane: &SampleIdentity) -> bool {
        (self.export_outputs.contains(lane) || self.recovered_outputs.contains(lane))
            && !self.slot_overwrite_history.values().any(|(_, after)| after.lane == *lane)
            && matches!(self.composer.hitsounds().lane(lane).map(|lane| &lane.source), Some(LaneSource::File(file)) if self.pending.get(file).is_none())
    }
}

/// Resolves what osu! plays (and what a live Drum VST3 overrides, if active) at the earliest
/// selected moment in `selection`, matching `cue_schedule::build_cues` live playback truth.
pub(crate) fn moment_playback_for_app<'a>(
    app: &crate::Application,
    hits: &Hitsounds,
    selection: impl Iterator<Item = (usize, &'a SampleIdentity)>,
    listen_muted: &HashSet<(usize, &'a SampleIdentity)>,
) -> Option<MomentPlaybackSummary> {
    let merges = app.set_merges();
    let bus_muted =
        app.shell.preferences.hitsounds_muted || crate::keysound_ops::hitsound_bus_muted_by_solo(app) || !crate::keysound_ops::transport_cue_visibility(app).0;
    let vst_active = app.drum_vst_plays_routed_hits();
    resolve_moment_playback_with_mutes(
        hits,
        selection,
        &app.playback.muted,
        &app.playback.solo,
        app.skin_sounds_only(),
        |lane| {
            let vst = app.plugins.drum_vst.as_ref().filter(|_| vst_active)?;
            vst.routed_note_for(lane).or_else(|| {
                let played = hits.lane(lane)?.plays_as();
                (&played != lane).then(|| vst.routed_note_for(&played)).flatten()
            })
        },
        |moment_idx, lane| bus_muted || listen_muted.contains(&(moment_idx, lane)),
        &merges,
    )
}

/// Resolves what osu! plays (and what a live Drum VST3 overrides, if active) at the earliest
/// selected moment in `selection`. Reuses `dawsu_hitsounding::rules::played_volume` and cached
/// `SetMergeInfo` rather than duplicating sample-set resolution.
#[allow(clippy::too_many_arguments)]
fn resolve_moment_playback_with_mutes<'a>(
    hits: &Hitsounds,
    selection: impl Iterator<Item = (usize, &'a SampleIdentity)>,
    muted: &[SampleIdentity],
    solo: &[SampleIdentity],
    skin_sounds_only: bool,
    routed_vst_note: impl Fn(&SampleIdentity) -> Option<u8>,
    is_hit_muted: impl Fn(usize, &SampleIdentity) -> bool,
    set_merges: &[SetMergeInfo],
) -> Option<MomentPlaybackSummary> {
    let mut selected_moments: Vec<(usize, f64)> = Vec::new();
    let mut seen = HashSet::new();
    for (idx, lane) in selection {
        if let Some(moment) = hits.moments().get(idx).filter(|m| m.has_hit(lane))
            && seen.insert(idx)
        {
            selected_moments.push((idx, moment.time().ms()));
        }
    }
    if selected_moments.is_empty() {
        return None;
    }
    selected_moments.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let (first_idx, first_ms) = selected_moments[0];
    let extra_moments = selected_moments.len().saturating_sub(1);
    let moment = &hits.moments()[first_idx];

    let mut sounds = Vec::new();
    let mut overflow_count = 0usize;
    for lane_id in moment.hits() {
        if sounds.len() >= MAX_RESOLVED_SOUNDS {
            overflow_count += 1;
            continue;
        }
        let lane = hits.lane(lane_id);
        let (name, origin) = match (skin_sounds_only, lane.map(|l| &l.source), lane_id) {
            (true, _, SampleIdentity::Standard { set, sound, .. }) => (standard_skin_name(*set, *sound), SoundOrigin::Skin),
            (true, _, SampleIdentity::File(_)) => (standard_skin_name(SampleSet::Normal, Sound::Hit(Hitsound::Normal)), SoundOrigin::Skin),
            (false, Some(LaneSource::File(file)), _) => (file.clone(), SoundOrigin::Custom),
            (false, Some(LaneSource::Skin), SampleIdentity::Standard { set, sound, index }) => {
                let origin = if index.get() == 0 { SoundOrigin::Skin } else { SoundOrigin::AutoFallback };
                (standard_skin_name(*set, *sound), origin)
            }
            (false, Some(LaneSource::Skin), SampleIdentity::File(_)) => {
                (standard_skin_name(SampleSet::Normal, Sound::Hit(Hitsound::Normal)), SoundOrigin::AutoFallback)
            }
            (false, None, SampleIdentity::Standard { set, sound, .. }) => (standard_skin_name(*set, *sound), SoundOrigin::Skin),
            (false, None, SampleIdentity::File(file)) => (file.clone(), SoundOrigin::Custom),
        };
        let volume = rules::played_volume(moment.hit_volume(lane_id));
        let muted_by_mixer = muted.contains(lane_id) || (!solo.is_empty() && !solo.contains(lane_id)) || is_hit_muted(first_idx, lane_id);
        let vst_note = if skin_sounds_only { None } else { routed_vst_note(lane_id) };
        sounds.push(ResolvedSoundSummary { name, origin, volume, muted_by_mixer, vst_note });
    }

    let (mut has_normal_merge, mut has_additions_merge) = (false, false);
    for m in set_merges {
        if (m.time_ms - first_ms).abs() < 1e-3 {
            match m.group {
                SetMergeGroup::Normal => has_normal_merge = true,
                SetMergeGroup::Additions => has_additions_merge = true,
            }
        }
    }
    let set_merge_note = match (has_normal_merge, has_additions_merge) {
        (true, true) => Some("Mixed sample sets (hitnormals & additions) — needs mix on Save".into()),
        (true, false) => Some("Mixed sample sets (hitnormals) — needs mix on Save".into()),
        (false, true) => Some("Mixed sample sets (additions) — needs mix on Save".into()),
        (false, false) => None,
    };

    Some(MomentPlaybackSummary { time_ms: first_ms.round() as i64, sounds, overflow_count, extra_moments, set_merge_note })
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/selection.rs"]
mod tests;
