use super::*;
use crate::tests::until;
use crate::{Application, sample_checks};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::MomentId;
use dawsu_test_support::Scratch;
use std::time::Instant;

struct SessionCleanup(Option<PathBuf>);

impl Drop for SessionCleanup {
    fn drop(&mut self) {
        if let Some(map) = self.0.take() {
            if let Some(dir) = map.parent() {
                let _ = fs::remove_dir_all(dir);
            }
            if let Some(project) = practice_project_root_for(&map) {
                let _ = fs::remove_dir_all(project);
            }
            if let Some(backups) = practice_backups_dir_for(&map) {
                let _ = fs::remove_dir_all(backups);
            }
        }
    }
}

fn folder_file_count(path: &Path) -> usize {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let p = entry.path();
            if entry.file_type().is_ok_and(|ft| ft.is_dir()) { folder_file_count(&p) } else { 1 }
        })
        .sum()
}

#[test]
fn materialize_writes_six_healthy_files_passing_sample_checks() {
    let scratch = Scratch::new("practice-materialize");
    let hard = materialize_practice_mapset_in(scratch.dir(), None, PRACTICE_SESSION_MAX_AGE).expect("practice mapset writes cleanly");
    let dir = hard.parent().expect("session dir").to_path_buf();
    let expected = ["demo-song.wav", "drum-hitnormal.wav", "drum-hitclap.wav", "soft-hitwhistle.wav", HARD_FILENAME, NORMAL_FILENAME];
    for name in expected {
        assert!(dir.join(name).is_file(), "missing {name}");
    }
    for hs in ["drum-hitnormal.wav", "drum-hitclap.wav", "soft-hitwhistle.wav"] {
        let report = sample_checks::inspect_file(&dir.join(hs)).expect("valid wav");
        assert!(report.is_healthy(), "{hs} had issues: {:?}", report.issues);
    }
    let files: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
    let issues = sample_checks::audit_folder(&dir, &files, Some("demo-song.wav"));
    assert!(issues.is_empty(), "audit_folder reported issues: {issues:?}");
}

#[test]
fn path_matching_handles_verbatim_case_symlinks_missing_subpaths_and_prefixes() {
    let raw_root = practice_temp_root();
    let missing_child = raw_root.join("session-missing").join(HARD_FILENAME);
    assert!(is_practice_mapset_path(&missing_child));

    let canon_child = canonical_practice_temp_root().join("session-missing").join(HARD_FILENAME);
    assert!(is_practice_mapset_path(&canon_child));

    let sibling_prefix = std::env::temp_dir().join("dawsu-practice-other").join("session-1").join(HARD_FILENAME);
    assert!(!is_practice_mapset_path(&sibling_prefix));

    let scratch = Scratch::new("practice-canon-real");
    let hard = materialize_practice_mapset_in(scratch.dir(), None, PRACTICE_SESSION_MAX_AGE).unwrap();
    assert!(is_path_under_root(&hard, scratch.dir()));
    assert!(!is_path_under_root(&hard, &scratch.dir().with_file_name("dawsu-other")));

    if cfg!(windows) {
        assert!(is_path_under_root(Path::new(r"\\?\C:\Temp\dawsu-practice\session-1\Map.osu"), Path::new(r"c:\temp\DAWSU-PRACTICE")));
        assert!(!is_path_under_root(Path::new(r"\\?\C:\Temp\dawsu-practice-other\session-1\Map.osu"), Path::new(r"C:\Temp\dawsu-practice")));
    }

    // Canonical path under real practice_temp_root matches even when temp_dir() uses a short or
    // symlinked prefix (e.g. Windows 8.3 short name or macOS /var -> /private/var).
    let session_in_temp = materialize_practice_mapset(None).unwrap();
    let _cleanup = SessionCleanup(Some(session_in_temp.clone()));
    assert!(is_practice_mapset_path(&session_in_temp));
}

#[test]
fn stale_sessions_prune_while_canonical_active_session_and_other_dirs_stay() {
    let scratch = Scratch::new("practice-prune");
    let stale = materialize_practice_mapset_in(scratch.dir(), None, PRACTICE_SESSION_MAX_AGE).unwrap();
    let active = materialize_practice_mapset_in(scratch.dir(), None, PRACTICE_SESSION_MAX_AGE).unwrap();
    let stale_dir = stale.parent().unwrap().to_path_buf();
    let active_dir_canon = active.parent().unwrap().canonicalize().unwrap();
    let stale_project = practice_project_root_for(&stale).unwrap();
    let stale_backup = practice_backups_dir_for(&stale).unwrap();
    fs::create_dir_all(&stale_project).unwrap();
    fs::create_dir_all(&stale_backup).unwrap();
    fs::write(stale_project.join("session.json"), b"{}").unwrap();
    let non_session = scratch.path("custom-notes");
    fs::create_dir_all(&non_session).unwrap();

    std::thread::sleep(Duration::from_millis(45));

    let fresh = materialize_practice_mapset_in(scratch.dir(), Some(&active_dir_canon), Duration::from_millis(25)).unwrap();
    assert!(!stale_dir.exists(), "stale session dir should be pruned");
    assert!(!stale_project.exists(), "stale project dir should be pruned");
    assert!(!stale_backup.exists(), "stale backup dir should be pruned");
    assert!(active.parent().unwrap().exists(), "active session dir must stay");
    assert!(fresh.parent().unwrap().exists(), "fresh session dir must exist");
    assert!(non_session.exists(), "non-session dir must stay untouched");
}

#[test]
fn headless_practice_open_loads_cleanly_guards_dirty_and_writes_zero_data_root_files() {
    let data_scratch = Scratch::new("practice-data-root");
    let data_root = data_scratch.dir().to_path_buf();
    let mut app = Application::headless_with_projects(data_root.clone());

    app.request_open_practice_mapset();
    until(&mut app, "the job", |app| !app.is_busy());
    assert!(app.error().is_none(), "{:?}", app.error());

    let loaded_path = app.document().expect("practice doc open").path.clone();
    let _cleanup = SessionCleanup(Some(loaded_path.clone()));
    assert!(is_practice_mapset_path(&loaded_path));
    assert!(app.shell.warnings.is_empty(), "warnings: {:?}", app.shell.warnings);
    assert!(app.preferences().recent.is_empty());
    assert!(!app.has_original_snapshot());

    let doc = app.document().unwrap();
    assert_eq!(doc.difficulties.len(), 2);
    assert!(!doc.composer.lanes.is_empty());
    assert!(!doc.composer.hitsounds().moments().is_empty());

    let deadline = Instant::now() + Duration::from_secs(60);
    while app.is_song_loading() {
        app.poll();
        assert!(Instant::now() < deadline, "song decode did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!app.playback.waveform.is_empty(), "expected decoded song waveform");

    // Dirty-edit guard refuses re-opening while dirty and preserves edits.
    app.doc_session.document.as_mut().unwrap().composer.apply("Test edit", |hits| {
        hits.add_hit(
            MomentId(0),
            SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Finish), index: dawsu_foundation::CustomIndex::new(0) },
        );
    });
    assert!(app.is_dirty());
    app.request_open_practice_mapset();
    assert!(app.error().is_some());
    assert_eq!(app.document().unwrap().path, loaded_path);
    app.set_error(None);

    // Save, switch to [Normal].osu, and close: data_root stays free of practice artifacts.
    app.save();
    until(&mut app, "the job", |app| !app.is_busy());
    assert!(app.error().is_none(), "{:?}", app.error());

    let normal_path = loaded_path.parent().unwrap().join(NORMAL_FILENAME);
    app.request_open(normal_path);
    until(&mut app, "the job", |app| !app.is_busy());
    assert!(app.error().is_none(), "{:?}", app.error());
    assert!(app.preferences().recent.is_empty());

    app.close_document();
    // Give the original_snapshot background check (never spawned for practice) no chance to race.
    std::thread::sleep(Duration::from_millis(40));

    assert_eq!(folder_file_count(&data_root.join("original-snapshots")), 0);
    assert_eq!(folder_file_count(&data_root.join("projects")), 0);
    assert_eq!(folder_file_count(&data_root.join("recovery")), 0);
    assert_eq!(folder_file_count(&data_root.join("backups")), 0);
    let session_dirs = fs::read_dir(data_root.join("sessions")).map(|entries| entries.count()).unwrap_or(0);
    assert_eq!(session_dirs, 0, "Presence::drop must clean up empty sessions/<hash> dirs");
}

#[test]
fn a_hit_deleted_in_hitsounds_made_from_the_practice_map_goes_there_too() {
    for exports in [0, 1, 2] {
        let scratch = Scratch::new("practice-generated");
        let mut app = Application::headless_with_projects(scratch.dir().to_path_buf());
        app.request_open_practice_mapset();
        until(&mut app, "the practice map", |app| !app.is_busy());
        let hard = app.document().unwrap().path.clone();
        let _cleanup = SessionCleanup(Some(hard.clone()));
        if exports == 0 {
            app.generate_hitsound_diff();
        }
        for again in 0..exports {
            // The second one brings a circle that the first one did not have.
            if again == 1 {
                let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(0) };
                app.doc_session.document.as_mut().unwrap().composer.add(5500., clap, 80, 1.);
                app.save();
                until(&mut app, "the Save of the clap", |app| !app.is_busy());
            }
            app.request_export_preview(crate::ExportOptions { base: true, ..Default::default() }).unwrap();
            until(&mut app, "the check", |app| app.export_status().preview.is_some());
            let id = app.export_status().preview.unwrap().id;
            app.run_export(id).unwrap();
            until(&mut app, "the Export", |app| !app.is_busy());
        }
        until(&mut app, "the new difficulty", |app| !app.is_busy());
        let made = app.document().unwrap().difficulties.iter().find(|path| path.to_string_lossy().ends_with("[Hitsounds].osu")).cloned();
        let hitsounds = made.unwrap_or_else(|| app.document().unwrap().path.clone());
        app.request_open(hitsounds.clone());
        until(&mut app, "the open", |app| !app.is_busy() && app.document().is_some_and(|document| document.path == hitsounds));
        let time = if exports == 2 { 5500. } else { 1500. };
        let has = || fs::read_to_string(&hitsounds).unwrap().lines().any(|line| line.starts_with(&format!("256,192,{time},")));
        assert!(has(), "{exports}: {:?}", app.error());
        app.doc_session.document.as_mut().unwrap().composer.apply("Delete", |hits| {
            let id = (0..hits.moments().len()).map(MomentId).find(|id| hits.moment(*id).time().ms() == time).unwrap();
            for lane in hits.moment(id).hits().cloned().collect::<Vec<_>>() {
                hits.remove_hit(id, &lane);
            }
        });
        app.save();
        until(&mut app, "the Save", |app| !app.is_busy());
        assert_eq!((app.error(), app.is_dirty(), has()), (None, false, false), "{exports} Exports");
    }
}
