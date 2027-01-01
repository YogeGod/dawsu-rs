use crate::{Application, pending, project};
use dawsu_foundation::SampleIdentity;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn reserve(data: &Path, path: &Path, cancel: &AtomicBool) -> Result<std::fs::File, String> {
    let folder = if path.is_dir() { path } else { path.parent().ok_or("Missing mapset folder")? };
    let expected = if path == folder { None } else { Some(std::fs::read(path).map_err(|e| e.to_string())?) };
    let guard = crate::original_snapshot::writer(data, folder)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Creation cancelled.".into());
    }
    if let Some(bytes) = expected
        && crate::original_snapshot::recovery_set::optional(path)? != Some(bytes)
    {
        return Err("Reference changed while waiting for the backup.".into());
    }
    Ok(guard)
}
fn create_file(
    data: &Path,
    target: &Path,
    bytes: &[u8],
    cancel: &AtomicBool,
    configure: impl FnOnce(&Path) -> Result<Option<(project::Project, project::SessionSettings)>, String>,
) -> Result<PathBuf, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Creation cancelled.".into());
    }
    dawsu_foundation::safe_write::create(target, bytes).map_err(|e| format!("Writing {}: {e}", target.display()))?;
    let canonical = target.canonicalize().unwrap_or_else(|_| target.to_owned());
    let record = || {
        if cancel.load(Ordering::Relaxed) {
            return Err("Creation cancelled.".into());
        }
        if crate::original_snapshot::recovery_set::optional(target)?.as_deref() != Some(bytes) {
            return Err("The new difficulty changed during creation. Its newer contents were kept.".into());
        }
        crate::original_snapshot::created::Write::new(None, bytes).record(data, target)
    };
    let result = configure(&canonical).and_then(|project| match project {
        Some((mut project, settings)) => project.save_and_finish(settings, record),
        None => record(),
    });
    if let Err(e) = result {
        if std::fs::read(target).ok().as_deref() == Some(bytes) {
            std::fs::remove_file(target).map_err(|reason| format!("{e}. Rollback failed: {reason}"))?;
        }
        return Err(e);
    }
    Ok(canonical)
}

fn configure_starter(
    planned: &dawsu_osu_format::OsuFile,
    folder_files: &[String],
    starter_mode: Option<project::HsStarterMode>,
    settings: &mut project::SessionSettings,
) {
    settings.hs_mode = Some(true);
    if let Some(mode) = starter_mode {
        settings.starter_mode = Some(mode);
        if let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(planned, folder_files, &|| false, &mut |_, _| {}) {
            match mode {
                project::HsStarterMode::CustomOnly | project::HsStarterMode::Vst3Kit => {
                    let all_hidden: std::collections::BTreeSet<String> = hits.lanes().iter().map(|lane| project::lane_key(&lane.identity)).collect();
                    settings.hidden_lanes = Some(all_hidden);
                    settings.lane_layout = Some(project::LaneLayout { plain_list: true, ..Default::default() });
                    let mut choices = settings.export_choices.take().unwrap_or_default();
                    choices.addition_only_normal = dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent;
                    settings.export_choices = Some(choices);
                }
                project::HsStarterMode::Default12 => {
                    let non_skin_hidden: std::collections::BTreeSet<String> = hits
                        .lanes()
                        .iter()
                        .filter(|lane| {
                            !matches!(
                                lane.identity,
                                SampleIdentity::Standard {
                                    sound: dawsu_foundation::Sound::Hit(_),
                                    index,
                                    ..
                                } if index.get() == 0
                            )
                        })
                        .map(|lane| project::lane_key(&lane.identity))
                        .collect();
                    settings.hidden_lanes = Some(non_skin_hidden);
                }
            }
        }
    }
}

impl Application {
    /// Review a named blank difficulty, optionally carrying the active kit but never its hits.
    pub fn review_hs_starter(&mut self, name: String, mode: project::HsStarterMode, preview: Option<&Application>) {
        let root = self.doc_session.project_root.clone();
        let selected = preview.unwrap_or(self);
        let mapping = selected.saved_drum_map().0.map(str::to_owned);
        let instrument = selected.plugins.drum_vst.as_ref().map(|v| project::DrumVstSession {
            plugin_path: v.plugin_path.clone(),
            plugin_uid: v.plugin_uid.clone(),
            enabled: v.is_enabled(),
            state_b64: selected.plugins.drum_vst_state_b64.clone(),
        });
        self.review_job(move |source, cancel, _, _| {
            let root = root.ok_or("Project storage unavailable. No difficulty was created.")?;
            let mut plan = crate::output::new_diff(&source, &name)?;
            let mut settings = project::SessionSettings::default();
            configure_starter(&plan.files[0].file, &source.folder_files, Some(mode), &mut settings);
            if mode == project::HsStarterMode::Vst3Kit {
                let raw = mapping.ok_or("Load and review a drum kit before creating the difficulty.")?;
                let mut kit = dawsu_hitsounding::drums::read_dawsudrum(&raw).map_err(|e| e.to_string())?;
                if !kit.rows.iter().any(|row| row.midi_note.is_some()) {
                    return Err("Assign a MIDI note to at least one row before using the kit.".into());
                }
                kit.audio.clear();
                settings.drum_vst = Some(instrument.ok_or("Load the drum instrument before using the kit.")?);
                settings.drum_map_json = Some(dawsu_hitsounding::drums::write_dawsudrum(&kit).map_err(|e| e.to_string())?);
                settings.drum_view_enabled = Some(true);
                // Lanes that unfold start folded, as after Rebuild from Instrument.
                let pieces = kit.rows.iter().filter_map(|row| row.piece.as_deref()).map(crate::drum_view::piece_fold_key);
                settings.lane_layout.get_or_insert_default().collapsed_families.extend(pieces);
                plan.details.push(format!("Use {} with {} drum rows.", kit.name, kit.rows.len()));
            }
            if cancel.load(Ordering::Relaxed) {
                return Err("Creation cancelled.".into());
            }
            plan.starter = Some((root, Box::new(settings)));
            Ok(plan)
        });
    }

    /// Creates a new byte-preserving `[Hitsounds]` difficulty cloned from `sibling_path` (keeping
    /// CRLF, BOM, non-UTF-8 lines, timing points, and bookmarks) and optionally seeds its
    /// [`project::Project`] for a beginner starter path (`CustomOnly` or `Default12`).
    pub fn create_hitsound_diff(&self, sibling_path: &Path, starter_mode: Option<project::HsStarterMode>) -> Result<PathBuf, String> {
        Self::create_reference(&self.shell.data_root, self.doc_session.project_root.as_deref(), sibling_path, starter_mode, &AtomicBool::new(false))
    }

    fn create_reference(
        data: &Path,
        project_root: Option<&Path>,
        sibling_path: &Path,
        starter_mode: Option<project::HsStarterMode>,
        cancel: &AtomicBool,
    ) -> Result<PathBuf, String> {
        let _guard = reserve(data, sibling_path, cancel)?;
        let (folder, resolved_sibling) = if sibling_path.is_dir() {
            let mut diffs: Vec<PathBuf> = std::fs::read_dir(sibling_path)
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")))
                .collect();
            diffs.sort();
            if diffs.is_empty() {
                return Err("This folder contains no .osu difficulty files.".into());
            }
            // Prefer an osu!standard (mode 0) difficulty, then osu!catch (mode 2), as the timing reference.
            let mode_of = |p: &PathBuf| {
                std::fs::read(p)
                    .ok()
                    .map(dawsu_osu_format::OsuFile::from_bytes)
                    .map(|f| f.general("Mode").and_then(|m| m.trim().parse::<u8>().ok()).unwrap_or(0))
            };
            let chosen = diffs
                .iter()
                .find(|p| mode_of(p) == Some(0))
                .or_else(|| diffs.iter().find(|p| mode_of(p) == Some(2)))
                .cloned()
                .unwrap_or_else(|| diffs[0].clone());
            (sibling_path.to_path_buf(), chosen)
        } else {
            let parent = sibling_path.parent().ok_or_else(|| "Difficulty has no parent folder.".to_string())?.to_path_buf();
            (parent, sibling_path.to_path_buf())
        };

        let mut sibling_entries: Vec<(String, Option<String>)> = Vec::new();
        let mut osu_paths: Vec<PathBuf> = std::fs::read_dir(&folder)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")))
            .collect();
        osu_paths.sort();

        for p in &osu_paths {
            let Ok(bytes) = std::fs::read(p) else { continue };
            let file = dawsu_osu_format::OsuFile::from_bytes(bytes);
            let version = file.value("Metadata", "Version");
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                sibling_entries.push((name.to_string(), version));
            }
        }

        let source_bytes = std::fs::read(&resolved_sibling).map_err(|e| format!("Reading {}: {e}", resolved_sibling.display()))?;
        let source_file = dawsu_osu_format::OsuFile::read(source_bytes).file;
        let source_mode = source_file.general("Mode").and_then(|m| m.trim().parse::<u8>().ok()).unwrap_or(0);
        if !matches!(source_mode, 0 | 2) {
            return Err("Choose an osu!standard or osu!catch difficulty as the timing reference for a Hitsounds diff.".into());
        }
        let source_name = resolved_sibling.file_name().and_then(|n| n.to_str()).unwrap_or("map.osu");

        let (planned, file_name) = (1..=999u32)
            .find_map(|n| {
                let version = if n == 1 {
                    dawsu_hitsounding::generate::HITSOUNDS_VERSION.to_string()
                } else {
                    format!("{} {n}", dawsu_hitsounding::generate::HITSOUNDS_VERSION)
                };
                match dawsu_hitsounding::generate::new_hitsound_diff(&source_file, source_name, &version, &sibling_entries) {
                    dawsu_hitsounding::generate::NewDiff::Planned { file, file_name } => Some((file, file_name)),
                    _ => None,
                }
            })
            .ok_or("Could not find a free Hitsounds difficulty name in this mapset.")?;
        // It opens in HS mode, which writes on objects only: its lines must name the skin samples.
        let mut planned = planned;
        dawsu_hitsounding::generate::skin_index_timing(&mut planned);

        let target = folder.join(&file_name);
        create_file(data, &target, &planned.bytes_to_write(), cancel, |canonical_target| {
            if let Some(project_root) = project_root {
                let folder_files = pending::sample_folder(&folder);
                let proj = project::Project::load(project_root, None, canonical_target)?;
                let mut settings = proj.settings.clone();
                configure_starter(&planned, &folder_files, starter_mode, &mut settings);
                return Ok(Some((proj, settings)));
            }
            Ok(None)
        })
    }

    /// Generates a standalone `[Hitsounds]` (or `[Hitsounds N]`) difficulty that plays like the
    /// open difficulty's saved file: hit circles only, at the playfield centre, one per moment the
    /// source plays (slider edges and spinner ends included, slider body sounds left out), with
    /// the source's timing points kept byte for byte. It uses the sample files the source already
    /// uses and no mix or other sample file is written. Unsaved edits are refused (save first),
    /// and the open difficulty stays untouched on disk.
    pub fn create_hitsound_diff_from_current(&self) -> Result<PathBuf, String> {
        Self::create_saved(&self.shell.data_root, self.doc_session.project_root.as_deref(), &self.saved_source()?, &AtomicBool::new(false))
    }

    fn saved_source(&self) -> Result<PathBuf, String> {
        if self.is_busy() || self.is_stroke_open() {
            return Err("Finish the current operation before creating a Hitsounds diff.".into());
        }
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        if self.has_dirty_beatmap() || !doc.pending.is_empty() {
            return Err("Save the difficulty first: the Hitsounds diff is a copy of the saved difficulty.".into());
        }
        Ok(doc.path.clone())
    }
    pub fn begin_create_hitsound_diff(&mut self, reference: PathBuf, starter: project::HsStarterMode) -> Result<(), String> {
        self.queue_create(reference, Some(starter))
    }
    pub(super) fn begin_generate(&mut self) -> Result<(), String> {
        self.queue_create(self.saved_source()?, None)
    }
    /// Where the sessions of the mapset of `map` are. The practice map has a place of its own.
    pub(crate) fn sessions_of(&self, map: &Path) -> Option<PathBuf> {
        if crate::practice::is_practice_mapset_path(map) { crate::practice::practice_project_root_for(map) } else { self.doc_session.project_root.clone() }
    }
    fn queue_create(&mut self, path: PathBuf, starter: Option<project::HsStarterMode>) -> Result<(), String> {
        if self.is_mapset_busy() || self.has_disk_write_in_flight() || self.is_stroke_open() {
            return Err("Finish the current operation first.".into());
        }
        let data = self.shell.data_root.clone();
        let projects = self.sessions_of(&path);
        let generation = self.doc_session.document_generation;
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        self.jobs.jobs = Some(rx);
        self.jobs.busy = true;
        self.shell.status = "Creating Hitsounds difficulty…".into();
        self.bump_view_revision();
        std::thread::spawn(move || {
            let result = match starter {
                Some(mode) => Self::create_reference(&data, projects.as_deref(), &path, Some(mode), &cancel),
                None => Self::create_saved(&data, projects.as_deref(), &path, &cancel),
            };
            let _ = tx.send(crate::JobResult::Created(generation, cancel, result));
        });
        Ok(())
    }
    pub fn take_created_difficulty(&mut self) -> bool {
        std::mem::take(&mut self.doc_session.created_difficulty)
    }
    fn create_saved(data: &Path, project_root: Option<&Path>, path: &Path, cancel: &AtomicBool) -> Result<PathBuf, String> {
        let folder = path.parent().ok_or("Difficulty has no parent folder.")?;
        let _guard = reserve(data, path, cancel)?;
        let source_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("map.osu");
        let source_bytes = std::fs::read(path).map_err(|e| format!("Reading {source_name}: {e}"))?;
        let source_file = dawsu_osu_format::OsuFile::read(source_bytes).file;

        let mut sibling_entries: Vec<(String, Option<String>)> = Vec::new();
        for entry in std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten() {
            let p = entry.path();
            if !p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")) {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
            let version = std::fs::read(&p).ok().and_then(|bytes| dawsu_osu_format::OsuFile::from_bytes(bytes).value("Metadata", "Version"));
            sibling_entries.push((name.to_string(), version));
        }

        let (planned, file_name) = (1..=999u32)
            .find_map(|n| {
                let version = if n == 1 {
                    dawsu_hitsounding::generate::HITSOUNDS_VERSION.to_string()
                } else {
                    format!("{} {n}", dawsu_hitsounding::generate::HITSOUNDS_VERSION)
                };
                match dawsu_hitsounding::generate::hitsound_diff_circles(&source_file, source_name, &version, &sibling_entries) {
                    dawsu_hitsounding::generate::NewDiff::Planned { file, file_name } => Some((file, file_name)),
                    _ => None,
                }
            })
            .ok_or("Could not find a free Hitsounds difficulty name in this mapset.")?;

        // Check before writing: the new diff must play every moment of the source the same way.
        let folder_files = pending::sample_folder(folder);
        let decompile_std = |file: &dawsu_osu_format::OsuFile| match dawsu_hitsounding::decompile(file, &folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(hits) => Ok(hits),
            _ => Err("Choose an osu!standard difficulty to generate a Hitsounds diff from.".to_string()),
        };
        let planned_hits = decompile_std(&planned)?;
        let source_hits = decompile_std(&source_file)?;
        if !dawsu_hitsounding::generate::plays_like_source(&planned_hits, planned.format_version(), &source_hits, source_file.format_version()) {
            return Err("The Hitsounds diff would not play like the source difficulty. No files were written.".into());
        }

        let target = folder.join(&file_name);
        let bytes = planned.bytes_to_write();
        create_file(data, &target, &bytes, cancel, |canonical_target| {
            if let Some(project_root) = project_root {
                let proj = project::Project::load(project_root, None, canonical_target)?;
                let mut settings = proj.settings.clone();
                settings.hs_mode = Some(true);
                // All of its circles are dawsu!'s own, so one leaves the map with its last hit.
                settings.hs_circle_ownership = project::HsCircleOwnership::of_generated(&planned, &bytes);
                return Ok(Some((proj, settings)));
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/app_save_io/hs_diff.rs"]
mod tests;
