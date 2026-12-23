//! Mixer FX configuration, session persistence DTOs, snapshot views, and strip-key normalization.

use crate::manager::Vst3Manager;
use dawsu_hitsounding::rules::{lane_identity, project_lane_key};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const MAX_INSERTS_PER_STRIP: usize = 8;
pub const MAX_MIXER_FX_UNDO: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbBank {
    #[default]
    A,
    B,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FxSlotConfig {
    pub slot_id: String,
    pub plugin_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_uid: Option<String>,
    pub name: String,
    #[serde(default)]
    pub bypassed: bool,
    #[serde(default = "default_wet_dry")]
    pub wet_dry: f32,
    #[serde(default)]
    pub active_bank: AbBank,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_a_b64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_b_b64: Option<String>,
    #[serde(default)]
    pub pinned: bool,
}

impl FxSlotConfig {
    /// The saved settings of the bank in use.
    pub fn active_state(&self) -> Option<&str> {
        match self.active_bank {
            AbBank::A => self.state_a_b64.as_deref(),
            AbBank::B => self.state_b_b64.as_deref().or(self.state_a_b64.as_deref()),
        }
    }
}

fn default_wet_dry() -> f32 {
    1.0
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerFxSession {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub strips: BTreeMap<String, Vec<FxSlotConfig>>,
}

impl MixerFxSession {
    pub fn is_empty(&self) -> bool {
        self.strips.values().all(Vec::is_empty)
    }

    pub(crate) fn normalize(&mut self) {
        self.strips.retain(|key, slots| normalize_strip_key(key).is_some() && !slots.is_empty());
        for slots in self.strips.values_mut() {
            slots.truncate(MAX_INSERTS_PER_STRIP);
            for slot in slots {
                slot.wet_dry = if slot.wet_dry.is_finite() { slot.wet_dry.clamp(0.0, 1.0) } else { 1.0 };
            }
        }
    }
}

pub fn available_effects_from(vst3: &Vst3Manager) -> Vec<AvailableEffectView> {
    vst3.scanned_plugins()
        .iter()
        .filter(|info| info.is_effect)
        .map(|info| AvailableEffectView {
            name: info.name.clone(),
            vendor: info.vendor.clone(),
            uid: Some(info.uid.clone()),
            path: info.path.clone(),
            category: if info.is_instrument { "Instrument|Fx".to_string() } else { "Fx".to_string() },
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableEffectView {
    pub name: String,
    pub vendor: String,
    pub uid: Option<String>,
    pub path: PathBuf,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxSlotView {
    pub slot_id: String,
    pub plugin_path: String,
    pub plugin_uid: Option<String>,
    pub name: String,
    pub bypassed: bool,
    pub wet_dry: f32,
    pub active_bank: AbBank,
    pub has_state_a: bool,
    pub has_state_b: bool,
    pub pinned: bool,
    pub editor_open: bool,
    pub alive: bool,
    pub available: bool,
    pub latency_samples: u32,
    pub late_blocks: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerFxSnapshot {
    pub revision: u64,
    pub total_pdc_samples: u32,
    pub sample_rate: u32,
    pub can_undo: bool,
    pub can_redo: bool,
    pub sidecar_available: bool,
    pub available_effects: Vec<AvailableEffectView>,
    pub strips: BTreeMap<String, Vec<FxSlotView>>,
}

/// Side-effect instructions returned by pure [`crate::MixerFxManager`] mutations so the coordinator
/// can push the rebuilt audio graph BEFORE unloading stale sidecars, then resync cues and persist.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MixerFxMutation {
    pub changed: bool,
    pub rebuild_graph: bool,
    pub resync_cues: bool,
    pub unload_after_graph: Vec<String>,
}

pub fn normalize_strip_key(strip: &str) -> Option<String> {
    let trimmed = strip.trim();
    match trimmed {
        "song" | "hitsounds" | "master" => Some(trimmed.to_string()),
        _ => {
            let rest = trimmed.strip_prefix("lane:")?;
            let id = lane_identity(rest)?;
            Some(format!("lane:{}", project_lane_key(&id)))
        }
    }
}
