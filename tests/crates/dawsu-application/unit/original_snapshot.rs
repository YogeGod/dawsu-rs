use super::*;
use crate::tests::wait;
use crate::{Application, Preferences, pending};
use dawsu_foundation::digest::sha256_hex;
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

#[test]
fn created_map_recreated_after_revert_restores_tracking() {
    let scratch = Scratch::new("undo-created");
    let data = scratch.path("data");
    let folder = scratch.path("maps");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("original.osu"), b"original").unwrap();
    capture_once(&data, &folder).unwrap();
    let path = folder.join("Hitsounds.osu");
    std::fs::write(&path, b"first").unwrap();
    record_map(&data, &path, true).unwrap();
    revert_setting_aside(&data, &folder, &["Hitsounds.osu".into()]).unwrap();
    std::fs::write(&path, b"second").unwrap();
    record_map(&data, &path, true).unwrap();
    undo_revert(&data, &folder).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"first");
    assert_eq!(preview(&data, &folder).unwrap().set_aside, ["Hitsounds.osu"]);
}

#[test]
fn case_renamed_created_map_remains_tracked() {
    let scratch = Scratch::new("undo-case");
    let data = scratch.path("data");
    let folder = scratch.path("maps");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("original.osu"), b"original").unwrap();
    capture_once(&data, &folder).unwrap();
    let path = folder.join("Hitsounds.osu");
    std::fs::write(&path, b"first").unwrap();
    record_map(&data, &path, true).unwrap();
    std::fs::rename(&path, folder.join("HITSOUNDS.osu")).unwrap();
    assert_eq!(preview(&data, &folder).unwrap().set_aside, ["HITSOUNDS.osu"]);
}

#[test]
fn both_ownership_records_and_replaced_audio_round_trip() {
    let scratch = Scratch::new("restore-records");
    let data = scratch.path("data");
    let folder = scratch.path("maps");
    std::fs::create_dir_all(&folder).unwrap();
    let folder = folder.canonicalize().unwrap();
    let path = folder.join("diff.osu");
    std::fs::write(&path, b"original").unwrap();
    capture_once(&data, &folder).unwrap();
    std::fs::write(&path, b"edited").unwrap();
    let ledger = pending::Pending::for_mapset(&data, &folder).ledger().unwrap();
    let manifest = crate::export_manifest::manifest_path(&data, &folder);
    let write = |bytes: &[u8]| {
        std::fs::write(folder.join("Mix.wav"), bytes).unwrap();
        let sample = pending::PendingSample { name: "Mix.wav".into(), sha256: sha256_hex(bytes) };
        ledger.update(|list| *list = vec![sample]).unwrap();
        let mut direct = crate::ExportOwnershipManifest::default();
        direct.owned_samples.insert("Mix.wav".into(), sha256_hex(bytes));
        crate::export_manifest::save_manifest(&data, &folder, &direct).unwrap();
    };
    write(b"first");
    let before = std::fs::read(&manifest).unwrap();
    let pending_before = ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap();
    restore(&data, &folder).unwrap();
    write(b"second");
    recovery_set::update_records(&data, &folder).unwrap();
    let current_manifest = std::fs::read(&manifest).unwrap();
    let current_ledger = ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap();
    let mix = folder.join("Mix.wav");
    std::fs::write(&mix, b"outside edit").unwrap();
    assert!(undo_revert(&data, &folder).unwrap_err().contains("External sample change"));
    assert_eq!(std::fs::read(&mix).unwrap(), b"outside edit");
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    assert_eq!(std::fs::read(&manifest).unwrap(), current_manifest);
    assert_eq!(ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap(), current_ledger);
    // Returning the file to its last known bytes must allow the same backup to be retried.
    std::fs::write(&mix, b"second").unwrap();
    undo_revert(&data, &folder).unwrap();
    assert!(!has_pre_revert_backup(&data, &folder));
    assert_eq!(std::fs::read(path).unwrap(), b"edited");
    assert_eq!(std::fs::read(&mix).unwrap(), b"first");
    assert_eq!(std::fs::read(manifest).unwrap(), before);
    assert_eq!(ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap(), pending_before);
}
#[test]
fn partial_snapshot_and_interrupted_transaction_are_not_ready() {
    let scratch = Scratch::new("partial-original");
    let data = scratch.path("data");
    let folder = scratch.path("map");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.osu"), b"current").unwrap();
    let dir = snapshot_dir(&data, &folder);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.osu"), b"different").unwrap();
    assert!(!has_snapshot(&data, &folder));
    assert!(writer(&data, &folder).is_err());
    let marker = data.join("mapset-locks").join(canonical_mapset_key(&folder)).with_extension("journal");
    std::fs::write(marker, b"incomplete").unwrap();
    assert!(lock(&data, &folder).is_err());
}

#[test]
fn capture_once_is_immutable_and_restore_creates_pre_revert_backup() {
    let scratch = Scratch::new("orig-snap-immutable");
    let data_root = scratch.path("data");
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();

    let osu_a = mapset.join("DiffA.osu");
    let orig_bytes = b"osu file format v14\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
    std::fs::write(&osu_a, orig_bytes).unwrap();

    assert!(!has_snapshot(&data_root, &mapset));
    assert!(capture_once(&data_root, &mapset).unwrap());
    assert!(has_snapshot(&data_root, &mapset));
    assert!(snapshot_dir(&data_root, &mapset).join(META_FILE).exists());

    // Modify the .osu file on disk; second capture_once must NOT overwrite the snapshot.
    let edited_bytes = b"osu file format v14\n[HitObjects]\n200,200,2000,1,2,0:0:0:80:\n";
    std::fs::write(&osu_a, edited_bytes).unwrap();
    assert!(!capture_once(&data_root, &mapset).unwrap());

    // Restore must back up edited_bytes to data/backups/pre-revert-* and restore orig_bytes.
    let count = restore(&data_root, &mapset).unwrap();
    assert_eq!(count, 1);
    assert_eq!(std::fs::read(&osu_a).unwrap(), orig_bytes);

    let backups_root = data_root.join("backups");
    let pre_revert_dirs: Vec<_> =
        std::fs::read_dir(&backups_root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("pre-revert-")).collect();
    assert_eq!(pre_revert_dirs.len(), 1);
    let backed_up = pre_revert_dirs[0].path().join("DiffA.osu");
    assert_eq!(std::fs::read(&backed_up).unwrap(), edited_bytes);
}

#[test]
fn deleted_diff_stays_deleted_unless_explicitly_included() {
    let scratch = Scratch::new("orig-snap-deleted-diff");
    let data_root = scratch.path("data");
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();

    let osu_a = mapset.join("Easy.osu");
    let osu_b = mapset.join("Hard.osu");
    let orig_a = b"osu file format v14\n[Metadata]\nBeatmapID:101\nBeatmapSetID:555\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
    let orig_b = b"osu file format v14\n[Metadata]\nBeatmapID:102\nBeatmapSetID:555\n[HitObjects]\n200,200,2000,1,0,0:0:0:0:\n";
    std::fs::write(&osu_a, orig_a).unwrap();
    std::fs::write(&osu_b, orig_b).unwrap();

    assert!(capture_once(&data_root, &mapset).unwrap());

    let edited_a = b"osu file format v14\n[Metadata]\nBeatmapID:101\nBeatmapSetID:555\n[HitObjects]\n100,100,1000,1,2,0:0:0:90:\n";
    std::fs::write(&osu_a, edited_a).unwrap();
    std::fs::remove_file(&osu_b).unwrap();

    let info = preview(&data_root, &mapset).unwrap();
    assert_eq!(info.existing_files, vec!["Easy.osu"]);
    assert_eq!(info.deleted_files, vec!["Hard.osu"]);
    assert!(!info.can_undo_revert);

    // Default revert restores Easy.osu and leaves Hard.osu deleted.
    let count = restore(&data_root, &mapset).unwrap();
    assert_eq!(count, 1);
    assert_eq!(std::fs::read(&osu_a).unwrap(), orig_a);
    assert!(!osu_b.exists(), "deleted difficulty must stay deleted by default");

    // Opting in brings Hard.osu back as well.
    std::fs::write(&osu_a, edited_a).unwrap();
    let count = restore_with_options(&data_root, &mapset, &["Hard.osu".to_owned()]).unwrap();
    assert_eq!(count, 2);
    assert_eq!(std::fs::read(&osu_a).unwrap(), orig_a);
    assert_eq!(std::fs::read(&osu_b).unwrap(), orig_b);
}

#[test]
fn different_beatmap_set_id_refuses_revert_and_writes_nothing() {
    let scratch = Scratch::new("orig-snap-mismatch-set-id");
    let data_root = scratch.path("data");
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();

    let osu_a = mapset.join("DiffA.osu");
    let orig = b"osu file format v14\n[Metadata]\nTitle:Song\nBeatmapID:1001\nBeatmapSetID:4200\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
    std::fs::write(&osu_a, orig).unwrap();
    assert!(capture_once(&data_root, &mapset).unwrap());

    let date = preview(&data_root, &mapset).unwrap().snapshot_date;
    let other = b"osu file format v14\n[Metadata]\nTitle:Song\nBeatmapID:1001\nBeatmapSetID:9999\n[HitObjects]\n200,200,2000,1,8,0:0:0:0:\n";
    std::fs::write(&osu_a, other).unwrap();

    let err = restore(&data_root, &mapset).unwrap_err();
    assert_eq!(err, format!("This mapset looks like a different download than the one dawsu! saved on {date}."));
    assert_eq!(std::fs::read(&osu_a).unwrap(), other);
    assert!(!data_root.join("backups").exists(), "refused revert must create no backup");
}

#[test]
fn a_map_uploaded_after_the_snapshot_can_be_reverted_and_keeps_its_ids() {
    let scratch = Scratch::new("orig-snap-uploaded");
    let data = scratch.path("data");
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let osu = mapset.join("DiffA.osu");
    let text = |id: &str, set_id: &str, hit: &str| {
        format!("osu file format v14\r\n\r\n[Metadata]\r\nTitle:Song\r\nBeatmapID:{id}\r\nBeatmapSetID:{set_id}\r\n\r\n[HitObjects]\r\n{hit}\r\n")
    };
    let (old_hit, new_hit) = ("100,100,1000,1,0,0:0:0:0:", "100,100,1000,1,8,0:0:0:0:");
    std::fs::write(&osu, text("0", "-1", old_hit)).unwrap();
    assert!(capture_once(&data, &mapset).unwrap());
    let edited = text("1001", "4200", new_hit);
    std::fs::write(&osu, &edited).unwrap();

    assert_eq!(restore(&data, &mapset), Ok(1));
    assert_eq!(std::fs::read_to_string(&osu).unwrap(), text("1001", "4200", old_hit), "the old hits with the ids of the upload");
    assert_eq!(undo_revert(&data, &mapset), Ok(1));
    assert_eq!(std::fs::read_to_string(&osu).unwrap(), edited);
}

/// Writes difficulties that have nothing but a set id.
fn with_set_ids(mapset: &Path, files: &[(&str, &str)]) {
    for (name, set_id) in files {
        std::fs::write(mapset.join(name), format!("osu file format v14\n\n[Metadata]\nBeatmapSetID:{set_id}\n")).unwrap();
    }
}

#[test]
fn a_difficulty_of_another_upload_is_not_reverted() {
    let scratch = Scratch::new("orig-snap-other-upload");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    std::fs::create_dir_all(&mapset).unwrap();
    with_set_ids(&mapset, &[("A.osu", "4200"), ("B.osu", "-1")]);
    assert!(capture_once(&data, &mapset).unwrap());
    with_set_ids(&mapset, &[("B.osu", "9999")]);
    assert!(restore(&data, &mapset).unwrap_err().contains("different download"));
    with_set_ids(&mapset, &[("B.osu", "4200")]);
    assert_eq!(restore(&data, &mapset), Ok(2), "B was uploaded to the same mapset later");

    // Nothing was uploaded at the first opening.
    let (data, mapset) = (scratch.path("data-2"), scratch.path("mapset-2"));
    std::fs::create_dir_all(&mapset).unwrap();
    with_set_ids(&mapset, &[("A.osu", "-1"), ("B.osu", "-1")]);
    assert!(capture_once(&data, &mapset).unwrap());
    with_set_ids(&mapset, &[("A.osu", "4200"), ("B.osu", "9999")]);
    assert!(restore(&data, &mapset).unwrap_err().contains("different download"));
    with_set_ids(&mapset, &[("B.osu", "4200")]);
    assert_eq!(restore(&data, &mapset), Ok(2), "both were uploaded later, to one mapset");
}

#[test]
fn undo_takes_out_a_difficulty_that_revert_brought_back_without_ids() {
    let scratch = Scratch::new("orig-snap-undo-brought-back");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    std::fs::create_dir_all(&mapset).unwrap();
    with_set_ids(&mapset, &[("A.osu", "-1"), ("B.osu", "-1")]);
    assert!(capture_once(&data, &mapset).unwrap());
    std::fs::remove_file(mapset.join("B.osu")).unwrap();
    with_set_ids(&mapset, &[("A.osu", "4200")]);
    assert_eq!(restore_with_options(&data, &mapset, &["B.osu".into()]), Ok(2));
    assert_eq!(undo_revert(&data, &mapset), Ok(1));
    assert!(!mapset.join("B.osu").exists());
}

#[test]
fn undo_gives_the_file_back_as_it_was_but_for_the_ids_of_a_later_upload() {
    let (uploaded, not_yet) = ("BeatmapID:1001\nBeatmapSetID:4200\n", "BeatmapID:0\nBeatmapSetID:-1\n");
    let text = |ids: &str, hit: &str| format!("osu file format v14\n\n[Metadata]\nTitle:Song\n{ids}\n[HitObjects]\n{hit}\n");
    let (old_hit, new_hit) = ("100,100,1000,1,0,0:0:0:0:", "100,100,1000,1,8,0:0:0:0:");
    // The ids at the first opening, before Revert, after it, and after Undo.
    for (name, first, before, after, undone) in [("without-ids", uploaded, "", uploaded, ""), ("uploaded-since", not_yet, not_yet, uploaded, uploaded)] {
        let scratch = Scratch::new(&format!("orig-snap-undo-{name}"));
        let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
        std::fs::create_dir_all(&mapset).unwrap();
        let osu = mapset.join("DiffA.osu");
        std::fs::write(&osu, text(first, old_hit)).unwrap();
        assert!(capture_once(&data, &mapset).unwrap());
        // Its name has other capitals now, which Linux takes for another name.
        let osu = {
            std::fs::rename(&osu, mapset.join("diffa.osu")).unwrap();
            mapset.join("diffa.osu")
        };
        std::fs::write(&osu, text(before, new_hit)).unwrap();
        assert_eq!(restore(&data, &mapset), Ok(1));
        // As after an upload in osu! and a Save in dawsu!.
        std::fs::write(&osu, text(after, old_hit)).unwrap();
        record_map(&data, &osu, false).unwrap();
        // Undo works without the notes of the first snapshot.
        std::fs::write(snapshot_dir(&data, &mapset).join(META_FILE), "{").unwrap();
        assert_eq!(undo_revert(&data, &mapset), Ok(1));
        assert_eq!(std::fs::read_to_string(&osu).unwrap(), text(undone, new_hit), "{name}");
    }
}

#[test]
fn undo_gives_a_file_without_ids_back_when_the_first_copy_is_gone() {
    let scratch = Scratch::new("orig-snap-undo-no-copy");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    std::fs::create_dir_all(&mapset).unwrap();
    with_set_ids(&mapset, &[("A.osu", "4200")]);
    assert!(capture_once(&data, &mapset).unwrap());
    let osu = mapset.join("A.osu");
    std::fs::write(&osu, "osu file format v14\n\n[Metadata]\nTitle:No ids\n").unwrap();
    assert_eq!(restore(&data, &mapset), Ok(1));
    std::fs::remove_file(snapshot_dir(&data, &mapset).join("A.osu")).unwrap();
    assert_eq!(undo_revert(&data, &mapset), Ok(1));
    assert_eq!(std::fs::read_to_string(&osu).unwrap(), "osu file format v14\n\n[Metadata]\nTitle:No ids\n");
}

#[test]
fn undo_revert_restores_from_newest_pre_revert_backup() {
    let scratch = Scratch::new("orig-snap-undo-revert");
    let data_root = scratch.path("data");
    let mapset = scratch.path("mapset");
    let other_mapset = scratch.path("other-mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    std::fs::create_dir_all(&other_mapset).unwrap();

    let osu_a = mapset.join("DiffA.osu");
    let orig = b"osu file format v14\n[Metadata]\nBeatmapID:10\nBeatmapSetID:77\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
    let edit_1 = b"osu file format v14\n[Metadata]\nBeatmapID:10\nBeatmapSetID:77\n[HitObjects]\n100,100,1000,1,2,0:0:0:50:\n";
    let edit_2 = b"osu file format v14\n[Metadata]\nBeatmapID:10\nBeatmapSetID:77\n[HitObjects]\n100,100,1000,1,8,0:0:0:95:\n";
    std::fs::write(&osu_a, orig).unwrap();
    assert!(capture_once(&data_root, &mapset).unwrap());
    assert!(!has_pre_revert_backup(&data_root, &mapset));

    std::fs::write(&osu_a, edit_1).unwrap();
    assert_eq!(restore(&data_root, &mapset).unwrap(), 1);
    assert!(has_pre_revert_backup(&data_root, &mapset));
    assert!(!has_pre_revert_backup(&data_root, &other_mapset));

    std::fs::write(&osu_a, edit_2).unwrap();
    assert_eq!(restore(&data_root, &mapset).unwrap(), 1);
    assert_eq!(std::fs::read(&osu_a).unwrap(), orig);

    let restored = undo_revert(&data_root, &mapset).unwrap();
    assert_eq!(restored, 1);
    assert_eq!(std::fs::read(&osu_a).unwrap(), edit_2);
}

#[test]
fn recovery_undo_revert_keeps_the_mix_audio() {
    let scratch = Scratch::new("revert-sweep-mix");
    let data_root = scratch.path("data");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("DiffA.osu");
    let orig = "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:Sweep\r\nBeatmapID:50\r\nBeatmapSetID:60\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
    std::fs::write(&map, orig).unwrap();

    let mut app = Application::create(Preferences::default(), false, None, None, false, data_root.clone());
    app.request_open(map.clone());
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy || !app.has_original_snapshot() {
        app.poll();
        assert!(Instant::now() < deadline, "timed out waiting for open & snapshot");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    let mix_bytes = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\0\0\0\0";
    let mix_sha = sha256_hex(mix_bytes);
    let mix_name = format!("dawsu-mix-{mix_sha}-0.wav");
    std::fs::write(folder.join(&mix_name), mix_bytes).unwrap();
    let ledger = app.document().unwrap().pending.ledger().unwrap();
    ledger.add(&[pending::PendingSample { name: mix_name.clone(), sha256: mix_sha }]).unwrap();
    let edited = format!(
        "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:Sweep\r\nBeatmapID:50\r\nBeatmapSetID:60\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:{mix_name}\r\n"
    );
    std::fs::write(&map, &edited).unwrap();

    app.begin_preview_revert().unwrap();
    wait(&mut app);
    app.begin_revert_mapset(&[]).unwrap();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(folder.join(&mix_name)).unwrap(), mix_bytes);
    assert_eq!(ledger.entries().unwrap().len(), 1);
    std::fs::remove_file(folder.join(&mix_name)).unwrap();
    app.begin_undo_mapset_revert().unwrap();
    wait(&mut app);
    assert_eq!(std::fs::read(&map).unwrap(), edited.as_bytes());
    assert_eq!(std::fs::read(folder.join(&mix_name)).unwrap(), mix_bytes);
}
