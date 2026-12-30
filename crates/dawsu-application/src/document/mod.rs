use crate::editor_meter::{EditorBarSection, EditorTimeSignature};
use crate::{ExportChoices, ExportSettings, LaneLayout, bookmarks, editor_meter, pending, recovery, refusals, roll_back, sound_sets};
use dawsu_editor::transport::BookmarkList;
use dawsu_editor_composer::Composer;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::{LineId, OsuFile, list_folder};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod coverage;
mod drum_history;
pub(crate) use drum_history::KitRedo;
mod prepare;
mod save;
mod save_report;

pub(crate) use crate::document_verify::build_verify_expected;
#[cfg(test)]
pub(crate) use prepare::compile_for_save;
pub(crate) use prepare::{Pass, PrepareSaveInput, compile_once, compile_snapshot, prepare_save};
#[cfg(test)]
pub(crate) use save::unfinished_record;
pub(crate) use save::{PreparedSave, last_written, sample_digest};
pub use save::{save_document, save_document_with_cleanup};
pub use save_report::SaveReport;

/// Save and recovery must agree on the exact bytes, even after undoing a saved switch.
pub(crate) fn apply_sample_rate(hits: &Hitsounds, file: &mut OsuFile) -> Result<(), String> {
    let enabled = hits.samples_match_playback_rate();
    if (file.general("SamplesMatchPlaybackRate").as_deref() == Some("1")) != enabled {
        file.set_value("General", "SamplesMatchPlaybackRate", if enabled { "1" } else { "0" }).map_err(|error| refusals::line(&error))?;
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct SlotOverwriteSnapshot {
    pub(crate) name: String,
    pub(crate) lane: dawsu_foundation::SampleIdentity,
    pub(crate) pending: Option<crate::pending::PendingFile>,
    /// Undo can already be playing the skin while a saved file still occupies the slot.
    pub(crate) returning_to_skin: bool,
    pub(crate) clip: Option<Arc<dawsu_audio::AudioClip>>,
}

/// Undo/redo snapshots for in-place drum slot replacements (keyed by global history step).
pub(crate) type SlotOverwriteHistory = std::collections::BTreeMap<u64, (SlotOverwriteSnapshot, SlotOverwriteSnapshot)>;

pub(crate) const DIFFICULTY_CHANGED: &str =
    "This difficulty changed on disk, so nothing was saved. Press Keep my edits or Reload from disk at the bottom, then save.";

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageSummary {
    pub empty: usize,
    pub fallback_active: bool,
    pub fallback_covered: usize,
    pub matched: usize,
    pub orphaned: usize,
    pub total_objects: usize,
}

pub struct Document {
    pub path: PathBuf,
    pub file: OsuFile,
    pub composer: Composer,
    /// Where the hits on the clipboard come from, when another open copied them.
    pub(crate) carried: Option<crate::app_save_io::carried_hits::Carried>,
    /// Files that failed to load, excluding intentionally blank WAVs.
    pub(crate) unreadable_samples: BTreeSet<String>,
    pub title: String,
    pub files: Vec<String>,
    pub difficulties: Vec<PathBuf>,
    pub(crate) hs_difficulties: Vec<PathBuf>,
    pub hs_mode: bool,
    /// Which hitnormals were to be silent at the last open or Save.
    pub(crate) silent_hitnormals: crate::SilentHitnormals,
    /// Which drums that switch is for.
    pub(crate) silent_rows: crate::silent_rows::SilentRows,
    pub starter_mode: Option<crate::HsStarterMode>,
    pub(crate) compile_base: OsuFile,
    /// The hits as last written: the final compile input of the last Save, or the hits as opened.
    /// A part Save cannot write as drawn goes back to its state here (F052).
    pub(crate) written: Hitsounds,
    /// Last on-disk decompiled hitsounds shared with external editors (3-way Live Sync baseline).
    pub(crate) sync_base: Hitsounds,
    pub(crate) delivery: crate::live_sync_merge::Delivery,
    /// External merges preserve editing IDs, while recovery reopens the compile base in disk order.
    pub(crate) recovery_order: recovery::DiskOrder,
    /// SHA-256 hex digest of the last `.osu` bytes loaded, saved, or merged (loop prevention).
    pub(crate) last_synced_sha256: String,
    /// What the last Save left out of the `.osu`, listed while each part still holds it.
    pub(crate) left_out: Vec<roll_back::LeftOut>,
    pub(crate) owned_hs_circles: BTreeSet<LineId>,
    /// The circles of `file` that dawsu! made, also those that the last Save made for loose hits.
    /// Those are in no other list, and only in memory here.
    pub(crate) saved_circles: Option<crate::project::HsCircleOwnership>,
    pub(crate) bookmarks: BookmarkList,
    pub(crate) bookmark_override: bool,
    pub(crate) lane_layout: Option<LaneLayout>,
    pub(crate) deleted_samples: std::collections::BTreeMap<u64, Vec<crate::lane_bulk::DeletedSample>>,
    pub(crate) lane_order_history: std::collections::BTreeMap<u64, (crate::lane_edit::LayoutOrders, crate::lane_edit::LayoutOrders)>,
    pub(crate) full_kit: crate::drum_view::FullKitState,
    pub(crate) kit_steps: crate::drum_view::KitSteps,
    pub(crate) restored_kit: Option<Option<crate::drum_view::Kit>>,
    pub(crate) drum_history: drum_history::DrumHistory,
    /// Save must not replace unavailable editor data with flattened playback samples.
    pub(crate) project_save_block: Option<String>,
    /// Verified compiled voices replaced by authored hits on this open, and the mixes of every
    /// Save since that no drawn hit plays.
    pub(crate) recovered_outputs: BTreeSet<dawsu_foundation::SampleIdentity>,
    /// Lanes whose file an export wrote, as checked on open. Apart from `recovered_outputs`, which
    /// Save carries into the project: these only tell which rows wait in Add lane.
    pub(crate) export_outputs: BTreeSet<dawsu_foundation::SampleIdentity>,
    pub(crate) slot_overwrite_history: SlotOverwriteHistory,
    pub(crate) restored_slots: Vec<crate::pending::return_to_skin::SavedSlot>,
    pub(crate) volume_line_envelope: Option<dawsu_hitsounding::volume_envelope::VolumeEnvelope>,
    pub(crate) time_signatures: Vec<EditorTimeSignature>,
    pub(crate) editor_bars: Vec<EditorBarSection>,
    pub(crate) export_settings: Option<ExportSettings>,
    pub(crate) export_choices: Option<ExportChoices>,
    pub(crate) export_index_schema: std::collections::BTreeMap<String, u32>,
    /// Sample files dawsu! made that the mapset does not hold yet. Their names are in the hits'
    /// folder listing, not in `files`.
    pub(crate) pending: pending::Pending,
    /// Sound set snapshots kept as pending files, recorded once a Save writes their files.
    pub(crate) pending_sets: Vec<sound_sets::SnapshotEntry>,
    /// This session's hold on the mapset, so others know its pending names are in use. A cleanup
    /// job holds it too, so the mapset stays marked open until the job ends.
    pub(crate) presence: Option<Arc<pending::Presence>>,
    pub(crate) drum_map_json: Option<String>,
    /// The drum rows whose hits moved with them since the last Save.
    pub(crate) unsaved_lanes: crate::drum_view::UnsavedLanes,
    pub(crate) drum_view_enabled: Option<bool>,
}

/// Reads the difficulty again before a Save writes over it.
pub(crate) fn read_before_save(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "The file of this difficulty is gone, so Save cannot write it. Your hits are still open here.".into(),
        _ => e.to_string(),
    })
}

impl Document {
    /// The map's `Title` from the `.osu` metadata, or empty when it has none.
    pub fn map_title(&self) -> String {
        self.file.value("Metadata", "Title").unwrap_or_default()
    }
    /// The difficulty name (`Version`) from the `.osu` metadata, or empty when it has none.
    pub fn version(&self) -> String {
        self.file.value("Metadata", "Version").unwrap_or_default()
    }
    pub fn read(path: &Path) -> Result<Self, String> {
        Self::read_matching(path, None)
    }
    /// `files` is what is on disk; pending files join the hits' listing later.
    #[allow(clippy::disallowed_methods)]
    pub(crate) fn read_matching(path: &Path, recovery: Option<&recovery::RecoveryCopy>) -> Result<Self, String> {
        let canonical = path.canonicalize().map_err(|e| {
            if recovery.is_some() && e.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "The difficulty is missing or moved. Put it back at {} and retry. Use Discard to remove this card.",
                    dawsu_foundation::display_path(path)
                )
            } else {
                format!("Opening {}: {e}", dawsu_foundation::display_path(path))
            }
        })?;
        let bytes = std::fs::read(&canonical).map_err(|e| e.to_string())?;
        if let Some(copy) = recovery {
            copy.verify_source(&canonical, &bytes)?;
        }
        let recovery = recovery.filter(|copy| !copy.only_keysounds());
        let path = canonical;
        let last_synced_sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
        let read = OsuFile::read(bytes);
        if read.file.format_version().is_none() {
            return Err("This is not an osu! difficulty".into());
        }
        let root = path.parent().ok_or("Missing mapset folder")?;
        let files = match recovery {
            Some(copy) => copy.files().to_vec(),
            None => list_folder(root).map_err(|e| e.to_string())?,
        };
        let compile_base = match recovery.and_then(recovery::RecoveryCopy::original) {
            Some(original) => OsuFile::read(original.to_vec()).file,
            None => read.file.clone(),
        };
        let h = match decompile(&compile_base, &files, &|| false, &mut |_, _| {}) {
            Decompiled::Done(h) => h,
            other => return Err(refusals::open(&other)),
        };
        let title = format!(
            "{} — {} [{}]",
            read.file.value("Metadata", "Artist").unwrap_or_default(),
            read.file.value("Metadata", "Title").unwrap_or_default(),
            read.file.value("Metadata", "Version").unwrap_or_default()
        );
        let difficulties: Vec<PathBuf> = std::fs::read_dir(root)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("osu")))
            .collect();
        let hs_difficulties = difficulties.iter().filter(|p| crate::desktop_services::is_osu_hs_diff(p)).cloned().collect();
        let written = h.clone();
        let sync_base = h.clone();
        let mut composer = Composer::new(h).with_inherit_moment_volume();
        composer.tempo = editor_meter::tempo_map(&read.file);
        let bookmarks = bookmarks::import(&read.file);
        Ok(Self {
            path,
            file: read.file,
            compile_base,
            written,
            sync_base,
            delivery: Default::default(),
            recovery_order: Default::default(),
            last_synced_sha256,
            left_out: Vec::new(),
            owned_hs_circles: BTreeSet::new(),
            saved_circles: None,
            bookmarks,
            bookmark_override: false,
            composer,
            carried: None,
            unreadable_samples: BTreeSet::new(),
            title,
            files,
            difficulties,
            hs_difficulties,
            hs_mode: false,
            silent_hitnormals: Default::default(),
            silent_rows: Default::default(),
            starter_mode: None,
            lane_layout: None,
            deleted_samples: Default::default(),
            lane_order_history: std::collections::BTreeMap::new(),
            full_kit: Default::default(),
            kit_steps: Default::default(),
            restored_kit: None,
            drum_history: Default::default(),
            project_save_block: None,
            recovered_outputs: Default::default(),
            export_outputs: Default::default(),
            slot_overwrite_history: std::collections::BTreeMap::new(),
            restored_slots: Vec::new(),
            volume_line_envelope: None,
            time_signatures: Vec::new(),
            editor_bars: Vec::new(),
            export_settings: None,
            export_choices: None,
            export_index_schema: std::collections::BTreeMap::new(),
            pending: pending::Pending::default(),
            pending_sets: Vec::new(),
            presence: None,
            drum_map_json: None,
            unsaved_lanes: Default::default(),
            drum_view_enabled: None,
        })
    }
    pub fn lane_layout(&self) -> Option<&LaneLayout> {
        self.lane_layout.as_ref()
    }
    pub(crate) fn set_difficulties(&mut self, difficulties: Vec<PathBuf>, hs_difficulties: Vec<PathBuf>) {
        self.difficulties = difficulties;
        self.hs_difficulties = hs_difficulties;
    }
    pub(crate) fn add_difficulty(&mut self, path: PathBuf) {
        if !self.difficulties.iter().any(|p| p == &path) {
            self.difficulties.push(path.clone());
            self.difficulties.sort();
        }
        if crate::desktop_services::is_osu_hs_diff(&path) {
            if !self.hs_difficulties.iter().any(|p| p == &path) {
                self.hs_difficulties.push(path);
                self.hs_difficulties.sort();
            }
        } else {
            self.hs_difficulties.retain(|p| p != &path);
        }
    }
    pub fn time_signatures(&self) -> &[EditorTimeSignature] {
        &self.time_signatures
    }
    pub fn export_settings(&self) -> Option<&ExportSettings> {
        self.export_settings.as_ref()
    }
    pub fn export_choices(&self) -> Option<&ExportChoices> {
        self.export_choices.as_ref()
    }

    pub fn editor_bars(&self) -> &[EditorBarSection] {
        &self.editor_bars
    }
    pub fn editor_bar_at(&self, time: SongTime) -> (dawsu_editor::tempo::BarBeat, (u32, u32)) {
        let index = self.editor_bars.partition_point(|section| section.start <= time.ms());
        if let Some(section) = self.editor_bars.get(index.saturating_sub(1)) {
            return (section.position(time.ms()), (section.numerator, section.denominator));
        }
        (self.composer.tempo.bar_beat_at(time), (self.composer.tempo.section_at(time).beats_per_bar, 4))
    }
    pub(crate) fn update_time_signatures(&mut self, mut signatures: Vec<EditorTimeSignature>) {
        editor_meter::normalise(&mut signatures);
        self.editor_bars = editor_meter::sections(&self.composer.tempo, &signatures);
        self.time_signatures = signatures;
    }
    pub fn duration_ms(&self) -> f64 {
        self.composer.hitsounds().moments().iter().map(|m| m.time().ms()).fold(0.0, f64::max) + 2000.0
    }
}
