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
        crate::original_snapshot::record_map(data, target, true)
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
    ///
    /// When `reuse_existing` is `true` and a hitsound diff already exists in the folder, returns
    /// that path without touching or overwriting its saved project.
    pub fn create_hitsound_diff(&self, sibling_path: &Path, reuse_existing: bool, starter_mode: Option<project::HsStarterMode>) -> Result<PathBuf, String> {
        Self::create_reference(
            &self.shell.data_root,
            self.doc_session.project_root.as_deref(),
            sibling_path,
            reuse_existing,
            starter_mode,
            &AtomicBool::new(false),
        )
    }

    fn create_reference(
        data: &Path,
        project_root: Option<&Path>,
        sibling_path: &Path,
        reuse_existing: bool,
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
                    .map(|bytes| dawsu_osu_format::OsuFile::read(bytes).file)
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
            let file = dawsu_osu_format::OsuFile::read(bytes).file;
            let version = file.value("Metadata", "Version");
            if reuse_existing && is_existing_hs_diff(&file, version.as_deref()) {
                return Ok(p.clone());
            }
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
        create_file(data, &target, &planned.to_bytes(), cancel, |canonical_target| {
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
    fn queue_create(&mut self, path: PathBuf, starter: Option<project::HsStarterMode>) -> Result<(), String> {
        if self.is_mapset_busy() || self.has_disk_write_in_flight() || self.is_stroke_open() {
            return Err("Finish the current operation first.".into());
        }
        let data = self.shell.data_root.clone();
        let projects = self.doc_session.project_root.clone();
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
                Some(mode) => Self::create_reference(&data, projects.as_deref(), &path, false, Some(mode), &cancel),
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
            let version = std::fs::read(&p).ok().and_then(|bytes| dawsu_osu_format::OsuFile::read(bytes).file.value("Metadata", "Version"));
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
        create_file(data, &target, &planned.to_bytes(), cancel, |canonical_target| {
            if let Some(project_root) = project_root {
                let proj = project::Project::load(project_root, None, canonical_target)?;
                let mut settings = proj.settings.clone();
                settings.hs_mode = Some(true);
                return Ok(Some((proj, settings)));
            }
            Ok(None)
        })
    }
}

fn is_existing_hs_diff(file: &dawsu_osu_format::OsuFile, version: Option<&str>) -> bool {
    crate::desktop_services::is_hs_version_name(version.unwrap_or(""), !file.hit_objects().is_empty())
}

#[cfg(test)]
mod tests {
    use crate::Application;
    use crate::project;
    use dawsu_test_support::Scratch;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const WAV: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    const SOURCE: &str = "Artist - Song (Mapper) [Hard].osu";

    fn open(app: &mut Application, path: PathBuf) {
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    }

    /// A copy of the ranked-style fixture (stacked additions, volume and index changes, a slider,
    /// a spinner and a custom file name) with the custom samples it names.
    fn ranked_copy(scratch: &Scratch) -> PathBuf {
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/hs-diff-no-mixes").join(SOURCE);
        std::fs::copy(&fixture, folder.join(SOURCE)).unwrap();
        for name in ["soft-hitnormal.wav", "soft-hitwhistle.wav", "soft-hitclap.wav", "soft-hitnormal2.wav", "soft-hitwhistle2.wav", "clap-custom.wav"] {
            std::fs::write(folder.join(name), WAV).unwrap();
        }
        folder
    }

    #[test]
    fn create_rejects_an_in_flight_keysound_write() {
        let mut app = Application::headless();
        let (_tx, rx) = std::sync::mpsc::channel();
        app.jobs.async_jobs.keysounds_bounce = Some(rx);
        assert!(app.begin_create_hitsound_diff("unused.osu".into(), project::HsStarterMode::Default12).is_err());
        assert!(app.jobs.jobs.is_none());
    }

    #[test]
    fn delayed_capture_blocks_only_the_worker_and_creates_once() {
        for mode in [project::HsStarterMode::CustomOnly, project::HsStarterMode::Default12] {
            let scratch = Scratch::new("hs-create-locked");
            let folder = ranked_copy(&scratch);
            let mut app = Application::headless();
            app.shell.data_root = scratch.path("data");
            let guard = crate::original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
            let before = names(&folder);
            app.begin_create_hitsound_diff(folder.join(SOURCE), mode).unwrap();
            assert!(app.begin_create_hitsound_diff(folder.join(SOURCE), mode).is_err());
            for _ in 0..5 {
                app.poll();
                assert!(app.is_busy());
            }
            assert_eq!(names(&folder), before);
            drop(guard);
            let until = Instant::now() + Duration::from_secs(30);
            while app.jobs.busy {
                app.poll();
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
            assert!(app.doc_session.document.is_some());
            assert_eq!(names(&folder).difference(&before).count(), 1);
        }
    }

    #[test]
    fn failed_snapshot_does_not_leave_starter_settings_for_the_next_attempt() {
        for existing in [false, true] {
            let scratch = Scratch::new("hs-late-failure");
            let folder = ranked_copy(&scratch);
            let target = folder.join("Trial.osu");
            let projects = scratch.path("projects");
            let data = scratch.path("blocked");
            std::fs::write(&data, b"not a directory").unwrap();
            let cancel = super::AtomicBool::new(false);
            let mut session = PathBuf::new();
            let mut before = None;
            let result = super::create_file(&data, &target, b"trial", &cancel, |path| {
                let mut proj = project::Project::load(&projects, None, path)?;
                session = proj.path().to_owned();
                if existing {
                    let mut old = proj.settings.clone();
                    old.zoom = Some(0.7);
                    proj.save(old)?;
                    before = Some(std::fs::read(&session).unwrap());
                }
                let mut settings = proj.settings.clone();
                settings.starter_mode = Some(project::HsStarterMode::Vst3Kit);
                Ok(Some((proj, settings)))
            });
            assert!(result.is_err());
            assert!(!target.exists());
            assert_eq!(std::fs::read(&session).ok().as_ref().map(Vec::len), before.as_ref().map(Vec::len));
            assert_eq!(std::fs::read(&session).ok(), before);
            assert_eq!(session.with_extension("offset-v2").exists(), existing);
            let good = scratch.path("retry-data");
            let _guard = crate::original_snapshot::writer(&good, &folder).unwrap();
            super::create_file(&good, &target, b"retry", &cancel, |path| {
                let proj = project::Project::load(&projects, None, path)?;
                let mut settings = proj.settings.clone();
                assert!(settings.starter_mode.is_none());
                settings.starter_mode = Some(project::HsStarterMode::Default12);
                Ok(Some((proj, settings)))
            })
            .unwrap();
            let saved = project::Project::load(&projects, None, &target.canonicalize().unwrap()).unwrap();
            assert_eq!(saved.settings.starter_mode, Some(project::HsStarterMode::Default12));
        }
    }

    #[test]
    fn cancelling_configured_starter_preserves_concurrent_changes() {
        let scratch = Scratch::new("hs-late-cancel");
        let folder = ranked_copy(&scratch);
        let target = folder.join("Trial.osu");
        let projects = scratch.path("projects");
        let data = scratch.path("data");
        let cancel = super::AtomicBool::new(false);
        let mut session = PathBuf::new();
        let err = super::create_file(&data, &target, b"trial", &cancel, |path| {
            let proj = project::Project::load(&projects, None, path)?;
            session = proj.path().to_owned();
            let mut settings = proj.settings.clone();
            settings.starter_mode = Some(project::HsStarterMode::Vst3Kit);
            std::fs::write(path, b"external map").unwrap();
            cancel.store(true, super::Ordering::Relaxed);
            Ok(Some((proj, settings)))
        })
        .unwrap_err();
        assert!(err.contains("cancelled"));
        assert!(!session.exists());
        assert_eq!(std::fs::read(&target).unwrap(), b"external map");

        let mut proj = project::Project::load(&projects, None, &target.canonicalize().unwrap()).unwrap();
        let mut settings = proj.settings.clone();
        settings.starter_mode = Some(project::HsStarterMode::CustomOnly);
        let error = proj
            .save_and_finish(settings, || {
                std::fs::write(&session, b"external settings").unwrap();
                Err("snapshot failed".into())
            })
            .unwrap_err();
        assert!(error.contains("Could not safely restore"));
        assert_eq!(std::fs::read(session).unwrap(), b"external settings");
    }

    #[test]
    fn cancelled_generate_releases_reservation_and_retry_opens_once() {
        let scratch = Scratch::new("generate-cancel");
        let folder = ranked_copy(&scratch);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, folder.join(SOURCE));
        let before = names(&folder);
        let guard = crate::original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
        app.generate_hitsound_diff();
        app.poll();
        assert!(app.is_busy());
        app.cancel_job();
        drop(guard);
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(names(&folder), before);
        app.shell.error = None;
        app.generate_hitsound_diff();
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(names(&folder).difference(&before).count(), 1);
        assert!(app.take_created_difficulty());
        assert!(!app.take_created_difficulty());
    }
    #[test]
    fn failed_capture_keeps_start_reference_untouched() {
        let scratch = Scratch::new("hs-create-failed");
        let folder = ranked_copy(&scratch);
        let mut app = Application::headless();
        app.shell.data_root = scratch.path("data");
        std::fs::create_dir_all(&app.shell.data_root).unwrap();
        std::fs::write(app.shell.data_root.join("original-snapshots"), b"blocked").unwrap();
        let before = names(&folder);
        app.begin_create_hitsound_diff(folder.join(SOURCE), project::HsStarterMode::Default12).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_some());
        assert_eq!(names(&folder), before);
    }

    fn names(folder: &Path) -> BTreeSet<String> {
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    /// Every moment's time and each hit with its volume, read the way the editor reads them.
    fn played(path: &Path, folder_files: &[String]) -> Vec<(i64, Vec<(String, i32)>)> {
        let file = dawsu_osu_format::OsuFile::read(std::fs::read(path).unwrap()).file;
        let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, folder_files, &|| false, &mut |_, _| {}) else {
            panic!("decompile failed for {}", path.display());
        };
        let mut played: Vec<(i64, Vec<(String, i32)>)> = hits
            .moments()
            .iter()
            .map(|m| {
                let mut layers: Vec<(String, i32)> = m.hits().map(|h| (format!("{h:?}"), m.hit_volume(h))).collect();
                layers.sort();
                ((m.time().ms() * 1000.0).round() as i64, layers)
            })
            .collect();
        // In time order, whichever object plays a moment.
        played.sort();
        played
    }

    #[test]
    fn generating_from_a_ranked_diff_writes_no_sample_files_and_plays_like_the_source() {
        let scratch = Scratch::new("hs-diff-no-mixes");
        let folder = ranked_copy(&scratch);
        let source = folder.join(SOURCE);
        let source_bytes = std::fs::read(&source).unwrap();
        let before = names(&folder);

        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, source.clone());
        let source_moments = app.document().unwrap().composer.hitsounds().moments().to_vec();
        let created = app.create_hitsound_diff_from_current().unwrap();

        assert_eq!(std::fs::read(&source).unwrap(), source_bytes, "the source diff stays byte-identical");
        let after = names(&folder);
        let added: Vec<&String> = after.difference(&before).collect();
        let created_name = created.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(added, vec![&created_name], "only the new .osu is written, no mixes or samples");

        let folder_files = crate::pending::sample_folder(&folder);
        assert_eq!(played(&created, &folder_files), played(&source, &folder_files), "the Hitsounds diff plays like the source");
        let file = dawsu_osu_format::OsuFile::read(std::fs::read(&created).unwrap()).file;
        assert_eq!(file.value("Metadata", "Version").as_deref(), Some("Hitsounds"));
        assert_eq!(file.value("Metadata", "BeatmapID").as_deref(), Some("0"));

        assert_centred_circles_only(&file);

        // Opened in the app, it is a Hitsounds diff that plays the source's moments.
        open(&mut app, created);
        let doc = app.document().unwrap();
        assert!(doc.hs_mode);
        let editor = |moments: &[dawsu_hitsounding::model::Moment]| {
            let mut out: Vec<(i64, Vec<(String, i32)>)> = moments
                .iter()
                .map(|m| {
                    let mut layers: Vec<(String, i32)> = m.hits().map(|h| (format!("{h:?}"), m.hit_volume(h))).collect();
                    layers.sort();
                    (m.time().ms().round() as i64, layers)
                })
                .collect();
            out.sort();
            out
        };
        assert_eq!(editor(doc.composer.hitsounds().moments()), editor(&source_moments), "the editor reads the same moments");
    }

    /// Every hit object is a hit circle (type 1, no new combo) at the playfield centre.
    fn assert_centred_circles_only(file: &dawsu_osu_format::OsuFile) {
        let objects = file.hit_objects();
        assert!(!objects.is_empty());
        for o in &objects {
            let text = file.line_text(o.line()).unwrap();
            assert!(matches!(o.kind(), dawsu_osu_format::ObjectKind::Circle), "only circles: {text}");
            assert_eq!((o.x(), o.y(), o.type_bits()), (256.0, 192.0, 1), "a centred circle, no new combo: {text}");
        }
        let times: Vec<f64> = objects.iter().map(|o| o.time()).collect();
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "circles are in time order: {times:?}");
    }

    const SLIDERS: &str = "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Soft\r\nMode: 0\r\n\r\n\
[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Insane\r\nBeatmapID:77\r\n\r\n\
[Difficulty]\r\nHPDrainRate:5\r\nCircleSize:4\r\nOverallDifficulty:7\r\nApproachRate:9\r\nSliderMultiplier:1\r\nSliderTickRate:1\r\n\r\n\
[TimingPoints]\r\n0,500,4,2,1,70,1,0\r\n4800,-100,4,1,2,45,0,0\r\n7500,-100,4,3,0,85,0,0\r\n8800,-100,4,2,1,60,0,0\r\n\r\n\
[HitObjects]\r\n\
256,192,3000,5,2,0:0:0:0:\r\n\
100,100,4000,6,0,L|200:100,3,100,2|8|4|0,1:2|2:3:2:60|0:0|3:0,0:0:0:0:\r\n\
300,300,6000,2,8,B|350:300,1,100,,,2:3:2:70:clap-custom.wav\r\n\
256,192,7000,12,4,8000,1:0:0:0:\r\n\
50,50,8500,5,8,2:2:0:0:\r\n\
400,200,9000,1,2,0:0:0:0:\r\n\
120,80,9000,1,8,3:0:0:0:\r\n";

    #[test]
    fn generated_diff_is_centred_circles_with_each_moment_of_sliders_and_spinners() {
        let scratch = Scratch::new("hs-diff-circles");
        let folder = ranked_copy(&scratch);
        for name in ["normal-hitclap2.wav", "drum-hitwhistle2.wav", "soft-hitfinish2.wav"] {
            std::fs::write(folder.join(name), WAV).unwrap();
        }
        let source = folder.join("Artist - Song (Mapper) [Insane].osu");
        std::fs::write(&source, SLIDERS).unwrap();
        let before = names(&folder);

        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, source.clone());
        let created = app.create_hitsound_diff_from_current().unwrap();

        assert_eq!(std::fs::read(&source).unwrap(), SLIDERS.as_bytes(), "the source diff stays byte-identical");
        let after = names(&folder);
        let added: Vec<&String> = after.difference(&before).collect();
        let created_name = created.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(added, vec![&created_name], "only the new .osu is written, no mixes or samples");

        let file = dawsu_osu_format::OsuFile::read(std::fs::read(&created).unwrap()).file;
        assert_centred_circles_only(&file);
        // One circle per moment: a circle, 4 edges of the 3-slide slider, 2 edges of the other,
        // the spinner end, a circle, and both circles at 9000.
        let times: Vec<f64> = file.hit_objects().iter().map(|o| o.time()).collect();
        assert_eq!(times, vec![3000.0, 4000.0, 4500.0, 5000.0, 5500.0, 6000.0, 6500.0, 8000.0, 8500.0, 9000.0, 9000.0]);
        let source_file = dawsu_osu_format::OsuFile::read(SLIDERS.as_bytes().to_vec()).file;
        assert_eq!(file.value("General", "StackLeniency").as_deref(), Some("0"), "generated hitsound diff disables stacking");
        let tp_lines = |f: &dawsu_osu_format::OsuFile| -> Vec<Option<String>> { f.timing_points().iter().map(|tp| f.line_text(tp.line())).collect() };
        assert_eq!(tp_lines(&file), tp_lines(&source_file), "timing points are kept byte-for-byte");

        let folder_files = crate::pending::sample_folder(&folder);
        assert_eq!(played(&created, &folder_files), played(&source, &folder_files), "each moment plays the source's hits at its volume");
    }

    #[test]
    fn unsaved_edits_are_refused_and_nothing_is_written() {
        let scratch = Scratch::new("hs-diff-no-mixes-dirty");
        let folder = ranked_copy(&scratch);
        let before = names(&folder);

        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, folder.join(SOURCE));
        assert!(app.toggle_step_hit(0, 1250.0), "the edit lands");
        assert!(app.has_dirty_beatmap());
        let error = app.create_hitsound_diff_from_current().unwrap_err();
        assert!(error.starts_with("Save the difficulty first"), "{error}");
        assert_eq!(names(&folder), before, "nothing is written");
    }
}
