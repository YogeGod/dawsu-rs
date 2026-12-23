//! Shared VST3 DTOs, error types, cancellation token, and pure drum-export planner.

use dawsu_audio_instruments::bounce::DEFAULT_TAIL_FADE_MS;
use dawsu_audio_instruments::host::HostError;
use dawsu_audio_instruments::scanner::{ScanError, Vst3PluginInfo};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Linear amplitude threshold corresponding to `-60 dBFS` (`10^(-60/20)`).
pub const AUTO_TRIM_MINUS_60_DBFS: f32 = 0.001;

/// Cancellation token shared between the UI cancel command and background bounce threads.
#[derive(Clone, Default)]
pub struct BounceCancelToken(Arc<AtomicBool>);

impl BounceCancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn reset(&self) {
        self.0.store(false, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Whether a loaded VST3 instance acts as a MIDI instrument or an audio effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginRole {
    Instrument,
    Effect,
}

/// A short preview note sent to a loaded VST3 instrument (e.g. clicking a pad or key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiPreviewNote {
    pub channel: u8,
    pub note: u8,
    pub velocity: u8,
    pub duration_ms: u32,
}

impl MidiPreviewNote {
    /// Clamps channel (`0..=15`), note (`0..=127`), and velocity (`0..=127`) to valid MIDI ranges.
    pub fn clamped(self) -> Self {
        Self { channel: self.channel.min(15), note: self.note.min(127), velocity: self.velocity.min(127), duration_ms: self.duration_ms.max(1) }
    }
}

/// Snapshot of a loaded VST3 plug-in instance for UI and session state reporting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedPluginSummary {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub uid: Option<String>,
    pub role: PluginRole,
    pub editor_open: bool,
    pub alive: bool,
    pub last_preview_note: Option<MidiPreviewNote>,
}

/// Non-fatal per-file failure encountered while scanning a VST3 folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanSkip {
    pub path: PathBuf,
    pub reason: String,
}

/// Result of scanning one or more VST3 directories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3ScanReport {
    pub discovered_paths: Vec<PathBuf>,
    pub plugins: Vec<Vst3PluginInfo>,
    pub skipped: Vec<ScanSkip>,
    #[serde(default)]
    pub blocked: Vec<ScanSkip>,
    pub sidecar_available: bool,
}

/// Output sample encoding when bouncing audio to WAV.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BounceFormat {
    #[default]
    Pcm16,
    Float32,
}

fn default_tail_fade_ms() -> f32 {
    DEFAULT_TAIL_FADE_MS
}

/// Options controlling offline VST3 rendering and WAV bouncing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BounceOptions {
    pub sample_rate: u32,
    pub max_frames: u64,
    pub quiet_frames: u64,
    pub silence_threshold: f32,
    pub format: BounceFormat,
    #[serde(default = "default_tail_fade_ms")]
    pub tail_fade_ms: f32,
}

impl Default for BounceOptions {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            max_frames: 48_000 * 10,
            quiet_frames: 48_000 / 2,
            silence_threshold: 1e-4,
            format: BounceFormat::Pcm16,
            tail_fade_ms: DEFAULT_TAIL_FADE_MS,
        }
    }
}

/// Metadata for a bounced WAV file written to disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BounceOutput {
    pub path: PathBuf,
    pub frames: usize,
    pub sample_rate: u32,
    pub peak: f32,
    pub truncated: bool,
}

/// Strategy for grouping hit volumes/velocities when bouncing VST3 drum samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VelocityExportMode {
    /// Groups nearby volumes on each drum pitch whose span stays within `max_interval`
    /// and bounces one shared WAV per tier at the weighted average velocity.
    Tiered { max_interval: u8 },
    /// Emits a separate WAV file for every distinct volume level on each drum pitch.
    ExactPerVolume,
    /// [`Self::Tiered`] (exact when `max_interval` is 0), but a MIDI pitch with a number above 0
    /// in `files` gets at most that many WAVs.
    #[serde(skip)]
    PerDrum { max_interval: u8, files: [u8; 128] },
}

impl VelocityExportMode {
    /// How far apart two strengths of `pitch` may be to share one WAV. `strengths` are sorted,
    /// each once.
    pub fn span(self, pitch: u8, strengths: &[u8]) -> u8 {
        match self {
            Self::ExactPerVolume => 0,
            Self::Tiered { max_interval } => max_interval,
            Self::PerDrum { max_interval, files } => match files.get(usize::from(pitch)) {
                Some(&most) if most > 0 => (0..127).find(|&span| tier_count(strengths, span) <= usize::from(most)).unwrap_or(127),
                _ => max_interval,
            },
        }
    }
}

/// How many groups of strengths at most `span` apart the sorted `strengths` make.
fn tier_count(strengths: &[u8], span: u8) -> usize {
    let mut rest = strengths;
    let mut tiers = 0;
    while let Some(&low) = rest.first() {
        rest = &rest[rest.partition_point(|v| v - low <= span)..];
        tiers += 1;
    }
    tiers
}

impl Default for VelocityExportMode {
    fn default() -> Self {
        Self::Tiered { max_interval: 20 }
    }
}

/// A programmed drum hit destined for VST3 offline bouncing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vst3DrumHit {
    pub time_ms: f64,
    pub pitch: u8,
    pub volume: u8,
    pub name: String,
}

/// One WAV file to bounce from the VST3 instrument for a drum pitch/velocity tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3BounceJob {
    pub filename: String,
    pub pitch: u8,
    pub midi_velocity: u8,
    pub hit_count: usize,
    pub min_volume: u8,
    pub max_volume: u8,
}

/// Maps a single input [`Vst3DrumHit`] to the bounced [`Vst3BounceJob`] it shares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vst3HitAssignment {
    pub hit_index: usize,
    pub time_ms: f64,
    pub pitch: u8,
    pub original_volume: u8,
    pub tier_volume: u8,
    pub midi_velocity: u8,
    pub filename: String,
    pub job_index: usize,
}

/// Complete VST3 drum export plan pairing deduplicated bounce jobs with per-hit assignments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vst3DrumExportPlan {
    pub mode: VelocityExportMode,
    pub jobs: Vec<Vst3BounceJob>,
    pub assignments: Vec<Vst3HitAssignment>,
    pub saved_files_vs_exact: usize,
}

/// Loads a VST3 instrument in a dedicated sidecar process.
pub struct Vst3RenderTarget<'a> {
    pub live_instance_id: Option<&'a str>,
    pub plugin_path: &'a Path,
    pub plugin_uid: Option<String>,
    pub saved_state_b64: Option<&'a str>,
}

fn sanitize_drum_slug(name: &str, pitch: u8) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !slug.is_empty() && !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { format!("note-{pitch}") } else { slug.to_string() }
}

fn volume_to_midi_velocity(volume: u8) -> u8 {
    let clamped = volume.clamp(5, 100);
    ((f64::from(clamped) * 127.0 / 100.0).round() as u8).clamp(1, 127)
}

/// Plans deduplicated VST3 drum sample bounces for `hits` using the requested [`VelocityExportMode`].
///
/// Volumes are grouped per unique MIDI `pitch` so different drum pieces never merge together.
/// In [`VelocityExportMode::Tiered`], adjacent sorted volumes on the same pitch whose span
/// (`max - min`) stays within `max_interval` are clustered into one tier bounced at the
/// hit-count-weighted average volume (rounded, clamped `5..=100`, mapped to MIDI velocity `1..=127`).
pub fn plan_vst3_drum_export(hits: &[Vst3DrumHit], mode: VelocityExportMode) -> Vst3DrumExportPlan {
    let mut by_pitch: BTreeMap<u8, BTreeMap<u8, Vec<usize>>> = BTreeMap::new();
    let mut pitch_slugs: BTreeMap<u8, String> = BTreeMap::new();

    for (idx, hit) in hits.iter().enumerate() {
        let vol = hit.volume.clamp(5, 100);
        by_pitch.entry(hit.pitch).or_default().entry(vol).or_default().push(idx);
        pitch_slugs.entry(hit.pitch).or_insert_with(|| sanitize_drum_slug(&hit.name, hit.pitch));
    }

    // Disambiguate filename slugs only if two distinct pitches share the exact same sanitized name.
    let mut slug_counts: BTreeMap<String, usize> = BTreeMap::new();
    for slug in pitch_slugs.values() {
        *slug_counts.entry(slug.clone()).or_insert(0) += 1;
    }

    let exact_file_count: usize = by_pitch.values().map(BTreeMap::len).sum();
    let mut jobs = Vec::new();
    let mut assignments = Vec::with_capacity(hits.len());

    for (pitch, volume_groups) in by_pitch {
        let base_slug = &pitch_slugs[&pitch];
        let slug = if slug_counts.get(base_slug).copied().unwrap_or(0) > 1 { format!("{base_slug}-p{pitch}") } else { base_slug.clone() };

        let span = mode.span(pitch, &volume_groups.keys().copied().collect::<Vec<_>>());
        let mut clusters: Vec<Vec<(u8, Vec<usize>)>> = Vec::new();
        for (vol, indices) in volume_groups {
            if let Some(last) = clusters.last_mut()
                && last.first().is_some_and(|(min_vol, _)| vol.saturating_sub(*min_vol) <= span)
            {
                last.push((vol, indices));
            } else {
                clusters.push(vec![(vol, indices)]);
            }
        }

        for cluster in clusters {
            let min_volume = cluster.first().map(|(v, _)| *v).unwrap_or(5);
            let max_volume = cluster.last().map(|(v, _)| *v).unwrap_or(min_volume);
            let mut weighted_sum: u64 = 0;
            let mut hit_count: usize = 0;
            for (vol, indices) in &cluster {
                weighted_sum += u64::from(*vol) * (indices.len() as u64);
                hit_count += indices.len();
            }
            let tier_volume = ((weighted_sum as f64 / hit_count.max(1) as f64).round() as u8).clamp(5, 100);
            let midi_velocity = volume_to_midi_velocity(tier_volume);
            let filename = format!("vst-{slug}-v{tier_volume}.wav");
            let job_index = jobs.len();

            jobs.push(Vst3BounceJob { filename: filename.clone(), pitch, midi_velocity, hit_count, min_volume, max_volume });

            for (_, indices) in cluster {
                for hit_index in indices {
                    let hit = &hits[hit_index];
                    assignments.push(Vst3HitAssignment {
                        hit_index,
                        time_ms: hit.time_ms,
                        pitch: hit.pitch,
                        original_volume: hit.volume,
                        tier_volume,
                        midi_velocity,
                        filename: filename.clone(),
                        job_index,
                    });
                }
            }
        }
    }

    assignments.sort_by_key(|a| a.hit_index);
    let saved_files_vs_exact = exact_file_count.saturating_sub(jobs.len());

    Vst3DrumExportPlan { mode, jobs, assignments, saved_files_vs_exact }
}

/// Errors returned by [`crate::Vst3Manager`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vst3Error {
    /// The isolated `dawsu-vst3-host` sidecar binary is not built or installed yet.
    SidecarNotBuilt { searched: Vec<PathBuf> },
    /// No loaded plug-in instance matches the requested ID.
    PluginNotFound(String),
    /// Scanning a plug-in failed.
    Scan(ScanError),
    /// Communicating with or spawning the sidecar host failed.
    Host(HostError),
    /// Bouncing audio to a WAV file failed.
    Bounce(String),
}

impl fmt::Display for Vst3Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SidecarNotBuilt { searched } => {
                if searched.is_empty() {
                    write!(f, "VST3 host sidecar is not built yet. Build dawsu-vst3-host to use VST3 plug-ins.")
                } else {
                    let paths: Vec<String> = searched.iter().map(|p| p.display().to_string()).collect();
                    write!(f, "VST3 host sidecar is not built yet (looked in: {}).", paths.join(", "))
                }
            }
            Self::PluginNotFound(id) => write!(f, "VST3 plug-in instance '{id}' is not loaded."),
            Self::Scan(err) => write!(f, "{err}"),
            Self::Host(err) => write!(f, "{err}"),
            Self::Bounce(msg) => write!(f, "Failed to bounce WAV: {msg}"),
        }
    }
}

impl std::error::Error for Vst3Error {}

impl From<ScanError> for Vst3Error {
    fn from(err: ScanError) -> Self {
        Self::Scan(err)
    }
}

impl From<HostError> for Vst3Error {
    fn from(err: HostError) -> Self {
        Self::Host(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiered_drum_export_groups_nearby_volumes_with_weighted_average() {
        let volumes = [25_u8, 30, 35, 70, 75, 95, 100];
        let hits: Vec<Vst3DrumHit> =
            volumes.iter().enumerate().map(|(i, &volume)| Vst3DrumHit { time_ms: (i as f64) * 250.0, pitch: 36, volume, name: "Kick".to_string() }).collect();

        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
        assert_eq!(plan.mode, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(plan.jobs.len(), 3);
        assert_eq!(plan.saved_files_vs_exact, 4);
        assert_eq!(plan.assignments.len(), hits.len());

        assert_eq!(
            plan.jobs[0],
            Vst3BounceJob { filename: "vst-kick-v30.wav".to_string(), pitch: 36, midi_velocity: 38, hit_count: 3, min_volume: 25, max_volume: 35 }
        );
        assert_eq!(
            plan.jobs[1],
            Vst3BounceJob { filename: "vst-kick-v73.wav".to_string(), pitch: 36, midi_velocity: 93, hit_count: 2, min_volume: 70, max_volume: 75 }
        );
        assert_eq!(
            plan.jobs[2],
            Vst3BounceJob { filename: "vst-kick-v98.wav".to_string(), pitch: 36, midi_velocity: 124, hit_count: 2, min_volume: 95, max_volume: 100 }
        );

        assert_eq!(plan.assignments[0].filename, "vst-kick-v30.wav");
        assert_eq!(plan.assignments[3].filename, "vst-kick-v73.wav");
        assert_eq!(plan.assignments[6].filename, "vst-kick-v98.wav");

        let weighted_hits = vec![
            Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 60, name: "Kick".into() },
            Vst3DrumHit { time_ms: 100.0, pitch: 36, volume: 80, name: "Kick".into() },
            Vst3DrumHit { time_ms: 200.0, pitch: 36, volume: 80, name: "Kick".into() },
            Vst3DrumHit { time_ms: 300.0, pitch: 36, volume: 80, name: "Kick".into() },
        ];
        let weighted_plan = plan_vst3_drum_export(&weighted_hits, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(weighted_plan.jobs.len(), 1);
        assert_eq!(weighted_plan.jobs[0].filename, "vst-kick-v75.wav");
        assert_eq!(weighted_plan.jobs[0].midi_velocity, 95);
        assert_eq!(weighted_plan.jobs[0].hit_count, 4);
        assert_eq!(weighted_plan.saved_files_vs_exact, 1);
    }

    #[test]
    fn a_drum_with_a_file_limit_keeps_it_and_the_others_follow_the_shared_mode() {
        let hit = |pitch, volume| Vst3DrumHit { time_ms: 0.0, pitch, volume, name: format!("Drum {pitch}") };
        let volumes = [25_u8, 30, 35, 70, 75, 95, 100];
        let hits: Vec<Vst3DrumHit> = [36, 38].iter().flat_map(|&pitch| volumes.iter().map(move |&volume| hit(pitch, volume))).collect();
        let count = |max_interval, limit| {
            let mut files = [0_u8; 128];
            files[38] = limit;
            let plan = plan_vst3_drum_export(&hits, VelocityExportMode::PerDrum { max_interval, files });
            assert_eq!(plan.assignments.len(), hits.len(), "every hit keeps a file");
            [36, 38].map(|pitch| plan.jobs.iter().filter(|job| job.pitch == pitch).count())
        };
        assert_eq!(count(20, 0), [3, 3], "no limit follows the shared mode");
        assert_eq!(count(20, 1), [3, 1]);
        assert_eq!(count(20, 2), [3, 2]);
        assert_eq!(count(20, 5), [3, 4], "5 and 10 apart: no span makes exactly five groups");
        assert_eq!(count(0, 100), [7, 7], "a high limit is one file per strength");
    }

    #[test]
    fn exact_per_volume_creates_one_job_per_distinct_volume() {
        let volumes = [25_u8, 30, 35, 70, 75, 95, 100, 75];
        let hits: Vec<Vst3DrumHit> =
            volumes.iter().enumerate().map(|(i, &volume)| Vst3DrumHit { time_ms: (i as f64) * 125.0, pitch: 38, volume, name: "Snare".to_string() }).collect();

        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::ExactPerVolume);
        assert_eq!(plan.mode, VelocityExportMode::ExactPerVolume);
        assert_eq!(plan.jobs.len(), 7);
        assert_eq!(plan.saved_files_vs_exact, 0);
        assert_eq!(plan.assignments.len(), 8);
        assert_eq!(plan.assignments[4].filename, "vst-snare-v75.wav");
        assert_eq!(plan.assignments[7].filename, "vst-snare-v75.wav");
        assert_eq!(plan.jobs.iter().find(|j| j.filename == "vst-snare-v75.wav").unwrap().hit_count, 2);
    }

    #[test]
    fn different_pitches_never_merge_at_identical_volumes() {
        let hits = vec![
            Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 70, name: "Kick".into() },
            Vst3DrumHit { time_ms: 100.0, pitch: 36, volume: 75, name: "Kick".into() },
            Vst3DrumHit { time_ms: 200.0, pitch: 38, volume: 70, name: "Snare".into() },
            Vst3DrumHit { time_ms: 300.0, pitch: 38, volume: 75, name: "Snare".into() },
        ];

        let plan = plan_vst3_drum_export(&hits, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(plan.jobs.len(), 2);
        assert_eq!(plan.saved_files_vs_exact, 2);
        assert_eq!(plan.jobs[0].pitch, 36);
        assert_eq!(plan.jobs[0].filename, "vst-kick-v73.wav");
        assert_eq!(plan.jobs[1].pitch, 38);
        assert_eq!(plan.jobs[1].filename, "vst-snare-v73.wav");

        let same_name_hits = vec![
            Vst3DrumHit { time_ms: 0.0, pitch: 45, volume: 80, name: "Tom".into() },
            Vst3DrumHit { time_ms: 100.0, pitch: 47, volume: 80, name: "Tom".into() },
        ];
        let same_name_plan = plan_vst3_drum_export(&same_name_hits, VelocityExportMode::Tiered { max_interval: 20 });
        assert_eq!(same_name_plan.jobs.len(), 2);
        assert_ne!(same_name_plan.jobs[0].filename, same_name_plan.jobs[1].filename);
        assert_eq!(same_name_plan.jobs[0].filename, "vst-tom-p45-v80.wav");
        assert_eq!(same_name_plan.jobs[1].filename, "vst-tom-p47-v80.wav");
    }
}
