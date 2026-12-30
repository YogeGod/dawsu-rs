//! The choices of the Export window, and what they ask the application for.

use dawsu_application::{AdditionOnlyNormal, ExportChoices, ExportOptions, ExportWriteMode, MixFormat, OwnChoices, SingleSampleFormat, TickPolicy};
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyOptions, FallbackSound, SliderEndMuteOptions};
use std::path::PathBuf;

/// What the mapper chose in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub left_out: Vec<String>,
    pub match_within: f64,
    pub copy_volumes: bool,
    pub later_wins: bool,
    pub base: bool,
    pub slider_audio: bool,
    pub mix_format: MixFormat,
    pub slider_end_mute: SliderEndMuteOptions,
    /// The hitsound an object no source hit matched takes (`fallbackSound`), off when none.
    pub fallback_sound: Option<FallbackSound>,
    pub auto_fix_staged_mixes: bool,
    pub write_mode: ExportWriteMode,
    pub hitsound_only_dir: Option<PathBuf>,
    pub single_format: SingleSampleFormat,
    pub addition_only_normal: AdditionOnlyNormal,
    pub tick_policy: TickPolicy,
    pub allow_schema_growth: bool,
    pub auto_cleanup_stale: bool,
    pub take_over_samples: bool,
    pub apply_volume_envelope: bool,
    /// For the next Export only.
    pub own: OwnChoices,
    /// Only the hits between the ruler's markers. For the next Export only.
    pub cycle: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            left_out: Vec::new(),
            match_within: 5.0,
            copy_volumes: true,
            later_wins: false,
            base: false,
            slider_audio: false,
            mix_format: MixFormat::Wav16,
            slider_end_mute: SliderEndMuteOptions::default(),
            fallback_sound: None,
            auto_fix_staged_mixes: false,
            write_mode: ExportWriteMode::Direct,
            hitsound_only_dir: None,
            single_format: SingleSampleFormat::Source,
            addition_only_normal: AdditionOnlyNormal::Silent,
            tick_policy: TickPolicy::Ignore,
            allow_schema_growth: true,
            auto_cleanup_stale: true,
            take_over_samples: false,
            apply_volume_envelope: true,
            own: OwnChoices::default(),
            cycle: false,
        }
    }
}

impl From<ExportChoices> for Choices {
    /// The choices kept with the map.
    fn from(c: ExportChoices) -> Self {
        Choices {
            left_out: c.left_out,
            match_within: c.match_within,
            copy_volumes: c.copy_volumes,
            later_wins: c.later_wins,
            base: c.base,
            slider_audio: c.slider_audio,
            mix_format: c.mix_format,
            slider_end_mute: c.slider_end_mute,
            fallback_sound: c.fallback_sound,
            auto_fix_staged_mixes: c.auto_fix_staged_mixes,
            write_mode: c.write_mode,
            hitsound_only_dir: None,
            single_format: c.single_format,
            addition_only_normal: c.addition_only_normal,
            tick_policy: c.tick_policy,
            allow_schema_growth: c.allow_schema_growth,
            auto_cleanup_stale: c.auto_cleanup_stale,
            take_over_samples: c.take_over_samples,
            apply_volume_envelope: c.apply_volume_envelope,
            own: OwnChoices::default(),
            cycle: false,
        }
    }
}

/// The sound of objects without a hit plays at 5 to 100 %.
pub fn clamp_fallback_volume(volume: i32) -> i32 {
    volume.clamp(5, 100)
}

/// The beat snaps slider ends are muted on.
pub const DIVISOR_PRESETS: [(&str, &[u32]); 6] = [
    ("Any beat", &[]),
    ("Off-beat (not 1/1)", &[2, 4, 3, 8, 6, 16, 12]),
    ("1/2 beats", &[2]),
    ("1/4 beats", &[4]),
    ("1/3 beats", &[3]),
    ("1/2 & 1/4", &[2, 4]),
];

/// The name of a divisor list, Any beat for one that has none.
pub fn divisor_preset(divisors: &[u32]) -> &'static str {
    DIVISOR_PRESETS.iter().find(|(_, d)| *d == divisors).map_or(DIVISOR_PRESETS[0].0, |(name, _)| name)
}

/// Match hits within: 0 to 1000 ms.
pub fn match_within_valid(ms: f64) -> bool {
    ms.is_finite() && (0.0..=1000.0).contains(&ms)
}

/// The shortest slider whose end is muted: 0 to 64 beats.
pub fn min_beats_valid(beats: f64) -> bool {
    beats.is_finite() && (0.0..=64.0).contains(&beats)
}

pub(super) fn valid(choices: &Choices) -> bool {
    match_within_valid(choices.match_within) && (!choices.slider_end_mute.enabled || min_beats_valid(choices.slider_end_mute.min_beats))
}

/// The difficulties that are switched on.
pub fn included_targets(targets: &[PathBuf], choices: &Choices) -> Vec<PathBuf> {
    targets.iter().filter(|t| !t.file_name().is_some_and(|n| choices.left_out.iter().any(|l| *l == n.to_string_lossy()))).cloned().collect()
}

/// Copy's part of the choices.
pub fn copy_options(choices: &Choices) -> CopyOptions {
    CopyOptions {
        leniency: choices.match_within,
        collision_policy: if choices.later_wins { CopyCollisionPolicy::LaterWins } else { CopyCollisionPolicy::Merge },
        copy_volumes: choices.copy_volumes,
        slider_end_mute: choices.slider_end_mute.clone(),
        fallback_sound: choices.fallback_sound.map(|f| FallbackSound { volume: clamp_fallback_volume(f.volume), ..f }),
        ..CopyOptions::default()
    }
}

/// What the check and the write are asked for. With a `range`, what works on the whole map stays off.
pub fn options(choices: &Choices, targets: &[PathBuf], range: Option<(f64, f64)>) -> ExportOptions {
    let whole = range.is_none();
    ExportOptions {
        targets: included_targets(targets, choices),
        copy: CopyOptions { range, ..copy_options(choices) },
        base: whole && choices.base,
        slider_audio: whole && choices.slider_audio,
        auto_fix_staged_mixes: choices.auto_fix_staged_mixes,
        mix_format: choices.mix_format,
        write_mode: choices.write_mode,
        hitsound_only_dir: if choices.write_mode == ExportWriteMode::HitsoundOnly { choices.hitsound_only_dir.clone() } else { None },
        single_format: choices.single_format,
        addition_only_normal: choices.addition_only_normal,
        tick_policy: if whole { choices.tick_policy } else { TickPolicy::Ignore },
        allow_schema_growth: choices.allow_schema_growth,
        auto_cleanup_stale: whole && choices.auto_cleanup_stale,
        take_over_samples: whole && choices.take_over_samples,
        apply_volume_envelope: whole && choices.apply_volume_envelope,
        own: choices.own.clone(),
    }
}
