//! Drum Map auto-detection: groups identical lane sounds and assigns kit roles with the
//! classifier from `dawsu-sample-analysis`.
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    Lane,
    drums::{DrumMap, DrumRow, lane_key},
};
#[cfg(test)]
use dawsu_sample_analysis::drum_classify::classify_sample_tag;
pub(crate) use dawsu_sample_analysis::drum_classify::sample_tag;
use dawsu_sample_analysis::drum_classify::{
    AcousticFeatures, CORE_SLOTS, ClassifiedRole, DrumRole, classify_audio, extract_features, filename_hint, standard_fallback_role, title_hint,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Prepared alongside decoding so opening Drums needs neither file reads nor FFTs.
/// Only valid for the exact decoded clip, never a later replacement in the same lane.
pub(crate) struct PreparedSound {
    clip: std::sync::Weak<AudioClip>,
    pub(crate) title: Option<String>,
    pub(crate) features: Option<AcousticFeatures>,
}

impl PreparedSound {
    pub(crate) fn new(clip: &Arc<AudioClip>, path: &std::path::Path) -> Self {
        Self { clip: Arc::downgrade(clip), title: dawsu_audio::read_wav_title(path), features: extract_features(clip) }
    }
    pub(crate) fn matches(&self, clip: &Arc<AudioClip>) -> bool {
        self.clip.as_ptr() == Arc::as_ptr(clip)
    }
}

pub(crate) type PreparedSounds = HashMap<SampleIdentity, PreparedSound>;

/// Automatically builds a kit `DrumMap` from `lanes` by grouping exact identical sounds,
/// inspecting custom filenames, and analyzing each unique sound's primary lane audio clip.
/// Silent samples and slider sounds are left unassigned.
pub fn auto_detect_drum_map(lanes: &[Lane], clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>) -> DrumMap {
    auto_detect_drum_map_with_counts(lanes, clip_for, &HashMap::new(), |_| None, |_, clip| extract_features(clip))
}

pub(crate) fn auto_detect_drum_map_with_counts(
    lanes: &[Lane],
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
    hit_counts: &HashMap<SampleIdentity, usize>,
    title_for: impl Fn(&Lane) -> Option<String>,
    features_for: impl Fn(&Lane, &AudioClip) -> Option<AcousticFeatures>,
) -> DrumMap {
    let lane_refs: Vec<&Lane> = lanes.iter().collect();
    let (groups, _) = crate::sound_groups::group_lanes_by_sound(&lane_refs, &clip_for, hit_counts, false);

    let mut fixed_buckets: Vec<(DrumRole, &Lane)> = Vec::new();
    let mut toms: Vec<(f32, &Lane)> = Vec::new();

    for group in groups {
        let lane = lane_refs[group.primary_index];
        let clip = clip_for(&lane.identity);
        let features = clip.as_deref().and_then(|c| features_for(lane, c));
        if clip.is_some() && features.is_none() {
            continue;
        }
        // Identical copies share a row. Check their titles before any filename.
        let mut members = group.member_indices.iter().map(|&i| lane_refs[i]);
        let hint = members.clone().find_map(|l| title_for(l).as_deref().and_then(title_hint)).or_else(|| members.find_map(|l| filename_hint(&l.plays_as())));
        if let Some(ClassifiedRole::Fixed(role)) = hint {
            fixed_buckets.push((role, lane));
            continue;
        }
        if let Some(ClassifiedRole::GenericTom { pitch_hz }) = hint {
            toms.push((features.map_or(pitch_hz, |f| f.peak_hz), lane));
            continue;
        }
        if let Some(feat) = features {
            match classify_audio(feat) {
                ClassifiedRole::Fixed(role) => fixed_buckets.push((role, lane)),
                ClassifiedRole::GenericTom { pitch_hz } => toms.push((pitch_hz, lane)),
            }
            continue;
        }
        if let Some(fallback) = standard_fallback_role(&lane.identity) {
            fixed_buckets.push((fallback, lane));
        }
    }

    // Sort toms from highest fundamental pitch to lowest so High/Mid/Floor Tom order matches.
    toms.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Keep a lone tom in the middle of an empty kit. Otherwise fill the extremes
    // first, with any remaining pitches between them.
    let open = |role| !fixed_buckets.iter().any(|(r, _)| *r == role);
    let (high, mid, floor) = (open(HighTom), open(MidTom), open(FloorTom));
    let count = toms.len();
    for (i, (_, lane)) in toms.into_iter().enumerate() {
        let role = if count == 1 && high && mid && floor {
            MidTom
        } else if i == 0 && high {
            HighTom
        } else if i + 1 == count && floor {
            FloorTom
        } else {
            MidTom
        };
        fixed_buckets.push((role, lane));
    }

    let mut rows = Vec::new();
    let mut row_num = 1u64;

    use DrumRole::*;
    let roles_in_order = [Kick, Snare, Rim, Clap, HighTom, MidTom, FloorTom, ClosedHat, PedalHat, OpenHat, Ride, Crash, China, Splash, Perc];

    for role in roles_in_order {
        let matched: Vec<&Lane> = fixed_buckets.iter().filter_map(|&(r, lane)| (r == role).then_some(lane)).collect();
        if matched.is_empty() {
            if CORE_SLOTS.contains(&role) {
                rows.push(DrumRow {
                    id: row_guid(row_num),
                    kind: dawsu_hitsounding::drums::DrumKind::from_name(role.label()),
                    color: None,
                    name: role.label().into(),
                    lane: None,
                    slot: None,
                    midi_note: Some(role.midi_note()),
                    choke_group: None,
                    input_note: None,
                    midi_channel: None,
                    strength: None,
                    input_velocity: None,
                    snap_divisor: None,
                    muted: false,
                    piece: None,
                });
                row_num += 1;
            }
            continue;
        }

        for (i, lane) in matched.into_iter().enumerate() {
            let name = if i == 0 { role.label().to_owned() } else { format!("{} {}", role.label(), i + 1) };
            rows.push(DrumRow {
                id: row_guid(row_num),
                kind: dawsu_hitsounding::drums::DrumKind::from_name(&name),
                color: None,
                name,
                lane: Some(lane_key(lane)),
                slot: None,
                midi_note: Some(role.midi_note()),
                choke_group: None,
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                piece: None,
            });
            row_num += 1;
        }
    }

    DrumMap { id: dawsu_hitsounding::drums::AUTO_DETECTED_KIT_ID.into(), name: "Auto-detected kit".into(), rows, audio: Vec::new() }
}

fn row_guid(n: u64) -> String {
    format!("{}{n:012x}", dawsu_hitsounding::drums::DETECTED_ROW_PREFIX)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/drum_classify.rs"]
mod tests;
