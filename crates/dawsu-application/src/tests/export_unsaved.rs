//! Export "into the mapset" with unsaved edits writes the same target bytes as Save, then Export
//! (owner check on test build 4, 2026-12-11). Practice mapset copies in a scratch folder only.
//! A repeat Export, with or without a Save between, changes nothing (queue task
//! R-EXPORT-REPEAT-INDEX).

use super::*;

/// The `[Normal].osu` target of the open practice mapset.
fn normal_target(app: &Application) -> PathBuf {
    let targets = app.export_targets();
    targets.iter().find(|path| path.to_string_lossy().ends_with(crate::practice::NORMAL_FILENAME)).cloned().unwrap_or_else(|| panic!("{targets:?}"))
}

/// `[Normal]` and the `[Easy]` copy of it a test adds to the practice mapset.
fn normal_and_easy_targets(app: &Application) -> Vec<PathBuf> {
    let targets = app.export_targets();
    assert_eq!(targets.len(), 2, "{targets:?}");
    targets
}

/// A fresh practice mapset in its own scratch folder, opened on `[Hard]`, with a drum clap added
/// to the first circle (1000 ms) and not saved.
fn edited(name: &str) -> (Scratch, Application, PathBuf) {
    edited_at(name, &[1000])
}

/// `edited`, with the drum clap added to the circle at each of `times` (ms).
fn edited_at(name: &str, times: &[i64]) -> (Scratch, Application, PathBuf) {
    let scratch = Scratch::new(name);
    let hard = crate::practice::materialize_practice_mapset_in(&scratch.path("songs"), None, Duration::from_secs(3600)).unwrap();
    let mut app = Application::headless();
    let data = scratch.path("data");
    app.shell.data_root = data.clone();
    app.doc_session.project_root = Some(data.join("projects"));
    open(&mut app, hard.clone());
    add_claps(&mut app, times);
    (scratch, app, hard)
}

fn add_claps(app: &mut Application, times: &[i64]) {
    let moments = app.document().unwrap().composer.hitsounds().moments();
    let at: Vec<usize> =
        times.iter().map(|&ms| moments.iter().position(|m| m.time().ms().round() as i64 == ms).unwrap_or_else(|| panic!("a moment at {ms} ms"))).collect();
    app.doc_session
        .document
        .as_mut()
        .unwrap()
        .composer
        .history
        .apply("Add clap", true, |hits| {
            for &moment in &at {
                hits.add_hit(dawsu_hitsounding::MomentId(moment), skin(SampleSet::Drum, Hitsound::Clap));
            }
            Ok::<_, ()>(())
        })
        .unwrap();
    assert!(app.is_dirty());
}

/// One Export into `[Normal]` with the default options: preview until current, then write with
/// backups in the scratch folder. Answers the default copies the review listed.
fn export_into_normal(scratch: &Scratch, app: &mut Application) -> Vec<String> {
    export_into_normal_with(scratch, app, false)
}

/// The review of an Export into `[Normal]`, run until current: its id and its default copies,
/// each chosen to be written when `write_copies`.
fn review_into_normal(app: &mut Application, write_copies: bool) -> (u64, Vec<String>) {
    let targets = vec![normal_target(app)];
    review_into(app, targets, write_copies)
}

/// `review_into_normal` into `targets`.
fn review_into(app: &mut Application, targets: Vec<PathBuf>, write_copies: bool) -> (u64, Vec<String>) {
    let options = crate::ExportOptions { targets, ..crate::ExportOptions::default() };
    for _ in 0..20 {
        app.request_export_preview(options.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.export_status().running || app.export_status().waiting {
            app.poll();
            assert!(Instant::now() < deadline, "preview did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        if !app.export_status().stale {
            break;
        }
    }
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.expect("a finished preview");
    let (id, copies) = (preview.id, preview.default_copies.iter().map(|copy| copy.file_name.clone()).collect::<Vec<_>>());
    for name in copies.iter().filter(|_| write_copies) {
        app.choose_default_copy(Some(name), true);
    }
    (id, copies)
}

/// Writes the review `id` with backups in the scratch folder and waits for the write.
fn write_review(scratch: &Scratch, app: &mut Application, id: u64) {
    app.run_export_in(id, scratch.path("export-backups")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline, "export did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `export_into_normal`, with every default copy the review lists written when `write_copies`.
fn export_into_normal_with(scratch: &Scratch, app: &mut Application, write_copies: bool) -> Vec<String> {
    let (id, copies) = review_into_normal(app, write_copies);
    write_review(scratch, app, id);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(app.export_status().write_error, None);
    copies
}

#[test]
fn immediate_save_waits_for_the_original_and_never_recaptures_saved_bytes() {
    let (scratch, mut app, hard) = edited("first-save-locked");
    let folder = hard.parent().unwrap();
    let before = std::fs::read(&hard).unwrap();
    let reservation = crate::original_snapshot::lock(&app.shell.data_root, folder).unwrap();
    app.save_with_backups(scratch.path("backups"));
    for _ in 0..5 {
        app.poll();
        assert!(app.is_busy());
    }
    assert_eq!(std::fs::read(&hard).unwrap(), before);
    drop(reservation);
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.jobs.busy || app.save_review_pending() {
        app.poll();
        if app.save_review_pending() {
            app.answer_save_review(true);
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_ne!(std::fs::read(&hard).unwrap(), before);
    let snapshot = crate::original_snapshot::snapshot_dir(&app.shell.data_root, folder);
    assert_eq!(std::fs::read(snapshot.join(hard.file_name().unwrap())).unwrap(), before);
}
#[test]
fn export_with_unsaved_edits_writes_the_same_target_as_save_then_export() {
    // Export before Save: the unsaved clap reaches [Normal]; [Hard] on disk stays as it was.
    let (unsaved, mut app, hard) = edited("export-unsaved-before-save");
    let normal = normal_target(&app);
    let hard_before = std::fs::read(&hard).unwrap();
    let normal_before = std::fs::read(&normal).unwrap();
    export_into_normal(&unsaved, &mut app);
    let from_unsaved = std::fs::read(&normal).unwrap();
    assert_ne!(from_unsaved, normal_before, "Export wrote the clap into [Normal]");
    assert_eq!(std::fs::read(&hard).unwrap(), hard_before, "Export never saves the source");
    assert!(app.is_dirty(), "the edit is still unsaved");

    // Save first, then Export, on a fresh copy: the same [Normal] bytes as Export before Save.
    let (saved, mut app, saved_hard) = edited("export-unsaved-after-save");
    save_through_summary(&mut app, saved.path("save-backups"));
    assert!(!app.is_dirty());
    assert_ne!(std::fs::read(&saved_hard).unwrap(), hard_before, "Save wrote the clap into [Hard]");
    export_into_normal(&saved, &mut app);
    assert!(std::fs::read(normal_target(&app)).unwrap() == from_unsaved, "Export before Save and Save-then-Export differ");
}

/// The sample files in the mapset folder, with their bytes.
fn folder_samples(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| [".wav", ".ogg", ".mp3"].iter().any(|ext| name.to_ascii_lowercase().ends_with(ext)))
        .map(|name| (name.clone(), std::fs::read(root.join(&name)).unwrap()))
        .collect()
}

/// The first Export wrote this hit on a custom index (`drum-hitnormal<N>.wav`, N >= 2) and held
/// its default copies back: no file under their names.
fn assert_held_back_on_a_custom_index(root: &Path, copies: &[String]) {
    let samples = folder_samples(root);
    let custom = samples.keys().filter_map(|name| name.strip_prefix("drum-hitnormal")?.strip_suffix(".wav")?.parse::<u32>().ok()).any(|index| index >= 2);
    assert!(custom, "the first Export wrote a custom-index file: {:?}", samples.keys().collect::<Vec<_>>());
    assert!(!copies.is_empty(), "the first Export's review listed a default copy");
    assert!(copies.iter().all(|copy| !samples.contains_key(copy)), "the first Export held its copies back: {copies:?}");
}

/// Export into `[Normal]`, maybe Save, then Export again: the second Export leaves `[Normal]` and
/// every sample file in the folder as the first left them.
fn assert_repeat_export_changes_nothing(name: &str, save_between: bool) {
    let (scratch, app, hard) = edited(name);
    assert_repeat_export_of_changes_nothing(scratch, app, hard, save_between);
}

/// `assert_repeat_export_changes_nothing` on an already edited practice mapset.
fn assert_repeat_export_of_changes_nothing(scratch: Scratch, mut app: Application, hard: PathBuf, save_between: bool) {
    let normal = normal_target(&app);
    let root = hard.parent().unwrap().to_path_buf();
    let copies = export_into_normal(&scratch, &mut app);
    assert_held_back_on_a_custom_index(&root, &copies);
    if save_between {
        save_through_summary(&mut app, scratch.path("save-backups"));
        assert!(!app.is_dirty());
    }
    let normal_before = std::fs::read(&normal).unwrap();
    let samples_before = folder_samples(&root);
    export_into_normal(&scratch, &mut app);
    let samples_after = folder_samples(&root);
    assert_eq!(samples_after.keys().collect::<Vec<_>>(), samples_before.keys().collect::<Vec<_>>(), "the second Export changed the sample files");
    assert!(samples_after == samples_before, "the second Export changed a sample file's bytes");
    assert!(std::fs::read(&normal).unwrap() == normal_before, "the second Export changed [Normal]");
}

#[test]
fn save_then_export_again_leaves_normal_and_its_samples_unchanged() {
    assert_repeat_export_changes_nothing("export-repeat-after-save", true);
}

#[test]
fn export_again_without_save_leaves_normal_and_its_samples_unchanged() {
    assert_repeat_export_changes_nothing("export-repeat-no-save", false);
}

/// Two hits with the same sounds at different volumes (90 at 1000 ms, 95 at 4000 ms) share one
/// index and one held copy; the repeat Export finds that index for both, changes nothing, and can
/// write the copy there once.
#[test]
fn a_repeat_export_of_two_volumes_shares_one_copy_on_their_index() {
    let (scratch, app, hard) = edited_at("export-repeat-two-volumes", &[1000, 4000]);
    assert_repeat_export_of_changes_nothing(scratch, app, hard, false);
    let (scratch, app, hard) = edited_at("export-repeat-two-volumes-write", &[1000, 4000]);
    assert_repeat_export_writes_the_copy(scratch, app, hard);
}

#[test]
fn a_repeat_export_can_write_the_left_out_copy_on_its_own_index() {
    let (scratch, app, hard) = edited("export-repeat-write-copy");
    assert_repeat_export_writes_the_copy(scratch, app, hard);
}

/// A file under the copy's name appears after the repeat Export's review (planted): the write
/// stops with an error, adds no file and leaves `[Normal]` as it was.
#[test]
fn a_repeat_export_stops_on_a_file_planted_under_the_copy_name() {
    let (scratch, mut app, hard) = edited("export-repeat-planted-copy");
    let normal = normal_target(&app);
    let root = hard.parent().unwrap().to_path_buf();
    let copies = export_into_normal(&scratch, &mut app);
    assert_held_back_on_a_custom_index(&root, &copies);
    let normal_before = std::fs::read(&normal).unwrap();
    let (id, copies) = review_into_normal(&mut app, true);
    let [copy] = copies.as_slice() else { panic!("one copy listed: {copies:?}") };
    std::fs::write(root.join(copy), b"RIFFplanted").unwrap();
    let before = folder_samples(&root);
    write_review(&scratch, &mut app, id);
    let error = app.export_status().write_error.map(str::to_string).or_else(|| app.shell.error.clone()).expect("the write stops on the planted file");
    // safe_write::create refuses the existing file and names it.
    assert!(error.contains(copy.as_str()) && error.contains("creating the file"), "{error}");
    assert!(folder_samples(&root) == before, "no file added or changed");
    assert!(std::fs::read(&normal).unwrap() == normal_before, "[Normal] unchanged");
}

/// Export into `[Normal]`, make `[Easy]` as a copy of the written `[Normal]` (so its circle
/// also points at the earlier index), then Export into both and write the copy: both targets find
/// the same earlier index, and the copy is written there once (challenger#2 M1).
#[test]
fn a_repeat_export_into_two_targets_writes_the_copy_once() {
    let (scratch, mut app, hard) = edited("export-repeat-two-targets");
    let root = hard.parent().unwrap().to_path_buf();
    let copies = export_into_normal(&scratch, &mut app);
    assert_held_back_on_a_custom_index(&root, &copies);
    let normal = normal_target(&app);
    let easy = normal.with_file_name(crate::practice::NORMAL_FILENAME.replace("[Normal]", "[Easy]"));
    std::fs::write(&easy, std::fs::read_to_string(&normal).unwrap().replace("Version: Normal", "Version: Easy")).unwrap();
    app.doc_session.document.as_mut().unwrap().add_difficulty(easy);
    let before = folder_samples(&root);
    let targets = normal_and_easy_targets(&app);
    let (id, _) = review_into(&mut app, targets, true);
    write_review(&scratch, &mut app, id);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(app.export_status().write_error, None);
    let after = folder_samples(&root);
    let added: Vec<_> = after.keys().filter(|name| !before.contains_key(*name)).collect();
    assert_eq!(added, vec![&copies[0]], "the held copy written once, on the earlier index");
    assert!(before.iter().all(|(name, bytes)| after.get(name) == Some(bytes)), "every earlier file is kept");
}

/// The first Export leaves the drum clap copy out; the second writes it, once, on the same index.
fn assert_repeat_export_writes_the_copy(scratch: Scratch, mut app: Application, hard: PathBuf) {
    let normal = normal_target(&app);
    let root = hard.parent().unwrap().to_path_buf();
    export_into_normal(&scratch, &mut app);
    let normal_before = std::fs::read(&normal).unwrap();
    let before = folder_samples(&root);
    export_into_normal_with(&scratch, &mut app, true);
    let after = folder_samples(&root);
    let added: Vec<_> = after.keys().filter(|name| !before.contains_key(*name)).collect();
    assert_eq!(added.len(), 1, "one copy written: {added:?}");
    let index = added[0].trim_start_matches("drum-hitclap").trim_end_matches(".wav");
    assert!(before.contains_key(&format!("drum-hitnormal{index}.wav")), "the copy joins the earlier index: {added:?}");
    assert!(before.iter().all(|(name, bytes)| after.get(name) == Some(bytes)), "every earlier file is kept");
    assert!(std::fs::read(&normal).unwrap() == normal_before, "[Normal] keeps its index");
}

#[test]
fn revert_direct_export_then_undo_restores_both_ledgers_and_owned_wavs() {
    use dawsu_foundation::digest::sha256_hex;
    use std::fs::read;

    let (scratch, mut app, hard) = edited("revert-direct-export");
    let normal = normal_target(&app);
    let root = normal.parent().unwrap();
    let source = read(&hard).unwrap();
    let original = read(&normal).unwrap();
    let snapshot = crate::original_snapshot::snapshot_dir(&app.shell.data_root, root).join(normal.file_name().unwrap());
    let manifest = crate::export_manifest::manifest_path(&app.shell.data_root, root);
    let ledger = app.document().unwrap().pending.ledger().unwrap();
    let pending = || ledger.scoped(|p| Ok(read(p).unwrap())).unwrap();

    export_into_normal(&scratch, &mut app);
    let exported = read(&normal).unwrap();
    assert_ne!(exported, original);
    let direct_before = read(&manifest).unwrap();
    let pending_before = pending();
    let owned = crate::export_manifest::load_manifest(&app.shell.data_root, root).owned_samples;
    assert!(!owned.is_empty());
    let check_wavs = || {
        for (name, hash) in &owned {
            assert_eq!(sha256_hex(&read(root.join(name)).unwrap()), *hash, "{name}");
        }
    };
    check_wavs();
    app.go_to_history(0);
    app.begin_preview_revert().unwrap();
    wait(&mut app);
    app.begin_revert_mapset(&[]).unwrap();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(read(&normal).unwrap(), original);
    assert_eq!(read(&snapshot).unwrap(), original);

    let reverted_manifest = read(&manifest).unwrap();
    let reverted_pending = pending();
    let samples = folder_samples(root);
    add_claps(&mut app, &[4000]);
    export_into_normal_with(&scratch, &mut app, true);
    assert_ne!(read(&normal).unwrap(), original);
    assert_ne!(read(&normal).unwrap(), exported);
    assert_ne!(read(&manifest).unwrap(), reverted_manifest);
    assert_ne!(pending(), reverted_pending);
    let published = crate::export_manifest::load_manifest(&app.shell.data_root, root).owned_samples;
    let entries = ledger.strict_entries().unwrap();
    assert!(
        published.iter().any(|(name, hash)| {
            name.ends_with(".wav")
                && samples.get(name).is_none_or(|old| sha256_hex(old) != *hash)
                && sha256_hex(&read(root.join(name)).unwrap()) == *hash
                && entries.iter().any(|entry| entry.name.eq_ignore_ascii_case(name) && entry.sha256 == *hash)
        }),
        "Direct Export must publish a changed WAV with the same hash in both ledgers"
    );

    let extra: Vec<_> = published.keys().filter(|n| !owned.contains_key(*n)).collect();
    assert!(!extra.is_empty());

    // Discard only the unsaved source edit. Undo revert operates on disk.
    app.go_to_history(0);
    app.begin_undo_mapset_revert().unwrap();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(read(&normal).unwrap(), exported);
    assert_eq!(read(&manifest).unwrap(), direct_before);
    assert_eq!(pending(), pending_before);
    check_wavs();
    assert_eq!(read(&snapshot).unwrap(), original);
    assert_eq!(read(&hard).unwrap(), source);
    for name in extra {
        assert!(!root.join(name).exists(), "left behind {name}");
    }
    assert!(!app.can_undo_revert());
}
