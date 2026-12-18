//! The editor's view snapshot: scene and output review snapshots built from [`Application`].

mod scene;
mod snapshots;

pub use scene::{
    SceneBookmark, SceneEditorBarSection, SceneHit, SceneHitView, SceneLane, SceneLaneLayout, SceneMomentEntry, SceneMoments, SceneSnapshot, SceneTimeSignature,
};
pub use snapshots::{OutputReviewSnapshot, PlannedFileSnapshot, resolve_mapset_background_path, snapshot_output_review};

use crate::Application;

/// Builds a [`SceneSnapshot`], optionally including static overlays and timing sections.
pub fn snapshot_scene(app: &Application, include_static: bool) -> Option<SceneSnapshot> {
    scene::build_scene(app, include_static, include_static, true)
}

/// Fast native desktop scene projection: includes timing `sections` (used by Keysounds),
/// uses cached `hs_difficulties` (zero sibling `.osu` disk I/O), and skips unused legacy
/// `combos`/`gameplay` overlays.
pub fn snapshot_native_scene(app: &Application) -> Option<SceneSnapshot> {
    scene::build_scene(app, true, false, false)
}
