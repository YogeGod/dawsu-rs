use super::*;
use dawsu_test_support::Scratch;
#[test]
fn injected_failure_rolls_back_and_releases_the_transaction() {
    let scratch = Scratch::new("restore-interrupted");
    let folder = scratch.path("maps");
    let data = scratch.path("data");
    let backup = scratch.path("backup");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(&backup).unwrap();
    let guard = lock(&data, &folder).unwrap();
    let map = folder.join("old.osu");
    fs::write(&map, b"old").unwrap();
    let changes = vec![(map.clone(), Some(b"old".to_vec()), Some(b"new".to_vec())), (folder.join("new.osu"), None, Some(vec![1]))];
    FAIL_AFTER.set(Some(1));
    assert!(apply(&data, &folder, &backup, changes).unwrap_err().contains("Injected"));
    FAIL_AFTER.set(None);
    assert_eq!(fs::read(map).unwrap(), b"old");
    assert!(!folder.join("new.osu").exists());
    drop(guard);
    assert!(lock(&data, &folder).is_ok());
}

#[test]
fn undo_only_removes_unreferenced_owned_files() {
    let scratch = Scratch::new("undo-reservations");
    let data = scratch.path("data");
    let folder = scratch.path("maps");
    fs::create_dir_all(&folder).unwrap();
    let folder = folder.canonicalize().unwrap();
    let map = folder.join("main.osu");
    let event = |name: &str| format!("osu file format v14\n[Events]\nSample,1000,0,\"{name}\",80\n");
    fs::write(&map, event("gone.wav")).unwrap();
    capture_once(&data, &folder).unwrap();
    fs::write(&map, event("restored.wav")).unwrap();
    restore(&data, &folder).unwrap();
    fs::write(folder.join("sibling.osu"), b"osu file format v14\n[General]\nMode:1\n[TimingPoints]\n0,500,4,1,2,100,1,0\n").unwrap();
    fs::write(folder.join("story.osb"), event("story.wav")).unwrap();
    let extra = folder.join("created.osu");
    fs::write(&extra, event("extra.wav")).unwrap();
    record_map(&data, &extra, true).unwrap();
    let mut manifest = crate::ExportOwnershipManifest::default();
    for name in ["gone.wav", "extra.wav", "Kick.wav", "restored.wav", "story.wav", "normal-hitclap2.wav", "normal-hitclap3.wav"] {
        fs::write(folder.join(name), name).unwrap();
        manifest.owned_samples.insert(name.into(), sha256_hex(name.as_bytes()));
    }
    export_manifest::save_manifest(&data, &folder, &manifest).unwrap();
    update_records(&data, &folder).unwrap();
    fs::write(folder.join("broken.osu"), b"[TimingPoints]\nbad\n").unwrap();
    assert!(undo_revert(&data, &folder).is_err());
    assert!(extra.exists() && folder.join("gone.wav").exists());
    fs::remove_file(folder.join("broken.osu")).unwrap();
    undo_revert(&data, &folder).unwrap();
    assert!(!extra.exists());
    for name in ["restored.wav", "story.wav", "normal-hitclap2.wav"] {
        assert_eq!(fs::read(folder.join(name)).unwrap(), name.as_bytes());
    }
    for name in ["gone.wav", "extra.wav", "Kick.wav", "normal-hitclap3.wav"] {
        assert!(!folder.join(name).exists(), "{name}");
    }
    assert!(!snapshot_dir(&data, &folder).join("created.json").exists());

    // Two spellings of one file with different contents: nobody knows which one is dawsu!'s.
    let mut manifest = crate::ExportOwnershipManifest::default();
    manifest.owned_samples.insert("mix.wav".into(), sha256_hex(b"one"));
    manifest.owned_samples.insert("MIX.WAV".into(), sha256_hex(b"two"));
    assert!(claims(&[Some(serde_json::to_vec(&manifest).unwrap()), None]).is_err());
}

#[test]
fn legacy_maps_only_undo_is_consumed_without_erasing_created_tracking() {
    let scratch = Scratch::new("undo-legacy");
    let data = scratch.path("data");
    let folder = scratch.path("maps");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("main.osu");
    fs::write(&path, b"original").unwrap();
    capture_once(&data, &folder).unwrap();
    let backup = data.join("backups/pre-revert-1");
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("main.osu"), b"edited").unwrap();
    let meta = serde_json::json!({"mapsetKey":canonical_mapset_key(&folder),"createdUnixMs":1});
    fs::write(backup.join(PRE_REVERT_META_FILE), meta.to_string()).unwrap();
    let extra = folder.join("created.osu");
    fs::write(&extra, b"created").unwrap();
    record_map(&data, &extra, true).unwrap();
    assert_eq!(undo_legacy(&data, &folder), Some(true));
    undo_revert(&data, &folder).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"edited");
    assert_eq!(preview(&data, &folder).unwrap().set_aside, ["created.osu"]);
    assert_eq!(undo_legacy(&data, &folder), None);
}
