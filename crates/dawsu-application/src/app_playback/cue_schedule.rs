//! The playback cue builder: audio and drum VST MIDI cues for a given set of hits.

use crate::{Application, drum_vst};
use dawsu_audio::{AudioClip, ScheduledSound, Shape};
use dawsu_editor_composer::HitKey;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, tagged_cues};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// The audio and drum VST MIDI cues for `hits` under the transport solos, lane mute, solo and
/// gain, mixer strips and drum VST routing of `app`. Lane gain is left out of MIDI velocity: a
/// fader sets loudness, not how hard a drum is hit. `listen_muted` holds the per-hit mutes to
/// leave out and `clip_for` gives the clip a played sample uses; a sample without a clip is not
/// scheduled. Keysound cues come from the open document (`scheduled_keysound_cues`), whatever
/// `hits` is, when `transport_cue_visibility` includes keysounds.
pub(crate) fn build_cues(
    app: &Application,
    hits: &Hitsounds,
    listen_muted: &[HitKey],
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    build(app, hits, listen_muted, clip_for, true, None)
}

/// The cues of an Export target as the written file sounds: every hit at the file's volume,
/// dry, with no lane mute, solo, gain or transport solo and no keysounds. Hits on lanes routed
/// to the drum VST still go to it as MIDI cues, as in normal playback.
pub(crate) fn build_export_preview_cues(
    app: &Application,
    hits: &Hitsounds,
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    build(app, hits, &[], clip_for, false, None)
}

/// Keep the selected sound in the shared voice pool until all cutoffs have been set.
pub(super) fn comparison(app: &Application, key: &HitKey) -> Option<(Vec<ScheduledSound>, usize)> {
    let c = &app.document()?.composer;
    let hits = c.hitsounds();
    let mut index = None;
    let (sounds, _) = build(app, hits, &c.listen_muted, |id| app.playback_clip(hits, id), true, Some((key, &mut index)));
    Some((sounds, index?))
}

/// `mix` applies the editor's lane mute, solo and gain, mixer strips, transport solos and
/// keysounds (normal playback); without it every hit plays dry at the file's volume.
fn build(
    app: &Application,
    hits: &Hitsounds,
    listen_muted: &[HitKey],
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
    mix: bool,
    mut inspect: Option<(&HitKey, &mut Option<usize>)>,
) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    let (include_hitsounds, include_keysounds) = if mix { crate::keysound_ops::transport_cue_visibility(app) } else { (true, false) };
    let (muted, solo): (&[SampleIdentity], &[SampleIdentity]) = if mix { (&app.playback.muted, &app.playback.solo) } else { (&[], &[]) };
    let gain_of = |lane: &SampleIdentity| if mix { app.lane_gain(lane) } else { 1.0 };
    let strip_id = |lane: &SampleIdentity| if mix { app.plugins.mixer_fx.strip_id_for_sample(lane) } else { dawsu_audio::STRIP_DRY };
    let mut sounds: Vec<ScheduledSound> = Vec::new();
    let mut midi_cues = Vec::new();
    if include_hitsounds {
        // Per-hit mute is keyed by moment and lane. Apply it before cue_list_filtered resolves
        // multiple lanes to possibly the same physical sample, without cloning `hits`.
        let muted_set: Option<std::collections::HashSet<(usize, &SampleIdentity)>> =
            (listen_muted.len() > 16).then(|| listen_muted.iter().map(|k| (k.moment, &k.lane)).collect());
        let is_listen_muted = |moment: usize, lane: &SampleIdentity| -> bool {
            if let Some(set) = &muted_set { set.contains(&(moment, lane)) } else { listen_muted.iter().any(|k| k.moment == moment && &k.lane == lane) }
        };
        let audible = |lane: &SampleIdentity| !muted.contains(lane) && (solo.is_empty() || solo.contains(lane));
        let routed_vst_note = |lane: &SampleIdentity| -> Option<u8> {
            let vst = app.plugins.drum_vst.as_ref().filter(|_| app.drum_vst_plays_routed_hits())?;
            vst.routed_note_for(lane).or_else(|| {
                let played = hits.lane(lane)?.plays_as();
                (&played != lane).then(|| vst.routed_note_for(&played)).flatten()
            })
        };
        if app.plugins.drum_vst.as_ref().is_some_and(|v| v.is_enabled()) {
            for (moment_idx, m) in hits.moments().iter().enumerate() {
                for lane in m.hits().filter(|l| audible(l) && !is_listen_muted(moment_idx, l)) {
                    if let Some(note) = routed_vst_note(lane) {
                        let hit_gain = m.hit_volume(lane).clamp(5, 100) as f32 / 100.0;
                        midi_cues.push(drum_vst::DrumMidiCue {
                            at_ms: m.time().ms(),
                            note,
                            velocity: m
                                .strike(lane)
                                .or_else(|| app.part_strike(lane))
                                .map_or_else(|| drum_vst::gain_to_midi_velocity(hit_gain), |strike| strike.velocity),
                        });
                    }
                }
            }
            midi_cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        }
        // By clip: with skin sounds only, many files of the map play one sound.
        let mut ringing: HashMap<*const AudioClip, VecDeque<usize>> = HashMap::new();
        let cuts = dawsu_hitsounding::choke::index(hits);
        for (cue, (selected, after_ms)) in tagged_cues(
            hits,
            muted,
            solo,
            |moment, lane| is_listen_muted(moment, lane) || routed_vst_note(lane).is_some(),
            |moment, lane| {
                let selected = inspect.as_ref().is_some_and(|(key, _)| key.moment == moment && key.lane == *lane);
                let after_ms = if cuts.is_empty() { None } else { cuts.get(&(moment, lane.clone())).map(|cut| cut.after_ms) };
                (selected, after_ms)
            },
        ) {
            let lane_gain = gain_of(cue.sample());
            if let Some(clip) = clip_for(cue.sample()) {
                if cue.loop_end().is_none() {
                    let ringing = ringing.entry(Arc::as_ptr(&clip)).or_default();
                    if ringing.len() == dawsu_hitsounding::listen::RINGS_AT_ONCE
                        && let Some(oldest) = ringing.pop_front()
                    {
                        sounds[oldest].shape.cut_ms = Some(cue.time().ms());
                    }
                    ringing.push_back(sounds.len());
                }
                if selected && let Some((_, index)) = inspect.as_mut() {
                    **index = Some(sounds.len());
                }
                let choke_frames =
                    after_ms.map(|ms| dawsu_audio::choke::frames(ms, clip.sample_rate)).filter(|&end| end < clip.samples.len() / clip.channels.max(1));
                sounds.push(ScheduledSound {
                    at_ms: cue.time().ms(),
                    end_ms: cue.loop_end().map(|t| t.ms()),
                    clip,
                    gain: cue.gain() as f32 * lane_gain,
                    strip_id: strip_id(cue.sample()),
                    shape: Shape { sides: cue.sides(), cut_ms: None, choke_frames },
                });
            }
        }
    }
    if include_keysounds {
        sounds.extend(crate::keysound_ops::scheduled_keysound_cues(app));
        if inspect.is_none() {
            sounds.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        }
    }
    (sounds, midi_cues)
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/app_playback/cue_schedule.rs"]
mod tests;
