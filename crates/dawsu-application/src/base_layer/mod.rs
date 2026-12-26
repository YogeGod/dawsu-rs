// `TimeRangeMs` and `BaseRule` are adapted from hitsounds-rs
// (https://github.com/SEApodEErman/hitsounds-rs) at 5dc0850d3480b1e04f636806f78c5d7b850aee2b:
//   crates/hs-core/src/diff.rs (TimeRange, Override)
// Copyright (c) 2026 hitsounds-rs contributors. Licensed under the MIT Licence; see THIRD-PARTY-NOTICES.md.

mod apply;
mod ops;
mod rules;
mod scan;
mod store;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_m3;
mod track;

pub(crate) use apply::SharedBaseApplyAllJobOutput;
pub use rules::apply_base_rules;
#[cfg(test)]
pub(crate) use rules::snapshot_moments;
pub use rules::{GuideObject, GuideObjectKind};
pub(crate) use scan::SharedBaseScanJobs;
pub(crate) use store::BaseLayerCache;
#[cfg(test)]
pub(crate) use store::storage_path;
pub(crate) use store::{folder_storage_path, parse_base, rename_difficulty};

use crate::Document;
use crate::project::path_digest;
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const SHARED_BASE_VERSION: u32 = 1;
pub const DEFAULT_LENIENCY_MS: f64 = 5.0;
pub const MAX_LENIENCY_MS: f64 = 50.0;

pub(super) type ResolvedBaseHit = (dawsu_foundation::SampleIdentity, i32);
pub(super) type BestBaseMomentMatch = (dawsu_hitsounding::MomentId, f64, i64, i64, Vec<ResolvedBaseHit>);
pub(super) type PlannedBaseMoment = (dawsu_hitsounding::MomentId, i64, i64, Vec<ResolvedBaseHit>);

/// Inclusive time range in milliseconds for a per-difficulty Shared Base lane rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRangeMs {
    pub start_ms: i64,
    pub end_ms: i64,
}

impl TimeRangeMs {
    pub fn contains(self, time_ms: i64) -> bool {
        let (lo, hi) = if self.start_ms <= self.end_ms { (self.start_ms, self.end_ms) } else { (self.end_ms, self.start_ms) };
        (lo..=hi).contains(&time_ms)
    }
}

/// Non-destructive per-difficulty rule applied on top of the Shared Base score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BaseRule {
    /// Hide a lane in this difficulty, optionally only inside `range`.
    MuteLane {
        lane: String,
        #[serde(default)]
        range: Option<TimeRangeMs>,
    },
    /// Replace `from` with `to` in this difficulty, optionally only inside `range`.
    ReplaceLane {
        from: String,
        to: String,
        #[serde(default)]
        range: Option<TimeRangeMs>,
    },
    /// Add a difficulty-only hit on `lane` at `time_ms`.
    AddHit {
        lane: String,
        #[serde(rename = "timeMs", alias = "time_ms")]
        time_ms: i64,
        volume: u8,
    },
    /// Remove a Shared Base hit on `lane` at `time_ms` in this difficulty only.
    RemoveHit {
        lane: String,
        #[serde(rename = "timeMs", alias = "time_ms")]
        time_ms: i64,
    },
    /// Override a slider body's sample set and whistle in this difficulty.
    SliderBody {
        #[serde(rename = "sliderTimeMs", alias = "slider_time_ms")]
        slider_time_ms: i64,
        #[serde(rename = "sampleSet", alias = "sample_set")]
        sample_set: String,
        whistle: bool,
    },
}

/// Live projection summary for one difficulty tab inside the open mapset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffProjectionTab {
    pub file: String,
    pub path: String,
    pub version: String,
    pub matched: usize,
    pub empty: usize,
    pub orphaned: usize,
    pub rule_count: usize,
    pub is_active: bool,
    pub has_volume_envelope: bool,
    #[serde(default)]
    pub loading: bool,
}

/// Outcome of relinking a moved mapset folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelinkMapsetResult {
    pub old_path: String,
    pub new_path: String,
    pub migrated_base: bool,
    pub migrated_project: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedBaseLayer {
    pub version: u32,
    pub enabled: bool,
    pub source_difficulty: Option<String>,
    pub moments: Vec<BaseMoment>,
    #[serde(default)]
    pub overrides_by_diff: BTreeMap<String, BTreeSet<i64>>,
    /// Per-difficulty named lane/range rules applied non-destructively over `moments`.
    #[serde(default)]
    pub rules_by_diff: BTreeMap<String, Vec<BaseRule>>,
    /// Shared green-line-only master volume envelope for the mapset.
    #[serde(default)]
    pub volume_envelope: VolumeEnvelope,
    /// Optional per-difficulty green-line-only volume envelopes overriding `volume_envelope`.
    #[serde(default)]
    pub volume_envelopes_by_diff: BTreeMap<String, VolumeEnvelope>,
}

impl Default for SharedBaseLayer {
    fn default() -> Self {
        Self {
            version: SHARED_BASE_VERSION,
            enabled: false,
            source_difficulty: None,
            moments: Vec::new(),
            overrides_by_diff: BTreeMap::new(),
            rules_by_diff: BTreeMap::new(),
            volume_envelope: VolumeEnvelope::default(),
            volume_envelopes_by_diff: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseMoment {
    pub time_ms: i64,
    pub hits: Vec<BaseHit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseHit {
    pub sample: String,
    pub volume: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBaseStatus {
    pub enabled: bool,
    pub has_base: bool,
    pub source_difficulty: Option<String>,
    pub base_moment_count: usize,
    pub current_diff_overrides: usize,
    pub current_diff_inherited: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBaseApplyResult {
    pub applied_moments: usize,
    pub skipped_overrides: usize,
    pub unmatched_base_moments: usize,
    pub status: SharedBaseStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBaseApplyAllResult {
    pub updated_diffs: usize,
    pub skipped_diffs: usize,
    pub total_applied_moments: usize,
    pub total_skipped_overrides: usize,
    pub failed_diffs: Vec<String>,
    pub status: SharedBaseStatus,
}

pub(crate) type MomentSnapshot = BTreeMap<i64, Vec<(String, i32)>>;

pub(crate) struct BaseLayerTrack {
    pub path: PathBuf,
    pub version: u64,
    pub snapshot: MomentSnapshot,
    /// The Shared Base file lacks a change by hand, and `snapshot` is from before it.
    pub owed: bool,
}

/// When a change that the Shared Base file lacks is written again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owed {
    /// With the next edit, unless another program still holds the file.
    NextEdit,
    /// Now, unless another program still holds the file.
    Now,
    /// Now, and it waits for the file.
    Wait,
}

#[derive(Default)]
pub(crate) struct SharedBaseRuntime {
    pub track: Option<BaseLayerTrack>,
    pub cache: BaseLayerCache,
    pub guide: crate::guide::GuideState,
    pub merges_cache: std::sync::Mutex<Option<(u64, u64, Vec<dawsu_hitsounding::SetMergeInfo>)>>,
}

pub(super) fn clamp_leniency(leniency_ms: f64) -> f64 {
    if leniency_ms.is_finite() { leniency_ms.clamp(0.0, MAX_LENIENCY_MS) } else { DEFAULT_LENIENCY_MS }
}

pub(super) fn canonical_mapset_folder(map_path: &Path) -> Result<PathBuf, String> {
    let parent = map_path.parent().ok_or_else(|| "Missing mapset folder.".to_string())?;
    Ok(parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf()))
}

pub(super) fn mapset_base_digest(folder: &Path) -> String {
    path_digest(folder)
}

pub(super) fn diff_key(document: &Document) -> String {
    document
        .path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| document.version().to_ascii_lowercase())
}

pub(super) fn diff_label(document: &Document) -> String {
    let version = document.version();
    if !version.trim().is_empty() {
        return version;
    }
    document.path.file_stem().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| "Current difficulty".to_string())
}
