//! Reviewable map output. Planning reads snapshots; applying checks every target again.

mod choke;
mod cycle;
mod execute;
mod exported;
mod left_out;
mod plan;
mod sample_notes;
mod volume_plan;

use crate::{Document, mixes};
use dawsu_hitsounding::Hitsounds;
use dawsu_osu_format::OsuFile;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) use crate::mixes::Silence;
pub use dawsu_export::osu_diff::*;
pub(crate) use dawsu_export::verify::VerifyExpectation;
pub use dawsu_export::verify::{ExportFileVerificationEntry, ExportVerificationSummary, FileVerificationReport, PlannedFile, VerificationCheckItem};
pub use execute::copy;
pub(crate) use execute::{CopyTarget, copy_onto, copy_report};
pub use exported::Exported;
pub(crate) use exported::difficulties;
pub use left_out::{HitCounts, SkippedTarget};
pub(crate) use plan::difficulty_label;
#[cfg(test)]
pub(crate) use plan::export_report;
#[cfg(test)]
pub(crate) use plan::generate_report_with_options_and_format;
pub(crate) use plan::{ExportConfig, export_prepared, generate_report};
pub use plan::{generate, new_diff};
pub use sample_notes::{FirstUse, SampleNote};

pub struct Source {
    pub file: OsuFile,
    pub hits: Hitsounds,
    pub path: PathBuf,
    pub folder_files: Vec<String>,
    pub version: u64,
    /// The open document's pending files: mixes read them and allocations skip their names.
    pub(crate) pending: crate::pending::Pending,
    /// Persistent map of mix content SHA-256 hex -> assigned custom index.
    pub(crate) export_index_schema: std::collections::BTreeMap<String, u32>,
    /// File names from this mapset's last direct exports. Ordinary Copy has no such record.
    pub(crate) exported_mixes: Vec<String>,
}

impl Source {
    pub fn from_document(d: &Document) -> Self {
        Self {
            file: d.file.clone(),
            hits: d.composer.hitsounds().clone(),
            path: d.path.clone(),
            // The mapset's files as the editor sees them, pending ones included.
            folder_files: {
                let mut files = d.files.clone();
                d.pending.hide_returned(&mut files);
                files.extend(d.pending.files().map(|file| file.name.clone()));
                files.sort();
                files.dedup();
                files
            },
            version: d.composer.history.version(),
            pending: d.output_pending(),
            export_index_schema: d.export_index_schema.clone(),
            exported_mixes: Vec::new(),
        }
    }
}

/// What Copy did to one target, counted for the Export window.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetCounts {
    pub path: PathBuf,
    /// Source moments matched to a target moment.
    pub matched: usize,
    /// Source moments with no target moment within Match within.
    pub unmatched: usize,
    /// Target moments given a new sound or volume.
    pub changed: usize,
    /// Target moments where a later source moment replaced an earlier one.
    pub collisions: usize,
    /// Target moments that kept their own sound to avoid a silent hitnormal.
    pub kept_from_silent: usize,
    /// Slider and spinner ends muted.
    pub muted: usize,
    /// Unmuted empty slider (and optional spinner) ends eligible for muting.
    pub mute_candidates: usize,
    /// Unmatched target gameplay object edges given the optional fallback sound.
    pub fallback_applied: usize,
}

/// The mapper's own hitsounds in one target of an Export.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnHits {
    pub path: PathBuf,
    /// The hits that stay different from the open difficulty.
    pub kept: Vec<dawsu_hitsounding::copy::own_changes::KeptChange>,
    /// How many objects have hitsounds of their own, when no Export into this difficulty is known.
    pub unknown: usize,
    /// The times of new objects that get the sound of the open difficulty instead of their own.
    pub gave_way: Vec<dawsu_foundation::SongTime>,
    /// For the record of this Export.
    pub(crate) changes: dawsu_hitsounding::copy::own_changes::OwnChanges,
    /// This Export writes no record: a cycle Export into a difficulty without a known one.
    pub(crate) skip_record: bool,
}

pub struct WritePlan {
    pub label: String,
    pub files: Vec<PlannedFile>,
    pub(crate) mixes: Vec<mixes::StagedMix>,
    /// The pending files the planned difficulties play, written with the mixes.
    pub(crate) pending: Vec<mixes::StagedMix>,
    /// Where the files this plan creates are recorded.
    pub(crate) ledger: Option<crate::pending::Ledger>,
    pub(crate) combinations: Vec<crate::ExportCombination>,
    pub(crate) generation: Option<PathBuf>,
    /// The difficulty Generate makes, and how many of the first `mixes` are Generate's own.
    /// Only these go into Generate's receipt; Copy's files and mixes never do.
    pub(crate) generated: Option<(PathBuf, usize)>,
    pub(super) include_slider_audio: bool,
    /// The only part of the song this plan may change, in song milliseconds: start and end.
    pub(super) cycle: Option<(f64, f64)>,
    pub details: Vec<String>,
    /// Volume curves this Export does not write, and why.
    pub volume_notes: Vec<String>,
    /// Copy's counts per target, in target order. Empty for Generate.
    pub targets: Vec<TargetCounts>,
    /// The outcome of every source moment per difficulty: Export's new hitsound difficulty first,
    /// then the Copy targets in target order.
    pub(crate) moments: Vec<(PathBuf, Vec<dawsu_hitsounding::copy::MomentReport>)>,
    /// Per difficulty: the objects that keep their sound, because the new one does not fit.
    pub(crate) left_out: Vec<(PathBuf, Vec<dawsu_hitsounding::SaveProblem>)>,
    /// The mapper's own hitsounds in the Copy targets, in target order.
    pub own: Vec<OwnHits>,
    /// Whether the records of the last Export already say what this one would.
    pub(crate) recorded: bool,
    /// The chosen difficulties Export does not write.
    pub skipped: Vec<SkippedTarget>,
    pub(crate) starter: Option<(PathBuf, Box<crate::project::SessionSettings>)>,
    /// The target difficulties whose per-difficulty project should start with HS mode on.
    pub(crate) hs_mode_targets: Vec<PathBuf>,
    /// Non-blocking osu! Ranking Criteria & playback warnings for newly staged mixes.
    pub sample_warnings: Vec<crate::sample_checks::SampleHealthReport>,
    /// The same and what mastering did, for each new file, with the hit that plays it.
    pub(crate) sample_notes: Vec<SampleNote>,
    /// The custom-index schema after this write, which replaces the mapset's; `None` without mixes.
    pub(crate) export_index_schema: Option<std::collections::BTreeMap<String, u32>>,
    /// Slider tick green lines injected by `TickPolicy::Render`, keyed by target filename.
    pub(crate) tick_writes: std::collections::BTreeMap<String, Vec<dawsu_hitsounding::tick_render::TickWrite>>,
    pub verification: ExportVerificationSummary,
    pending_snapshot: Option<choke::Snapshot>,
    pub source: PathBuf,
    pub version: u64,
}

impl WritePlan {
    pub fn export_combinations(&self) -> &[crate::ExportCombination] {
        &self.combinations
    }

    pub fn includes_slider_audio(&self) -> bool {
        self.include_slider_audio
    }

    /// What a later Export needs to know about each target: its path and its record
    /// ([`crate::export`]'s `last_export`).
    pub(crate) fn records(&self) -> Result<Vec<(&Path, Vec<u8>)>, String> {
        let targets = self.own.iter().filter(|own| !own.skip_record).filter_map(|own| Some((own, self.files.iter().find(|planned| planned.path == own.path)?)));
        targets.map(|(own, planned)| Ok((own.path.as_path(), crate::export::last_export::encode(&planned.file.to_bytes(), &own.changes)?))).collect()
    }

    /// The base hitsound difficulty this plan writes, if Generate is part of it.
    pub fn generated_file(&self) -> Option<&Path> {
        self.generated.as_ref().map(|(path, _)| path.as_path())
    }

    pub fn mix_paths(&self) -> impl Iterator<Item = &Path> {
        self.mixes.iter().map(|mix| mix.path.as_path())
    }

    pub fn created_mix_paths(&self) -> impl Iterator<Item = &Path> {
        self.mixes.iter().filter(|mix| !mix.is_reused()).map(|mix| mix.path.as_path())
    }

    pub fn reused_mix_paths(&self) -> impl Iterator<Item = &Path> {
        self.mixes.iter().filter(|mix| mix.is_reused()).map(|mix| mix.path.as_path())
    }

    /// Total uncompressed bytes of newly staged (non-reused) mixes and pending samples.
    pub fn staged_new_bytes(&self) -> u64 {
        self.mixes.iter().chain(self.pending.iter()).filter(|mix| !mix.is_reused()).map(|mix| mix.wav_bytes().len() as u64).fold(0u64, u64::saturating_add)
    }

    /// Plain-English summary of per-object `.osu` volume updates, timing-line changes, and
    /// created vs. reused `.wav` mixes for the Write Review modal.
    pub fn volume_clarity_lines(&self) -> Vec<String> {
        let mut object_changes = 0usize;
        let mut timing_changes = 0usize;
        for target in &self.files {
            let summary = target.file.change_summary();
            object_changes += summary.hit_objects_changed;
            timing_changes += summary.green_lines_added + summary.green_lines_edited + summary.green_lines_removed;
        }
        let created_wav = self.created_mix_paths().count();
        let reused_wav = self.reused_mix_paths().count();
        let mut lines = Vec::new();
        if object_changes > 0 && timing_changes == 0 {
            lines.push(format!("Per-object .osu volumes only: {object_changes} object(s) updated, 0 new timing lines needed."));
        } else if timing_changes > 0 {
            lines.push(format!(
                "Per-object .osu changes: {object_changes} | Timing-line volume changes: {timing_changes} (used where shared moments or slider bodies need distinct volumes)."
            ));
        }
        if created_wav > 0 || reused_wav > 0 {
            let ext = if self.mixes.iter().all(|mix| mix.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ogg"))) {
                ".ogg"
            } else if self.mixes.iter().all(|mix| mix.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))) {
                ".wav"
            } else {
                "sample file(s)"
            };
            lines.push(format!("Sample mixes: {created_wav} new {ext} created, {reused_wav} existing {ext} reused."));
        }
        lines
    }

    /// Plain-English osu! Ranking Criteria warnings and mastering notes for newly staged sample mixes.
    pub fn sample_warning_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self.sample_warnings.iter().flat_map(crate::sample_checks::SampleHealthReport::warnings).collect();
        lines.extend(crate::mix_notes::lines(&self.mixes));
        lines
    }

    /// Inspects newly staged mixes in this plan and records any RC health warnings.
    pub(crate) fn check_staged_mixes(&mut self) {
        self.sample_warnings.clear();
        let mut reports = HashMap::new();
        for (index, mix) in self.mixes.iter().enumerate().filter(|(_, mix)| !mix.is_reused()) {
            let name = mix.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| mix.path.display().to_string());
            if let Some(report) = crate::sample_checks::inspect_wav_bytes(name, mix.wav_bytes())
                && !report.is_healthy()
            {
                reports.insert(index, report.clone());
                self.sample_warnings.push(report);
            }
        }
        self.note_samples(reports);
    }

    pub(crate) fn mix_clip(&self, index: usize) -> Option<dawsu_audio::AudioClip> {
        self.mixes.get(index).map(mixes::StagedMix::clip)
    }

    pub(crate) fn clean_redundant_greenlines(&mut self) -> usize {
        let mut total = 0;
        for target in &mut self.files {
            let cleaned = dawsu_hitsounding::cleanup::clean_up_green_lines(&target.file);
            if cleaned.removed > 0 {
                target.replace_file(cleaned.file);
                total += cleaned.removed;
            }
        }
        if total > 0 {
            let noun = if total == 1 { "greenline" } else { "greenlines" };
            self.details.push(format!("Removed {total} redundant {noun}."));
        }
        total
    }

    /// The names of the pending files this plan writes into the mapset.
    pub(crate) fn pending_names(&self) -> Vec<String> {
        self.pending.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect()
    }

    pub(crate) fn folder_listing_after_writes(&self) -> Vec<String> {
        let pending = crate::pending::Pending::default();
        let mut files = self.source.parent().filter(|root| root.exists()).and_then(|root| crate::pending::listing(root, &pending).ok()).unwrap_or_default();
        for mix in self.mixes.iter().chain(&self.pending) {
            if let Some(name) = mix.path.file_name().and_then(|n| n.to_str()) {
                files.push(name.to_owned());
            }
        }
        files.sort();
        files.dedup();
        files
    }

    /// Runs the full 4-part read-back verification across every planned `.osu` file and pre-warms
    /// every cached `.osu` line diff. Stores the result in `self.verification` even if any check fails.
    pub(crate) fn verify_and_finalize(
        &mut self,
        source: &Source,
        pre_envelope_errors: &HashMap<PathBuf, (Option<f64>, String)>,
        is_hitsound_only: bool,
    ) -> ExportVerificationSummary {
        self.verify_with_files(source, pre_envelope_errors, is_hitsound_only, &[])
    }

    /// The same, for a target in another folder that has the files `there`.
    pub(crate) fn verify_with_files(
        &mut self,
        source: &Source,
        pre_envelope_errors: &HashMap<PathBuf, (Option<f64>, String)>,
        is_hitsound_only: bool,
        there: &[String],
    ) -> ExportVerificationSummary {
        let snapshot = self.pending_snapshot.get_or_insert_with(|| choke::Snapshot::new(source));
        let mut input =
            execute::build_verification_input(self.source.parent(), &self.files, &self.mixes, &self.pending, is_hitsound_only, true, Some(&snapshot.pending));
        input.after_disk_files.extend_from_slice(there);
        let summary = dawsu_export::verify::verify_planned_files(&mut self.files, pre_envelope_errors, &input);
        self.verification = summary.clone();
        summary
    }

    /// Hard pre-write verification gate for both `WritePlan::apply` and isolated hitsound-only export.
    pub fn verify_planned_files_for_export(&self, is_hitsound_only: bool) -> Result<(), String> {
        if let Some(snapshot) = &self.pending_snapshot {
            crate::choke_bake::recheck(&snapshot.inputs)?;
            if !is_hitsound_only && !snapshot.inputs.is_empty() {
                crate::choke_bake::check_claims(&snapshot.pending, &self.pending)?;
            }
        }
        self.verify_cycle(&[])?;
        if let Some(root) = self.source.parent().filter(|_| !is_hitsound_only) {
            let written: Vec<_> = self.files.iter().map(|file| file.path.as_path()).collect();
            let slots = self.pending_snapshot.as_ref().map(|s| s.pending.slot_names()).unwrap_or_default();
            crate::pending::shared::check_replacements(root, self.ledger.as_ref(), &written, Some(&self.source), &self.pending, &slots)?;
            if let Some(snapshot) = &self.pending_snapshot {
                crate::pending::shared::check_active_kit(&snapshot.pending.active_kit, &self.mixes)?;
            }
            crate::pending::shared::check_generated(root, self.ledger.as_ref(), &self.mixes)?;
        }
        dawsu_export::verify::verify_planned_files_pre_write(&self.files, is_hitsound_only, || {
            execute::build_verification_input(
                self.source.parent(),
                &self.files,
                &self.mixes,
                &self.pending,
                is_hitsound_only,
                false,
                self.pending_snapshot.as_ref().map(|s| &s.pending),
            )
        })
    }

    /// Hard pre-write verification gate for Direct `WritePlan::apply`.
    pub fn verify_planned_files_for_apply(&self) -> Result<(), String> {
        self.verify_planned_files_for_export(false)
    }
}

#[cfg(test)]
use dawsu_hitsounding::copy::CopyOptions;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_copy_target_is_named_by_its_difficulty_not_its_path() {
        // `\` separates folders only on Windows, so other systems get a path in their own spelling.
        let path = if cfg!(windows) {
            Path::new(r"\\?\F:\osu!\Songs\1 A - B\A - B (C) [Insane].osu")
        } else {
            Path::new("/osu!/Songs/1 A - B/A - B (C) [Insane].osu")
        };
        let named = OsuFile::read(b"osu file format v14\n[Metadata]\nVersion:Akitoshi's Insane\n".to_vec()).file;
        assert_eq!(difficulty_label(&named, path), "Akitoshi's Insane");
        let unnamed = OsuFile::read(b"osu file format v14\n[Metadata]\nVersion: \n".to_vec()).file;
        assert_eq!(difficulty_label(&unnamed, path), "A - B (C) [Insane]");
    }

    #[test]
    fn volume_clarity_lines_reports_created_and_reused_mixes() {
        let dir = std::env::temp_dir().join("dawsu-output-clarity-test");
        let plan = WritePlan {
            label: "Test".into(),
            files: Vec::new(),
            mixes: vec![mixes::StagedMix::pending_with_overwrite(&dir, "new_mix.wav", vec![1, 2, 3], false)],
            pending: Vec::new(),
            ledger: None,
            combinations: Vec::new(),
            generation: None,
            generated: None,
            include_slider_audio: false,
            cycle: None,
            details: Vec::new(),
            volume_notes: Vec::new(),
            targets: Vec::new(),
            moments: Vec::new(),
            left_out: Vec::new(),
            own: Vec::new(),
            recorded: false,
            skipped: Vec::new(),
            starter: None,
            hs_mode_targets: Vec::new(),
            sample_warnings: Vec::new(),
            sample_notes: Vec::new(),
            export_index_schema: Default::default(),
            tick_writes: Default::default(),
            verification: Default::default(),
            pending_snapshot: None,
            source: dir.join("map.osu"),
            version: 1,
        };
        let lines = plan.volume_clarity_lines();
        assert_eq!(plan.created_mix_paths().count(), 1);
        assert_eq!(plan.reused_mix_paths().count(), 0);
        assert!(lines.iter().any(|l| l.contains("1 new .wav created, 0 existing .wav reused")));
    }

    #[test]
    fn verify_and_finalize_blocks_tampered_output_and_apply_writes_nothing() {
        let scratch = dawsu_test_support::Scratch::new("verify-tamper");
        let map_path = scratch.path("src.osu");
        let target_path = scratch.path("dst.osu");
        let src_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Src\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n";
        let dst_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Dst\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        std::fs::write(&map_path, src_bytes).unwrap();
        std::fs::write(&target_path, dst_bytes).unwrap();
        let mut doc = crate::Document::read(&map_path).unwrap();
        let source = Source::from_document(&doc);
        let mut diagnostics = Vec::new();
        let mut plan =
            copy_report(&source, Path::new(""), std::slice::from_ref(&target_path), &CopyOptions::default(), &|| false, &mut diagnostics, &mut |_, _| {})
                .unwrap();
        // Tamper with the planned file so verification catches the hitsound mismatch.
        let tampered_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Dst\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        plan.files[0].replace_file(OsuFile::read(tampered_bytes.to_vec()).file);
        let summary = plan.verify_and_finalize(&source, &HashMap::new(), false);
        assert!(!summary.passed);
        assert_eq!(summary.failed_files, 1);
        let err = plan.apply(&scratch.path("backups"), &|| false).unwrap_err();
        assert!(err.contains("Save verification stopped"), "unexpected error: {err}");
        assert_eq!(std::fs::read(&target_path).unwrap(), dst_bytes);
        let _ = &mut doc;
    }
}
