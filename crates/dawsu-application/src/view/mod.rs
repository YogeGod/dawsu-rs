//! The editor's view snapshot: every value a frontend draws from, built from [`Application`].
//! Moved here from the Tauri app (rust/MAP.md W0-2) so the native egui app reads the same data.

mod scene;
mod snapshots;

pub use crate::presentation::musical_position_text;
pub use scene::{
    SceneBookmark, SceneEditorBarSection, SceneHit, SceneHitView, SceneLane, SceneLaneLayout, SceneMomentEntry, SceneMoments, SceneSnapshot, SceneTimeSignature,
};
pub use snapshots::{
    DrumVstSnapshot, OutputProblemSnapshot, OutputReviewSnapshot, PanelsSnapshot, PeaksSnapshot, PlannedFileSnapshot, RecentMetaSnapshot,
    RecoveryOfferSnapshot, RecoverySnapshot, SoundSetPromptSnapshot, ViewResponse, ViewSnapshot, ViewTickSnapshot, cached_recent_meta, recent_osu_meta,
    resolve_mapset_background_path, snapshot_with_static,
};

use crate::Application;

pub fn snapshot_view(app: &Application, include_scene: bool) -> ViewSnapshot {
    snapshot_with_static(app, include_scene, true)
}

/// Builds only the [`SceneSnapshot`] without allocating the rest of [`ViewSnapshot`].
pub fn snapshot_scene(app: &Application, include_static: bool) -> Option<SceneSnapshot> {
    scene::build_scene(app, include_static, include_static, true)
}

/// Fast native desktop scene projection: includes timing `sections` (used by Keysounds),
/// uses cached `hs_difficulties` (zero sibling `.osu` disk I/O), and skips unused legacy
/// `combos`/`gameplay` overlays and the rest of [`ViewSnapshot`].
pub fn snapshot_native_scene(app: &Application) -> Option<SceneSnapshot> {
    scene::build_scene(app, true, false, false)
}
