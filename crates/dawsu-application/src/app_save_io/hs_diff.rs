use crate::{Application, pending, project};
use dawsu_foundation::SampleIdentity;
use std::path::{Path, PathBuf};

impl Application {
    /// Creates a new byte-preserving `[Hitsounds]` difficulty cloned from `sibling_path` (keeping
    /// CRLF, BOM, non-UTF-8 lines, timing points, and bookmarks) and optionally seeds its
    /// [`project::Project`] for a beginner starter path (`CustomOnly` or `Default12`).
    ///
    /// When `reuse_existing` is `true` and a hitsound diff already exists in the folder, returns
    /// that path without touching or overwriting its saved project.
    pub fn create_hitsound_diff(&self, sibling_path: &Path, reuse_existing: bool, starter_mode: Option<project::HsStarterMode>) -> Result<PathBuf, String> {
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
            // Prefer an osu!standard (mode 0) difficulty as the timing reference when picking from a folder.
            let chosen = diffs
                .iter()
                .find(|p| {
                    std::fs::read(p)
                        .ok()
                        .map(|bytes| dawsu_osu_format::OsuFile::read(bytes).file)
                        .is_some_and(|f| f.general("Mode").and_then(|m| m.trim().parse::<u8>().ok()).unwrap_or(0) == 0)
                })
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
        if source_mode != 0 {
            return Err("Choose an osu!standard difficulty as the timing reference for a Hitsounds diff.".into());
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
        dawsu_foundation::safe_write::create(&target, &planned.to_bytes()).map_err(|e| format!("Writing {file_name}: {e}"))?;

        let canonical_target = target.canonicalize().unwrap_or_else(|_| target.clone());
        if let Some(project_root) = self.project_root.as_deref() {
            let folder_files = pending::sample_folder(&folder);
            let mut proj = project::Project::load(project_root, None, &canonical_target)?;
            let mut settings = proj.settings.clone();
            settings.hs_mode = Some(true);
            if let Some(mode) = starter_mode {
                settings.starter_mode = Some(mode);
                if let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&planned, &folder_files, &|| false, &mut |_, _| {}) {
                    match mode {
                        project::HsStarterMode::CustomOnly | project::HsStarterMode::Vst3Kit => {
                            let all_hidden: std::collections::BTreeSet<String> = hits.lanes().iter().map(|lane| project::lane_key(&lane.identity)).collect();
                            settings.hidden_lanes = Some(all_hidden);
                            settings.lane_layout = Some(project::LaneLayout { plain_list: true, ..Default::default() });
                            let mut choices = settings.export_choices.unwrap_or_default();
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
            proj.save(settings)?;
        }

        Ok(canonical_target)
    }

    /// Generates a standalone `[Hitsounds]` (or `[Hitsounds N]`) difficulty that plays exactly
    /// like the open difficulty's saved file: its timing points and hit objects are kept byte for
    /// byte, so it uses the sample files the source already uses and no mix or other sample file
    /// is written. Unsaved edits are refused (save first), and the open difficulty stays
    /// untouched on disk.
    pub fn create_hitsound_diff_from_current(&self) -> Result<PathBuf, String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current operation before creating a Hitsounds diff.".into());
        }
        let doc = self.document.as_ref().ok_or("Open a difficulty first.")?;
        if self.has_dirty_beatmap() || !doc.pending.is_empty() {
            return Err("Save the difficulty first: the Hitsounds diff is a copy of the saved difficulty.".into());
        }
        let folder = doc.path.parent().ok_or("Difficulty has no parent folder.")?;
        let source_name = doc.path.file_name().and_then(|n| n.to_str()).unwrap_or("map.osu");
        let source_bytes = std::fs::read(&doc.path).map_err(|e| format!("Reading {source_name}: {e}"))?;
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
                match dawsu_hitsounding::generate::hitsound_diff_like_source(&source_file, source_name, &version, &sibling_entries) {
                    dawsu_hitsounding::generate::NewDiff::Planned { file, file_name } => Some((file, file_name)),
                    _ => None,
                }
            })
            .ok_or("Could not find a free Hitsounds difficulty name in this mapset.")?;

        // Check before writing: the new diff must play every moment of the source the same way.
        let folder_files = pending::sample_folder(folder);
        let played = |file: &dawsu_osu_format::OsuFile| match dawsu_hitsounding::decompile(file, &folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(hits) => Ok(hits.moments().to_vec()),
            _ => Err("Choose an osu!standard difficulty to generate a Hitsounds diff from.".to_string()),
        };
        if played(&planned)? != played(&source_file)? {
            return Err("The Hitsounds diff would not play like the source difficulty. No files were written.".into());
        }

        let target = folder.join(&file_name);
        dawsu_foundation::safe_write::create(&target, &planned.to_bytes()).map_err(|e| format!("Writing {file_name}: {e}"))?;

        let canonical_target = target.canonicalize().unwrap_or(target);
        if let Some(project_root) = self.project_root.as_deref() {
            let mut proj = project::Project::load(project_root, None, &canonical_target)?;
            let mut settings = proj.settings.clone();
            settings.hs_mode = Some(true);
            proj.save(settings)?;
        }
        Ok(canonical_target)
    }
}

fn is_existing_hs_diff(file: &dawsu_osu_format::OsuFile, version: Option<&str>) -> bool {
    crate::desktop_services::is_hs_version_name(version.unwrap_or(""), !file.hit_objects().is_empty())
}

#[cfg(test)]
mod tests {
    use crate::Application;
    use dawsu_test_support::Scratch;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const WAV: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    const SOURCE: &str = "Artist - Song (Mapper) [Hard].osu";

    fn open(app: &mut Application, path: PathBuf) {
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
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

    fn names(folder: &Path) -> BTreeSet<String> {
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    /// Every moment's time and each hit with its volume, read the way the editor reads them.
    fn played(path: &Path, folder_files: &[String]) -> Vec<(i64, Vec<(String, i32)>)> {
        let file = dawsu_osu_format::OsuFile::read(std::fs::read(path).unwrap()).file;
        let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, folder_files, &|| false, &mut |_, _| {}) else {
            panic!("decompile failed for {}", path.display());
        };
        hits.moments()
            .iter()
            .map(|m| {
                let mut layers: Vec<(String, i32)> = m.hits().map(|h| (format!("{h:?}"), m.hit_volume(h))).collect();
                layers.sort();
                ((m.time().ms() * 1000.0).round() as i64, layers)
            })
            .collect()
    }

    #[test]
    fn generating_from_a_ranked_diff_writes_no_sample_files_and_plays_like_the_source() {
        let scratch = Scratch::new("hs-diff-no-mixes");
        let folder = ranked_copy(&scratch);
        let source = folder.join(SOURCE);
        let source_bytes = std::fs::read(&source).unwrap();
        let before = names(&folder);

        let mut app = Application::headless();
        app.project_root = Some(scratch.path("projects"));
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

        // Opened in the app, it is a Hitsounds diff with the source's moments.
        open(&mut app, created);
        let doc = app.document().unwrap();
        assert!(doc.hs_mode);
        assert!(doc.composer.hitsounds().moments() == source_moments.as_slice(), "the editor reads the same moments");
    }

    #[test]
    fn unsaved_edits_are_refused_and_nothing_is_written() {
        let scratch = Scratch::new("hs-diff-no-mixes-dirty");
        let folder = ranked_copy(&scratch);
        let before = names(&folder);

        let mut app = Application::headless();
        app.project_root = Some(scratch.path("projects"));
        open(&mut app, folder.join(SOURCE));
        assert!(app.toggle_step_hit(0, 1250.0), "the edit lands");
        assert!(app.has_dirty_beatmap());
        let error = app.create_hitsound_diff_from_current().unwrap_err();
        assert!(error.starts_with("Save the difficulty first"), "{error}");
        assert_eq!(names(&folder), before, "nothing is written");
    }
}
