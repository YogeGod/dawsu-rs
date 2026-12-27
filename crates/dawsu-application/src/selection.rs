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
mod tests {
    use super::*;
    use dawsu_foundation::SongTime;
    use dawsu_hitsounding::{Decompiled, decompile};
    use dawsu_osu_format::OsuFile;

    fn demo_hits(extra_files: &[&str]) -> Hitsounds {
        let raw = "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Normal\n\n[TimingPoints]\n0,500,4,1,0,80,1,0\n\n[HitObjects]\n256,192,1000,1,8,3:2:1:90:\n256,192,1500,1,0,1:0:2:70:\n";
        let file = OsuFile::read(raw.as_bytes().to_vec()).file;
        let files: Vec<String> = extra_files.iter().map(|s| (*s).to_string()).collect();
        match decompile(&file, &files, &|| false, &mut |_, _| {}) {
            Decompiled::Done(hits) => hits,
            other => panic!("expected Done, got {other:?}"),
        }
    }

    #[test]
    fn resolves_custom_skin_fallback_mixer_mute_vst3_and_set_merges() {
        let mut hits = demo_hits(&["drum-hitnormal.wav"]);
        // Moment 0 at 1000 ms: Drum hitnormal (custom file) + Soft hitclap (index 1 missing -> AutoFallback).
        let m0 = hits.moments()[0].clone();
        let l_normal = m0.hits().find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap().clone();
        let l_clap = m0.hits().find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })).unwrap().clone();
        // Add a Drum whistle at moment 0 to trigger an Additions set-merge conflict.
        let l_whistle = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
        hits.add_hit_with_volume(dawsu_hitsounding::MomentId(0), l_whistle.clone(), 60);

        let merges = dawsu_hitsounding::detect_set_merges(&hits);
        let muted = vec![l_clap.clone()];
        let solo: Vec<SampleIdentity> = Vec::new();
        let sel = [(0usize, &l_normal), (1usize, hits.moments()[1].hits().next().unwrap())];

        let vst_note = |lane: &SampleIdentity| if *lane == l_normal { Some(36) } else { None };
        let summary =
            resolve_moment_playback_with_mutes(&hits, sel.into_iter(), &muted, &solo, false, vst_note, |_, _| false, &merges).expect("playback summary");

        assert_eq!(summary.time_ms, 1000);
        assert_eq!(summary.extra_moments, 1);
        assert!(summary.set_merge_note.as_deref().is_some_and(|n| n.contains("needs mix on Save")));

        let kick = summary.sounds.iter().find(|s| s.name == "drum-hitnormal.wav").expect("custom drum normal");
        assert_eq!(kick.origin, SoundOrigin::Custom);
        assert_eq!(kick.volume, 90);
        assert_eq!(kick.vst_note, Some(36));
        assert!(!kick.muted_by_mixer);

        let clap = summary.sounds.iter().find(|s| s.name == "soft-hitclap.wav").expect("fallback clap");
        assert_eq!(clap.origin, SoundOrigin::AutoFallback);
        assert!(clap.muted_by_mixer);

        let whistle = summary.sounds.iter().find(|s| s.name == "drum-hitwhistle.wav").expect("skin whistle");
        assert_eq!(whistle.origin, SoundOrigin::Skin);
        assert_eq!(whistle.volume, 60);

        // Skin-sounds-only reports skin origin even for custom mapset files and suppresses VST3 overrides.
        let skin_only = resolve_moment_playback_with_mutes(&hits, [(0usize, &l_normal)].into_iter(), &[], &[], true, |_| Some(36), |_, _| false, &[]).unwrap();
        assert!(skin_only.sounds.iter().all(|s| s.origin == SoundOrigin::Skin && s.vst_note.is_none()));

        // Per-hit listen mute marks only the muted hit as muted; simultaneous normal+additions merges report both.
        let both_merges = vec![
            SetMergeInfo {
                moment: dawsu_hitsounding::MomentId(0),
                time_ms: 1000.0,
                group: SetMergeGroup::Normal,
                winning_set: SampleSet::Normal,
                lanes: Vec::new(),
            },
            SetMergeInfo {
                moment: dawsu_hitsounding::MomentId(0),
                time_ms: 1000.0,
                group: SetMergeGroup::Additions,
                winning_set: SampleSet::Soft,
                lanes: Vec::new(),
            },
        ];
        let per_hit = resolve_moment_playback_with_mutes(
            &hits,
            [(0usize, &l_normal)].into_iter(),
            &[],
            &[],
            false,
            |_| None,
            |idx, lane| idx == 0 && *lane == l_normal,
            &both_merges,
        )
        .unwrap();
        assert!(per_hit.sounds.iter().find(|s| s.name == "drum-hitnormal.wav").unwrap().muted_by_mixer);
        assert!(!per_hit.sounds.iter().find(|s| s.name == "soft-hitclap.wav").unwrap().muted_by_mixer);
        assert_eq!(per_hit.set_merge_note.as_deref(), Some("Mixed sample sets (hitnormals & additions) — needs mix on Save"));
        let _ = SongTime::from_ms(1000.0);
    }

    #[test]
    fn moment_playback_for_app_tracks_skin_only_vst3_plays_as_and_bus_mute() {
        use crate::tests::SilentProcessor;
        use crate::{Application, drum_vst};
        use dawsu_test_support::Scratch;
        use std::collections::HashMap;
        use std::time::{Duration, Instant};

        let scratch = Scratch::new("selection-playback-app-truth");
        let map = scratch.path("Map.osu");
        // Numbered index 2 with no custom file in folder -> `plays_as()` falls back to index 0 skin lane.
        let raw =
            "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Drum\n\n[TimingPoints]\n0,500,4,3,2,80,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:2:80:\n";
        std::fs::write(&map, raw.as_bytes()).unwrap();
        let mut app = Application::headless();
        app.request_open(map);
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy || app.doc_session.document.is_none() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }

        let skin_base = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
        let (mut handle, _src) = drum_vst::DrumVstLiveHandle::new("vst-1".into(), "Kit".into(), "kit.vst3".into(), None, true, Box::new(SilentProcessor));
        handle.set_routed_notes(HashMap::from([(skin_base, 36)]));
        app.plugins.drum_vst = Some(handle);

        let hits = app.document().unwrap().composer.hitsounds().clone();
        let lane = hits.moments()[0].hits().next().unwrap().clone();
        let none_muted = HashSet::new();

        // 1. Numbered fallback lane routed via `plays_as()` reports VST3 note 36.
        let live = moment_playback_for_app(&app, &hits, [(0usize, &lane)].into_iter(), &none_muted).unwrap();
        assert_eq!(live.sounds[0].vst_note, Some(36));
        assert!(!live.sounds[0].muted_by_mixer);

        // 2. Enabling Skin sounds only suppresses VST3 override (matches `cue_schedule::build_cues`).
        app.set_skin_sounds_only(true);
        let skin = moment_playback_for_app(&app, &hits, [(0usize, &lane)].into_iter(), &none_muted).unwrap();
        assert_eq!(skin.sounds[0].origin, SoundOrigin::Skin);
        assert_eq!(skin.sounds[0].vst_note, None);

        // 3. Global hitsounds mute marks hits muted in playback summary.
        app.shell.preferences.hitsounds_muted = true;
        let muted = moment_playback_for_app(&app, &hits, [(0usize, &lane)].into_iter(), &none_muted).unwrap();
        assert!(muted.sounds[0].muted_by_mixer);
    }
}
