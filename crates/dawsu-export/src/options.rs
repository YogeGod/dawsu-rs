// `ExportWriteMode` is adapted from hitsounds-rs
// (https://github.com/SEApodEErman/hitsounds-rs) at 5dc0850d3480b1e04f636806f78c5d7b850aee2b:
//   crates/hs-core/src/project.rs (WriteMode)
// Copyright (c) 2026 hitsounds-rs contributors. Licensed under the MIT Licence; see THIRD-PARTY-NOTICES.md.

//! Pure export option and session-choice DTOs shared between Layer 4 `dawsu-export` and
//! Layer 6 `dawsu-application`.

use crate::{CopySwitches, MixFormat};
use dawsu_hitsounding::copy::own_changes::Key;
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyOptions, FallbackSound, SliderEndMuteOptions};
use dawsu_hitsounding::index_packing::AdditionOnlyNormal;
use dawsu_hitsounding::tick_render::TickPolicy;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

/// Where Export writes output files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportWriteMode {
    /// Write straight into the mapset's `.osu` difficulties with automatic backups (default).
    #[default]
    Direct,
    /// Write an isolated folder containing the song, generated samples, and hitsound-only `.osu`
    /// difficulties without touching the real mapset folder at all.
    HitsoundOnly,
    /// Pack the whole mapset with the new hitsounds into one `.osz`, without touching the mapset
    /// folder. Never kept with a map (`kept`): older builds cannot read it.
    Osz,
}

impl ExportWriteMode {
    /// What a map's `ExportChoices` keep of this choice: `Osz` leaves the one kept `before`, so it
    /// never turns a hitsound-only map into one that Export on Save writes into.
    pub fn kept(self, before: Self) -> Self {
        if self == Self::Osz { before } else { self }
    }
}

/// How unchanged single custom samples are written compared to newly mixed samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SingleSampleFormat {
    /// Keep unchanged single `.wav`/`.ogg` source files byte-identical (pass-through).
    #[default]
    Source,
    /// Re-encode single samples using the chosen `MixFormat` (16-bit WAV, 32-bit float, or Ogg).
    MatchMixFormat,
}

/// What happens to the mapper's own hitsounds in the targets, for one Export. Never saved: what the
/// Export wrote says it the next time. Without a choice, changes since the last Export stay, and the
/// first Export into a difficulty replaces its hitsounds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnChoices {
    /// Difficulties that keep all their hitsounds in the first Export.
    pub keep_all: BTreeSet<PathBuf>,
    /// Difficulties that give up every change.
    pub drop_all: BTreeSet<PathBuf>,
    /// Single changes that are given up.
    pub drop: BTreeMap<PathBuf, BTreeSet<Key>>,
    /// Leaves out a difficulty with hitsounds that no Export is known for. A Save cannot ask.
    pub skip_unknown: bool,
}

/// What the Export window asks to write: "Into the mapset" (Direct Copy/Generate) or an isolated
/// standalone Hitsound-only folder outside the mapset.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub targets: Vec<PathBuf>,
    pub copy: CopyOptions,
    /// Also write the base hitsound difficulty, as Generate does.
    pub base: bool,
    /// Generate's slider slide, whistle and tick audio, for the base difficulty.
    pub slider_audio: bool,
    /// Opt-in: auto-fix osu! RC health issues (late impact, <25 ms, <1024 B, bloated silence)
    /// on newly rendered/staged mixes. Default `false` preserves exact raw PCM output.
    pub auto_fix_staged_mixes: bool,
    /// Audio format for generated/copied hitsound mix files.
    pub mix_format: MixFormat,
    /// Direct mapset write (with backups), isolated standalone hitsound-only folder, or one `.osz`.
    pub write_mode: ExportWriteMode,
    /// Optional explicit directory for `ExportWriteMode::HitsoundOnly`.
    pub hitsound_only_dir: Option<PathBuf>,
    /// Keep unchanged single custom samples byte-identical (`Source`) or re-encode to `mix_format`.
    pub single_format: SingleSampleFormat,
    /// What hitnormal accompanies addition-only moments (whistle/finish/clap without a normal).
    pub addition_only_normal: AdditionOnlyNormal,
    /// Whether unmatched slider ticks are ignored or rendered as short green-line `slidertick` samples.
    pub tick_policy: TickPolicy,
    /// Allow repeat exports to allocate new custom indices when new mixes appear.
    pub allow_schema_growth: bool,
    /// Automatically archive stale dawsu!-created sample mixes on repeat direct exports.
    pub auto_cleanup_stale: bool,
    /// Opt-in: allow cleanup to also archive existing mapper-owned unused samples (with backup first).
    pub take_over_samples: bool,
    /// Apply the mapset's or difficulty's green-line-only master volume envelope during export.
    pub apply_volume_envelope: bool,
    /// What happens to the mapper's own hitsounds in the targets.
    pub own: OwnChoices,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            copy: CopyOptions::default(),
            base: false,
            slider_audio: false,
            auto_fix_staged_mixes: false,
            mix_format: MixFormat::default(),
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
        }
    }
}

/// What the Export window last chose for a map, kept with the session. Older builds ignore it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportChoices {
    /// File names of the difficulties left out; every other one is written into.
    pub left_out: Vec<String>,
    /// Match within, in ms.
    pub match_within: f64,
    pub copy_volumes: bool,
    /// Also write the base hitsound difficulty. Choices saved before it existed read as off.
    #[serde(default)]
    pub base: bool,
    #[serde(default)]
    pub slider_audio: bool,
    /// Use "later moment wins" instead of the default Merge/Union for nearby source hits.
    #[serde(default)]
    pub later_wins: bool,
    /// Audio format for generated/copied hitsound mix files. Choices saved before it existed read as 16-bit WAV.
    #[serde(default)]
    pub mix_format: MixFormat,
    /// Automatic slider-end (and optional spinner-end) muting choices.
    #[serde(default)]
    pub slider_end_mute: SliderEndMuteOptions,
    /// Optional fallback sound for unmatched target gameplay object edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_sound: Option<FallbackSound>,
    #[serde(default)]
    pub auto_fix_staged_mixes: bool,
    #[serde(default)]
    pub write_mode: ExportWriteMode,
    #[serde(default)]
    pub single_format: SingleSampleFormat,
    #[serde(default)]
    pub addition_only_normal: AdditionOnlyNormal,
    #[serde(default)]
    pub tick_policy: TickPolicy,
    #[serde(default = "default_true")]
    pub allow_schema_growth: bool,
    #[serde(default = "default_true")]
    pub auto_cleanup_stale: bool,
    #[serde(default)]
    pub take_over_samples: bool,
    #[serde(default = "default_true")]
    pub apply_volume_envelope: bool,
    /// The switches that came from Copy. An older dawsu! ignores and drops them.
    #[serde(default, skip_serializing_if = "CopySwitches::is_default")]
    pub switches: CopySwitches,
    /// A Save by hand also runs this Export (the menu beside Save). Off for older maps.
    /// Read [`ExportChoices::runs_on_save`] instead.
    #[serde(default)]
    pub on_save: bool,
    /// The same while one of `switches` is not as usual. An older dawsu! would export without them, so
    /// it must find `on_save` off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_save_with_switches: bool,
}

/// Copy's part of an Export, for the window and for "Also export".
pub fn copy_options(
    match_within: f64,
    later_wins: bool,
    copy_volumes: bool,
    slider_end_mute: &SliderEndMuteOptions,
    fallback_sound: Option<FallbackSound>,
    switches: &CopySwitches,
) -> CopyOptions {
    switches.apply(CopyOptions {
        leniency: match_within,
        collision_policy: if later_wins { CopyCollisionPolicy::LaterWins } else { CopyCollisionPolicy::Merge },
        copy_volumes,
        slider_end_mute: slider_end_mute.clone(),
        fallback_sound: fallback_sound.map(|sound| FallbackSound { volume: sound.clamped_volume(), ..sound }),
        ..CopyOptions::default()
    })
}

impl ExportChoices {
    /// Whether a Save by hand also runs this Export.
    pub fn runs_on_save(&self) -> bool {
        self.on_save || self.on_save_with_switches
    }

    pub fn set_runs_on_save(&mut self, on: bool) {
        let usual = self.switches.is_default();
        (self.on_save, self.on_save_with_switches) = (on && usual, on && !usual);
    }

    /// The Export these choices ask for, into `others`: the map's other difficulties.
    pub fn options(&self, others: Vec<PathBuf>) -> ExportOptions {
        let left_out = |path: &PathBuf| path.file_name().is_some_and(|name| self.left_out.iter().any(|left| *left == name.to_string_lossy()));
        ExportOptions {
            targets: others.into_iter().filter(|path| !left_out(path)).collect(),
            copy: copy_options(self.match_within, self.later_wins, self.copy_volumes, &self.slider_end_mute, self.fallback_sound, &self.switches),
            base: self.base,
            slider_audio: self.slider_audio,
            auto_fix_staged_mixes: self.auto_fix_staged_mixes,
            mix_format: self.mix_format,
            write_mode: self.write_mode,
            hitsound_only_dir: None,
            single_format: self.single_format,
            addition_only_normal: self.addition_only_normal,
            tick_policy: self.tick_policy,
            allow_schema_growth: self.allow_schema_growth,
            auto_cleanup_stale: self.auto_cleanup_stale,
            take_over_samples: self.take_over_samples,
            apply_volume_envelope: self.apply_volume_envelope,
            own: OwnChoices::default(),
        }
    }
}

impl Default for ExportChoices {
    fn default() -> Self {
        Self {
            left_out: Vec::new(),
            match_within: 5.0,
            copy_volumes: true,
            base: false,
            slider_audio: false,
            later_wins: false,
            mix_format: MixFormat::Wav16,
            slider_end_mute: SliderEndMuteOptions::default(),
            fallback_sound: None,
            auto_fix_staged_mixes: false,
            write_mode: ExportWriteMode::Direct,
            single_format: SingleSampleFormat::Source,
            addition_only_normal: AdditionOnlyNormal::Silent,
            tick_policy: TickPolicy::Ignore,
            allow_schema_growth: true,
            auto_cleanup_stale: true,
            take_over_samples: false,
            apply_volume_envelope: true,
            switches: CopySwitches::default(),
            on_save: false,
            on_save_with_switches: false,
        }
    }
}

/// Which window a preview belongs to, so main never shows it as its own review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewOrigin {
    Export,
}
