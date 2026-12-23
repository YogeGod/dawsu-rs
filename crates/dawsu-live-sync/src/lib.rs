//! Layer 4 `osu!stable` Editor Live Sync engine.
//!
//! Reads `osu!stable` editor telemetry directly at 120 Hz on Windows (read-only memory access)
//! with automatic fallback to a local `tosu` WebSocket server on `127.0.0.1`, filters transport
//! telemetry with a 2nd-order critically damped leader PLL, performs 3-way hitsound diff-merge
//! against on-disk `.osu` saves, and builds validated `osu://edit/` outbound seek/selection URIs.

pub mod aob;
pub mod clock_lock;
pub mod diff_merge;
pub mod editor_mem;
pub mod outbound;
pub mod protocol;
pub mod source;
pub mod stable_reader;
pub mod ws_client;

pub use clock_lock::{ClockLock, LeaderStep, SyncAction, TransportState, snap_osu_rate};
pub use diff_merge::{
    ExternalMomentEdit, MomentHitsSnapshot, SyncConflict, ThreeWayMergeResult, apply_conflict_resolution, apply_merge_edits, apply_merge_to_hitsounds,
    compute_three_way_merge,
};
pub use editor_mem::{
    LiveEdgeSound, LiveEditorDiff, LiveEditorTracker, LiveHitObject, LiveObjectHitsoundDelta, LiveObjectKind, LiveSelectionSnapshot, OSU_BEAT_DIVISORS,
    valid_osu_beat_divisor, validate_osu_sample_set,
};
pub use outbound::{
    MAX_OSU_EDIT_MS, MAX_OSU_EDIT_SELECTION_COMBOS, OUTBOUND_ECHO_SUPPRESS_NS, OUTBOUND_PLAY_SUPPRESS_NS, command_targets_osu_stable, extract_executable_path,
    format_osu_edit_selection_uri, format_osu_edit_uri,
};
pub use protocol::{
    DEFAULT_TOSU_PORT, ExternalHitDelta, LiveSyncConfig, LiveSyncStatus, ProtocolError, SyncAudioRouting, SyncDirection, TelemetrySource, TosuClientKind,
    TosuSnapshot, parse_precise_json, parse_v2_json, validate_songs_beatmap_path,
};
pub use source::{LiveSyncEvent, LiveSyncSource};
pub use stable_reader::{DirectEvent, DirectOsuReader};
pub use ws_client::{Endpoint, LiveSyncClient, WakeCallback, WsEvent};
