use super::*;

#[test]
fn publisher_save_replaces_direct_ghost_before_sweep_and_revert() {
    let scratch = Scratch::new("publisher-save");
    let (mut app, _, folder) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let mut manifest = crate::ExportOwnershipManifest::default();
    manifest.owned_samples.insert("Normal-HitNormal2.wav".into(), "old".into());
    crate::export_manifest::save_manifest(&app.shell.data_root, &folder, &manifest).unwrap();
    use_layer_2(&mut app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
    assert!(crate::export_manifest::load_manifest(&app.shell.data_root, &folder).owned_samples.is_empty());
    crate::original_snapshot::restore(&app.shell.data_root, &folder).unwrap();
    crate::original_snapshot::undo_revert(&app.shell.data_root, &folder).unwrap();
    assert_eq!(std::fs::read(folder.join("normal-hitnormal2.wav")).unwrap(), TONE);
}

#[test]
fn replacing_a_sample_never_loses_the_old_one_or_makes_the_mappers_file_dawsus() {
    for fault in ["backup", "changed", "cancel", "late failure"] {
        let scratch = Scratch::new("overwrite-protection");
        let folder = scratch.path("map");
        let data = scratch.path("data");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let ledger = pending::Pending::for_mapset(&data, &folder).ledger().unwrap();
        let path = folder.join("drum-hitnormal.wav");
        std::fs::write(&path, b"before").unwrap();
        let first = crate::mixes::StagedMix::pending_with_overwrite(&folder, "drum-hitnormal.wav", b"after".to_vec(), true);
        let second = crate::mixes::StagedMix::pending_with_overwrite(&folder, "other.wav", b"other".to_vec(), true);
        match fault {
            "backup" => std::fs::write(data.join("removed-samples"), b"blocked").unwrap(),
            "changed" => std::fs::write(&path, b"external").unwrap(),
            "late failure" => std::fs::create_dir(&second.path).unwrap(),
            _ => {}
        }
        let cancel = || fault == "cancel" && std::fs::read(&path).unwrap() == b"after";
        let result = crate::mixes::publish([&first, &second], Some(&ledger), &cancel);
        assert!(result.is_err(), "{fault}");
        assert_eq!(std::fs::read(&path).unwrap(), if fault == "changed" { &b"external"[..] } else { &b"before"[..] });
    }

    // A replacement that works.
    let scratch = Scratch::new("hs-ownership");
    let folder = scratch.path("map");
    std::fs::create_dir(&folder).unwrap();
    let ledger = pending::Pending::for_mapset(&scratch.path("data"), &folder).ledger().unwrap();
    let name = "drum-hitnormal.wav";
    std::fs::write(folder.join(name), b"mapper sample").unwrap();
    let mix = crate::mixes::StagedMix::pending_with_overwrite(&folder, name, b"new audio".to_vec(), true);
    crate::mixes::publish([&mix], Some(&ledger), &|| false).unwrap().keep();
    assert!(ledger.strict_entries().unwrap().is_empty(), "replacing a mapper file must not make it eligible for cleanup");
    assert_eq!(std::fs::read(folder.join(name)).unwrap(), b"new audio");
}
