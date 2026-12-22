//! Layer 4 VST3 plug-in manager, single-pick scan cache, instance-owned plug-in warning queue,
//! offline drum/MIDI bounce engine, and per-map Mixer FX insert/PDC manager.

pub mod manager;
pub mod mixer_fx;
mod mixer_fx_ops;
mod mixer_fx_types;
pub mod offline;
pub mod pick;
pub mod shm_fx;
pub mod types;
pub mod warnings;

pub use dawsu_audio_instruments::scanner::{
    BlacklistEntry, InstalledVst3, ScanError, Vst3Blacklist, Vst3PluginInfo, default_vst3_dirs, discover_vst3_paths_in, list_installed_vst3,
    list_installed_vst3_in, resolve_vst3_binary, scan_plugin, try_scan_moduleinfo, uids_equivalent,
};
pub use manager::Vst3Manager;
pub use mixer_fx::{
    AbBank, AvailableEffectView, FxSlotConfig, FxSlotView, MAX_INSERTS_PER_STRIP, MAX_MIXER_FX_UNDO, MixerFxManager, MixerFxMutation, MixerFxSession,
    MixerFxSnapshot, available_effects_from, normalize_strip_key,
};
#[cfg(any(test, feature = "mock-host"))]
pub use offline::execute_vst3_drum_export_with;
pub use offline::{OfflineRenderer, execute_vst3_drum_export_with_options, render_midi_batches_standalone, run_offline_drum_export, scan_dirs_with_blacklist};
pub use pick::{SCAN_CACHE_FILE, Vst3PickDone, Vst3PickFor};
#[cfg(any(test, feature = "mock-host"))]
pub use shm_fx::TestEffectHost;
pub use shm_fx::{FxSlotRuntime, SpawnEffectParams, SpawnedEffectResult, SpawnedSlotOutcome, spawn_effect_session};
pub use types::{
    AUTO_TRIM_MINUS_60_DBFS, BounceCancelToken, BounceFormat, BounceOptions, BounceOutput, LoadedPluginSummary, MidiPreviewNote, PluginRole, ScanSkip,
    VelocityExportMode, Vst3BounceJob, Vst3DrumExportPlan, Vst3DrumHit, Vst3Error, Vst3HitAssignment, Vst3RenderTarget, Vst3ScanReport, plan_vst3_drum_export,
};
pub use warnings::{PluginWarningQueue, SilenceCheck};
