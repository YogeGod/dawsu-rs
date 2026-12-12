//! Sound sets around `.dawsuset` files (F056-F058): the hitsound library's "Sound sets" folder and
//! its index, Save selection as sound set, the per-mapset snapshot record (a set's samples are
//! copied into the mapset as one snapshot) and the link record of placed sets. The `.dawsuset`
//! model, snapshot planning and placement maths are `dawsu_hitsounding::sound_sets`; dawsu-application
//! keeps the glue that touches its state, undo, pending files and view revision.

pub mod library;
pub mod links;
pub mod pack_presets;
pub mod placement;
pub mod save;
pub mod snapshot;

pub use library::{InLibrary, LibrarySet, PlacementView, PromptCheck, SetUpdatePrompt, SoundSetLibrary};
pub use links::{AppliedRecord, LinkRecord, Links, PlacementRecord, RestoredLinks, live_placements};
pub use pack_presets::{Basis, PackAuthor, PackFiles, PackPreset, PackSample, Redistribution, built_in_pack_presets, read_pack_preset};
pub use placement::{HitnormalAsset, HitnormalRule, MovedHitnormal, PlannedPlacementSnapshot, PlannedUpdateSnapshot};
pub use save::{PreparedSaveSoundSet, PreparedSaveSoundSetItem, SaveSetError, SelectionValidation, execute_save_sound_set};
pub use snapshot::{RecordFile, SnapshotEntry, SnapshotFile, SnapshotRecord};
