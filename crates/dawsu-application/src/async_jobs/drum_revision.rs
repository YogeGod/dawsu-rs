use crate::Application;
use dawsu_foundation::SampleIdentity;
use std::collections::{HashMap, HashSet};

/// The inputs a delayed result belongs to. Transport and selection changes
/// alone do not invalidate a render.
#[derive(Clone, PartialEq)]
pub(super) struct DrumRevision {
    generation: u64,
    history: u64,
    pending: u64,
    map: Option<String>,
    instance: String,
    enabled: bool,
    routes: HashMap<SampleIdentity, u8>,
    muted: HashSet<SampleIdentity>,
    choke: [u8; 128],
    state: Option<String>,
}

impl DrumRevision {
    pub(super) fn capture(app: &Application) -> Option<Box<Self>> {
        let doc = app.document()?;
        let vst = app.plugins.drum_vst.as_ref()?;
        Some(Box::new(Self {
            generation: app.document_generation(),
            history: doc.composer.history.version(),
            pending: doc.pending.revision(),
            map: doc.drum_map_json.clone(),
            instance: vst.instance_id.clone(),
            enabled: vst.is_enabled(),
            routes: vst.routed_notes().clone(),
            muted: vst.muted_vst_lanes().clone(),
            choke: vst.choke_snapshot(),
            state: app.cached_drum_vst_state_b64().map(str::to_owned),
        }))
    }
}
