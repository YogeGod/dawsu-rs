//! The Keysound domain (`dawsu-keysounding`): keysound projects, tracks, pure note editing,
//! MIDI import, gameplay sync preview, and `[Keysounds]` difficulty planning.
//!
//! References only `dawsu-foundation`, `dawsu-osu-format`, and `dawsu-hitsounding`
//! (TDD Invariant 1).

pub mod chords;
pub mod editing;
pub mod generate;
pub mod midi_import;
pub mod model;

pub use chords::{ChordConflict, ChordResolution, chord_voicing_key, detect_chords, resolve_all_chords, resolve_chord};
pub use editing::{
    ScaleKind, StrumDirection, apply_velocity_ramp, deduplicate_notes, glue_notes, humanise_notes, is_pitch_in_scale, quantize_notes, scale_pitch_mask,
    set_velocities, set_velocity, split_note_at, strum_notes, transpose_notes, trim_overlaps,
};
pub use generate::{
    GeneratePlan, KEYSOUNDS_VERSION, SampleManifestEntry, SyncPreview, SyncTarget, SyncedNote, UnsyncedNote, plan_generate_keysounds, preview_sync,
    quantize_duration_ms, quantize_velocity, sample_filename, sync_flags,
};
pub use midi_import::{MIDI_DRUM_CHANNEL, import_midi_tracks, import_timed_midi};
pub use model::{
    Bookmark, DEFAULT_TICKS_PER_QUARTER, EditorTimeSignature, ExportSettings, InstrumentSettings, KeysoundDocument, KeysoundNote, KeysoundProject,
    KeysoundTrack, PROJECT_VERSION, ProjectError, SustainSpan, TempoPoint,
};
