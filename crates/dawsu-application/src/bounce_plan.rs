//! Shared offline bounce planner, uniform batch peak normalization, Ogg Vorbis encoding,
//! choke-group fade-out, waveform thumbnail peaks, and `.osz` 10 MB ranking budget math
//! shared by Drums VST3 Bounce (D4) and Keysounding Bounce (K4).

use serde::{Deserialize, Serialize};
use std::time::Duration;

pub use dawsu_export::encode_vorbis_ogg;
pub use dawsu_vst3::BounceCancelToken;

/// osu! ranked `.osz` size ceiling in bytes (10.0 MiB).
pub const OSZ_RANKING_LIMIT_BYTES: u64 = 10 * 1024 * 1024;
/// Per-note render watchdog timeout so a hung VST3 sidecar never stalls a bounce forever.
pub const PER_NOTE_RENDER_TIMEOUT: Duration = Duration::from_secs(15);
/// Minimum peak below which a rendered clip is flagged as silent.
pub const SILENT_PEAK_THRESHOLD: f32 = 1e-6;
/// Anti-click fade-out length in milliseconds applied when a choke group cuts a sample early.
pub const CHOKE_FADE_OUT_MS: f64 = 10.0;

/// Output audio format for bounced drum/keysound samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BounceAudioFormat {
    #[default]
    OggVorbis,
    Wav16,
}

impl BounceAudioFormat {
    /// Target sample-peak ceiling in `dBFS` (sample peak, not `dBTP`).
    pub const fn target_peak_dbfs(self) -> f32 {
        match self {
            Self::Wav16 => -1.0,
            Self::OggVorbis => -1.5,
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Wav16 => "wav",
            Self::OggVorbis => "ogg",
        }
    }
}

/// Result of applying ONE uniform batch gain across an entire kit or instrument so velocity
/// dynamics (ghost notes vs. hard hits) stay intact.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchNormReport {
    pub applied_gain_linear: f32,
    pub applied_gain_db: f32,
    pub peak_before_dbfs: f32,
    pub target_dbfs: f32,
    pub silent_clip_indices: Vec<usize>,
}

/// Normalizes all clips in `clips` by ONE shared linear gain factor so the loudest clip hits
/// `target_dbfs` while quieter velocity tiers preserve their exact relative loudness.
/// Non-finite (`NaN`/`Inf`) samples are sanitized to `0.0` so a misbehaving plugin cannot zero out the kit.
pub fn uniform_batch_normalize(clips: &mut [Vec<f32>], target_dbfs: f32) -> BatchNormReport {
    let mut batch_peak = 0.0f32;
    let mut silent_clip_indices = Vec::new();
    for (idx, clip) in clips.iter_mut().enumerate() {
        let mut clip_peak = 0.0f32;
        for sample in clip.iter_mut() {
            if !sample.is_finite() {
                *sample = 0.0;
            }
            clip_peak = clip_peak.max(sample.abs());
        }
        if clip_peak < SILENT_PEAK_THRESHOLD {
            silent_clip_indices.push(idx);
        }
        batch_peak = batch_peak.max(clip_peak);
    }
    if batch_peak < SILENT_PEAK_THRESHOLD || !batch_peak.is_finite() {
        return BatchNormReport { applied_gain_linear: 1.0, applied_gain_db: 0.0, peak_before_dbfs: f32::NEG_INFINITY, target_dbfs, silent_clip_indices };
    }
    let target_linear = 10.0f32.powf(target_dbfs / 20.0);
    let gain = target_linear / batch_peak;
    for clip in clips.iter_mut() {
        for sample in clip.iter_mut() {
            *sample = (*sample * gain).clamp(-1.0, 1.0);
        }
    }
    BatchNormReport {
        applied_gain_linear: gain,
        applied_gain_db: 20.0 * gain.log10(),
        peak_before_dbfs: 20.0 * batch_peak.log10(),
        target_dbfs,
        silent_clip_indices,
    }
}

/// Truncates an interleaved stereo clip to `choke_duration_ms` with a 10 ms anti-click fade-out.
pub fn apply_choke_fade(interleaved_stereo: &mut Vec<f32>, sample_rate: u32, choke_duration_ms: u32) {
    let channels = 2usize;
    if !interleaved_stereo.len().is_multiple_of(channels) {
        interleaved_stereo.pop();
    }
    let max_frames = ((f64::from(choke_duration_ms) / 1000.0) * f64::from(sample_rate.max(1))).round() as usize;
    let current_frames = interleaved_stereo.len() / channels;
    if max_frames == 0 || max_frames >= current_frames {
        return;
    }
    interleaved_stereo.truncate(max_frames * channels);
    let fade_frames = ((CHOKE_FADE_OUT_MS / 1000.0) * f64::from(sample_rate.max(1))).round().max(1.0) as usize;
    let fade_len = fade_frames.min(max_frames);
    let fade_start = max_frames - fade_len;
    for f in 0..fade_len {
        let gain = 1.0 - ((f + 1) as f32 / fade_len as f32);
        let base = (fade_start + f) * channels;
        interleaved_stereo[base] *= gain;
        interleaved_stereo[base + 1] *= gain;
    }
}

/// Quantizes an optional choke duration in milliseconds to 25 ms buckets for bounce deduplication,
/// ensuring choked open hats get their own key and never truncate unchoked open hats.
pub fn quantize_choke_ms(choke_duration_ms: Option<u32>) -> Option<u32> {
    choke_duration_ms.map(|ms| {
        let clamped = ms.clamp(25, 4000);
        ((clamped + 12) / 25) * 25
    })
}

/// Extracts `bars` normalized peak bars (`0.0..=1.0`) for SVG waveform audition cards.
pub fn extract_waveform_peaks(interleaved_stereo: &[f32], bars: usize) -> Vec<f32> {
    let bars = bars.clamp(8, 128);
    if interleaved_stereo.is_empty() {
        return vec![0.0; bars];
    }
    let chunk = (interleaved_stereo.len() / bars).max(1);
    (0..bars)
        .map(|i| {
            let start = i * chunk;
            let end = ((i + 1) * chunk).min(interleaved_stereo.len());
            if start >= interleaved_stereo.len() { 0.0 } else { interleaved_stereo[start..end].iter().fold(0.0f32, |acc, &s| acc.max(s.abs())).min(1.0) }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetStatus {
    Safe,
    Caution,
    OverLimit,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OszBudgetSummary {
    pub base_bytes: u64,
    pub bounced_bytes: u64,
    pub total_bytes: u64,
    pub limit_bytes: u64,
    pub percent_used: f32,
    pub status: BudgetStatus,
}

pub fn calculate_osz_budget(base_bytes: u64, bounced_bytes: u64) -> OszBudgetSummary {
    let total_bytes = base_bytes.saturating_add(bounced_bytes);
    let percent_used = ((total_bytes as f64 / OSZ_RANKING_LIMIT_BYTES as f64) * 100.0) as f32;
    let status = if total_bytes > OSZ_RANKING_LIMIT_BYTES {
        BudgetStatus::OverLimit
    } else if percent_used >= 85.0 {
        BudgetStatus::Caution
    } else {
        BudgetStatus::Safe
    };
    OszBudgetSummary { base_bytes, bounced_bytes, total_bytes, limit_bytes: OSZ_RANKING_LIMIT_BYTES, percent_used, status }
}

/// One Drum VST3 bounce file named after its drum row's osu! hitsound: the osu! lane
/// (`drum-hitnormal`), the file (`drum-hitnormal2.wav`), the volumes of the velocity layer it
/// holds, and the names it passed over because they were already used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumBounceName {
    pub lane: String,
    pub filename: String,
    pub min_volume: u8,
    pub max_volume: u8,
    /// Names already in the mapset, staged, or whose custom index already has other notes.
    pub skipped: Vec<String>,
}

/// Plans a Drum VST3 bounce. Hits on an osu! hitsound lane (`drum-hitnormal`, `soft-hitclap`, …)
/// are bounced per lane into files named after it: the first velocity layer on the lane's own
/// custom index (index 0, the skin's sound, takes 1), each further layer on the next free index.
/// A name in `taken` (mapset files, staged samples) or an index whose lane has notes in
/// `occupied` (other than the row's own lane) is never used: the next free index is taken, so no
/// mapset file is ever overwritten. Hits on other lanes keep `vst-<name>-v<volume>.wav` names.
/// `lanes[i]` is the lane of `hits[i]`.
pub(crate) fn plan_osu_named_drum_export(
    hits: &[crate::vst3::Vst3DrumHit],
    lanes: &[dawsu_foundation::SampleIdentity],
    strikes: &[Option<&dawsu_hitsounding::model::DrumStrike>],
    mode: crate::vst3::VelocityExportMode,
    taken: &mut std::collections::BTreeSet<String>,
    occupied: &std::collections::HashSet<dawsu_foundation::SampleIdentity>,
) -> Result<(crate::vst3::Vst3DrumExportPlan, Vec<DrumBounceName>), String> {
    use dawsu_foundation::{CustomIndex, SampleIdentity};
    // A hit can still own a custom filename when the sample is missing or
    // the hit was added after the last Save. Rendering there would merge hits.
    taken.extend(occupied.iter().filter_map(|lane| match lane {
        SampleIdentity::File(name) => Some(name.to_ascii_lowercase()),
        SampleIdentity::Standard { .. } => None,
    }));
    // Legacy hits retain volume-based planning. Recorded hits share a layer
    // only within their own row and pitch, independently of osu! loudness.
    let mut groups = std::collections::BTreeMap::new();
    let mut by_row = std::collections::BTreeMap::new();
    let interval = match mode {
        crate::vst3::VelocityExportMode::ExactPerVolume => 0,
        crate::vst3::VelocityExportMode::Tiered { max_interval } => max_interval,
    };
    for (i, hit) in hits.iter().enumerate() {
        let lane = lanes.get(i);
        if let Some(strike) = strikes.get(i).copied().flatten() {
            by_row.entry((lane, strike.row_id.as_deref(), hit.pitch)).or_insert_with(Vec::new).push((strike.velocity, i));
        } else {
            let slot = lane.filter(|lane| matches!(lane, SampleIdentity::Standard { .. })).cloned();
            groups.entry((slot, None)).or_insert_with(Vec::new).push(i);
        }
    }
    let mut saved = 0;
    for ((lane, row, pitch), mut notes) in by_row {
        notes.sort_unstable();
        let mut rest = notes.as_slice();
        while let Some(&(low, _)) = rest.first() {
            let end = rest.partition_point(|(v, _)| *v - low <= interval);
            let (tier, next) = rest.split_at(end);
            let sum: usize = tier.iter().map(|(v, _)| usize::from(*v)).sum();
            let velocity = ((sum + end / 2) / end) as u8;
            saved += tier.windows(2).filter(|pair| pair[0].0 != pair[1].0).count();
            groups.insert((lane.cloned(), Some((row, pitch, velocity))), tier.iter().map(|(_, i)| *i).collect());
            rest = next;
        }
    }
    let mut plan = crate::vst3::Vst3DrumExportPlan { mode, jobs: Vec::new(), assignments: Vec::new(), saved_files_vs_exact: saved };
    let mut names = Vec::new();
    for ((lane, strike), indices) in groups {
        let mut group_hits: Vec<_> = indices.iter().map(|&i| hits[i].clone()).collect();
        if let Some((_, _, velocity)) = strike {
            for hit in &mut group_hits {
                // One render per pitch in this exact-strength group.
                hit.volume = 100;
                hit.name = format!("{}-midi-{velocity}", hit.name);
            }
        }
        let mut part = crate::vst3::plan_vst3_drum_export(&group_hits, mode);
        if let Some((_, _, velocity)) = strike {
            for job in &mut part.jobs {
                job.midi_velocity = velocity;
                job.min_volume = 100;
                job.max_volume = 0;
            }
            for assignment in &mut part.assignments {
                let volume = hits[indices[assignment.hit_index]].volume;
                assignment.midi_velocity = velocity;
                assignment.original_volume = volume;
                assignment.tier_volume = volume;
                let job = &mut part.jobs[assignment.job_index];
                job.min_volume = job.min_volume.min(volume);
                job.max_volume = job.max_volume.max(volume);
            }
        }
        if let Some(own @ SampleIdentity::Standard { set, sound, index }) = &lane {
            let label = crate::lane_name(&SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) });
            let mut next = index.get().max(1);
            for (job_index, job) in part.jobs.iter_mut().enumerate() {
                let mut skipped = Vec::new();
                let chosen = loop {
                    let candidate = SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(next) };
                    let name = dawsu_hitsounding::rules::sample_file_name(*set, *sound, CustomIndex::new(next))
                        .ok_or("No free custom index is left for rendered drums.")?;
                    next = next.checked_add(1).ok_or("No free custom index is left for rendered drums.")?;
                    if !crate::mixes::name_is_reserved(&name, taken) && (candidate == *own || !occupied.contains(&candidate)) {
                        break name;
                    }
                    skipped.push(name);
                };
                taken.insert(chosen.to_ascii_lowercase());
                job.filename = chosen.clone();
                for assignment in part.assignments.iter_mut().filter(|a| a.job_index == job_index) {
                    assignment.filename = chosen.clone();
                }
                names.push(DrumBounceName { lane: label.clone(), filename: chosen, min_volume: job.min_volume, max_volume: job.max_volume, skipped });
            }
        } else {
            crate::vst3::assign_free_vst3_filenames(&mut part, taken)?;
        }
        let offset = plan.jobs.len();
        plan.jobs.extend(part.jobs);
        plan.assignments.extend(part.assignments.into_iter().map(|mut a| {
            a.hit_index = indices[a.hit_index];
            a.job_index += offset;
            a
        }));
        plan.saved_files_vs_exact += part.saved_files_vs_exact;
    }
    plan.assignments.sort_by_key(|a| a.hit_index);
    Ok((plan, names))
}

/// The bounce summary's layer list: each file named after an osu! hitsound with the volumes of
/// the velocity layer it holds, such as `drum-hitnormal.wav (volume 40-60), drum-hitnormal2.wav
/// (volume 90)`. Empty when no file is named after an osu! hitsound.
pub fn drum_bounce_layer_summary(plan: &crate::vst3::Vst3DrumExportPlan) -> String {
    plan.jobs
        .iter()
        .filter(|job| dawsu_hitsounding::rules::read_sample_file_name(&job.filename).is_some())
        .map(|job| {
            if job.min_volume == job.max_volume {
                format!("{} (volume {})", job.filename, job.min_volume)
            } else {
                format!("{} (volume {}-{})", job.filename, job.min_volume, job.max_volume)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl crate::Application {
    /// The planned Drum VST3 bounce with the osu! hitsound file each velocity layer gets, for the
    /// render dialog: which names were already used and moved to the next free custom index.
    pub fn plan_drum_vst_render_with_osu_names(
        &self,
        mode: crate::vst3::VelocityExportMode,
    ) -> Result<(crate::vst3::Vst3DrumExportPlan, Vec<DrumBounceName>), String> {
        self.plan_drum_vst_render_named(mode).map(|(plan, _, names)| (plan, names))
    }
}

/// Encodes interleaved stereo `f32` audio as a 16-bit PCM WAV file (samples clamped to `-1..=1`).
pub fn encode_wav16_stereo(stereo: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (stereo.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in stereo {
        let pcm = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

// Declared here, not in lib.rs, so the VST3 kit pack maker sits next to the bounce it shares.
#[path = "vst3_pack.rs"]
pub mod vst3_pack;
pub use crate::async_jobs::DrumConversionReview;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_batch_normalize_preserves_velocity_dynamics_and_flags_silence() {
        let mut clips = vec![
            vec![0.1, -0.1, 0.05, -0.05], // ghost note (half loudness)
            vec![0.2, -0.2, 0.1, -0.1],   // hard hit
            vec![0.0, 0.0, 0.0, 0.0],     // silent render
        ];
        let report = uniform_batch_normalize(&mut clips, -1.0);
        assert_eq!(report.silent_clip_indices, vec![2]);
        let ghost_peak = clips[0].iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        let hard_peak = clips[1].iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        let expected_hard = 10.0f32.powf(-1.0 / 20.0);
        assert!((hard_peak - expected_hard).abs() < 1e-4);
        assert!(((ghost_peak / hard_peak) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn choke_fade_truncates_with_smooth_tail_and_quantizes_dedup_key() {
        let mut samples = vec![0.8f32; 48_000 * 2]; // 1000 ms stereo
        apply_choke_fade(&mut samples, 48_000, 100);
        assert_eq!(samples.len(), 4_800 * 2);
        assert!(samples[samples.len() - 1].abs() < 0.01);
        assert_eq!(quantize_choke_ms(Some(118)), Some(125));
        assert_eq!(quantize_choke_ms(None), None);
    }

    #[test]
    fn vorbis_ogg_encodes_valid_ogg_header_and_budget_thresholds() {
        let samples = vec![0.25f32; 4800 * 2];
        let ogg = encode_vorbis_ogg(&samples, 48_000).unwrap();
        assert!(ogg.starts_with(b"OggS"));
        let safe = calculate_osz_budget(4 * 1024 * 1024, 1024 * 1024);
        assert_eq!(safe.status, BudgetStatus::Safe);
        let over = calculate_osz_budget(9 * 1024 * 1024, 2 * 1024 * 1024);
        assert_eq!(over.status, BudgetStatus::OverLimit);
    }

    #[test]
    fn guards_non_finite_samples_odd_buffers_and_empty_ogg() {
        let mut clips = vec![vec![f32::NAN, f32::INFINITY, 0.25, -0.25]];
        let report = uniform_batch_normalize(&mut clips, -1.0);
        assert!(report.applied_gain_linear.is_finite() && report.applied_gain_linear > 1.0);
        assert!(clips[0].iter().all(|s| s.is_finite()));

        let mut odd = vec![0.5f32; 48_000 * 2 + 1];
        apply_choke_fade(&mut odd, 48_000, 100);
        assert_eq!(odd.len(), 4_800 * 2);

        assert!(encode_vorbis_ogg(&[], 48_000).is_err());
        assert!(encode_vorbis_ogg(&[0.1; 1000], 4_000).is_err());
    }

    fn osu_lane(set: dawsu_foundation::SampleSet, sound: dawsu_foundation::Hitsound, index: u32) -> dawsu_foundation::SampleIdentity {
        dawsu_foundation::SampleIdentity::Standard { set, sound: dawsu_foundation::Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) }
    }

    fn hit(pitch: u8, volume: u8, name: &str) -> crate::vst3::Vst3DrumHit {
        crate::vst3::Vst3DrumHit { time_ms: 0.0, pitch, volume, name: name.into() }
    }

    #[test]
    fn tiered_strikes_group_by_strength_without_changing_hit_volume() {
        use crate::vst3::VelocityExportMode;
        use dawsu_foundation::{Hitsound, SampleSet};
        let hits = [hit(38, 20, "Snare"), hit(38, 90, "Snare"), hit(38, 20, "Snare")];
        let lane = osu_lane(SampleSet::Drum, Hitsound::Clap, 1);
        let lanes = vec![lane; 3];
        let strengths = [68, 69, 115].map(|velocity| dawsu_hitsounding::model::DrumStrike { velocity, row_id: Some("snare".into()) });
        let strikes = strengths.each_ref().map(Some);
        let plan = |mode| plan_osu_named_drum_export(&hits, &lanes, &strikes, mode, &mut Default::default(), &Default::default()).unwrap().0;
        assert_eq!(plan(VelocityExportMode::ExactPerVolume).jobs.len(), 3);
        let grouped = plan(VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(grouped.jobs.len(), 2);
        assert_eq!(grouped.assignments.iter().map(|a| (a.midi_velocity, a.original_volume)).collect::<Vec<_>>(), [(69, 20), (69, 90), (115, 20)]);
    }

    #[test]
    fn osu_lane_rows_are_bounced_into_files_named_after_their_hitsound() {
        use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
        use std::collections::{BTreeSet, HashSet};
        let kick = osu_lane(SampleSet::Drum, Hitsound::Normal, 0);
        let snare = osu_lane(SampleSet::Soft, Hitsound::Clap, 0);
        let tom = osu_lane(SampleSet::Normal, Hitsound::Whistle, 4);
        let virtual_lane = SampleIdentity::File("vst-drum-042-hat.wav".into());
        // Kick in two velocity layers; the snare and a second row share MIDI pitch 38.
        let hits = [hit(36, 30, "Kick"), hit(36, 90, "Kick"), hit(38, 70, "Snare"), hit(38, 70, "Tom"), hit(42, 50, "Hat")];
        let lanes = [kick.clone(), kick.clone(), snare.clone(), tom.clone(), virtual_lane.clone()];
        let mut taken: BTreeSet<String> = ["drum-hitnormal2.wav".to_string()].into();
        // Notes already on normal-hitwhistle5 (no file yet) keep that index for themselves.
        let occupied: HashSet<SampleIdentity> = lanes.iter().cloned().chain([osu_lane(SampleSet::Normal, Hitsound::Whistle, 5)]).collect();
        let mode = crate::vst3::VelocityExportMode::Tiered { max_interval: 20 };
        let (plan, names) = plan_osu_named_drum_export(&hits, &lanes, &[], mode, &mut taken, &occupied).unwrap();

        let files: Vec<&str> = plan.assignments.iter().map(|a| a.filename.as_str()).collect();
        assert_eq!(files, ["drum-hitnormal.wav", "drum-hitnormal3.wav", "soft-hitclap.wav", "normal-hitwhistle4.wav", "vst-hat-v50.wav"]);
        assert_eq!(plan.assignments.iter().map(|a| a.hit_index).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        for a in &plan.assignments {
            assert_eq!(plan.jobs[a.job_index].filename, a.filename);
        }
        assert_eq!(plan.jobs.len(), 5, "rows sharing a pitch still get one file each");
        let second_layer = names.iter().find(|n| n.filename == "drum-hitnormal3.wav").unwrap();
        assert_eq!(second_layer.lane, "drum-hitnormal");
        assert_eq!(second_layer.skipped, ["drum-hitnormal2.wav"]);
        assert_eq!((second_layer.min_volume, second_layer.max_volume), (90, 90));
        assert!(taken.contains("drum-hitnormal.wav") && taken.contains("drum-hitnormal3.wav"));

        // A second layer for the tom on index 4 skips the index 5 notes already use.
        let hits = [hit(45, 20, "Tom"), hit(45, 90, "Tom")];
        let lanes = [tom.clone(), tom.clone()];
        let (plan, names) = plan_osu_named_drum_export(&hits, &lanes, &[], mode, &mut BTreeSet::new(), &occupied).unwrap();
        assert_eq!(plan.jobs.iter().map(|j| j.filename.as_str()).collect::<Vec<_>>(), ["normal-hitwhistle4.wav", "normal-hitwhistle6.wav"]);
        assert_eq!(names[1].skipped, ["normal-hitwhistle5.wav"]);
        assert_eq!(drum_bounce_layer_summary(&plan), "normal-hitwhistle4.wav (volume 20), normal-hitwhistle6.wav (volume 90)");
    }
}
