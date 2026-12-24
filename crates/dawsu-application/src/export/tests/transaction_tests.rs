use super::*;

fn corrupt_tracking(app: &Application, set: &Mapset) {
    let folder = set.source.parent().unwrap();
    let _guard = crate::original_snapshot::writer(&app.shell.data_root, folder).unwrap();
    dawsu_foundation::safe_write::write_new(&crate::original_snapshot::snapshot_dir(&app.shell.data_root, folder).join("created.json"), b"{").unwrap();
}

#[cfg(windows)]
fn marker(app: &Application, set: &Mapset) -> PathBuf {
    app.shell.data_root.join("mapset-locks").join(crate::pending::mapset_key(set.source.parent().unwrap())).with_extension("journal")
}

/// An antivirus program holds the marker for longer than dawsu! waits.
#[cfg(windows)]
#[test]
fn a_marker_held_during_the_whole_save_does_not_fail_it() {
    use std::os::windows::fs::OpenOptionsExt;
    let set = mapset("transaction-held-marker");
    let mut app = opened(&set.source);
    let before = std::fs::read(&set.source).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 55));
    app.review_save();
    wait_main(&mut app);
    let save = app.save_export.pending_save_review.take().expect("a Save that waits for its answer");
    let marker = marker(&app, &set);
    let held = std::cell::OnceCell::new();
    let hold = || {
        if held.get().is_none()
            && let Ok(file) = std::fs::OpenOptions::new().read(true).share_mode(3).open(&marker)
        {
            held.set(file).unwrap();
        }
        false
    };
    let result = save.finish(&hold);
    assert!(held.get().is_some() && marker.exists(), "the marker was held and stays");
    drop(held);
    assert_ne!(std::fs::read(&set.source).unwrap(), before, "the difficulty is written");
    let (send, receive) = mpsc::channel();
    send.send(result).unwrap();
    app.jobs.jobs = Some(receive);
    app.jobs.busy = true;
    wait_main(&mut app);
    assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
}

#[test]
fn transaction_copy_keeps_direct_stamp() {
    let set = mapset("transaction-copy-stamp");
    let mut app = assert_parity(&set.source, options(std::slice::from_ref(&set.target)));
    let stamp = app.save_export.export.stamp.clone().unwrap();
    let plan = app.save_export.output_review.take().unwrap();
    app.write_reviewed(plan, set.scratch.path("backups"), None);
    wait_main(&mut app);
    assert_eq!(app.save_export.export.stamp, Some(stamp));
}

#[test]
fn transaction_copy_tracking_failure_rolls_back() {
    let set = mapset("transaction-copy-error");
    let mut app = assert_parity(&set.source, options(std::slice::from_ref(&set.target)));
    corrupt_tracking(&app, &set);
    let plan = app.save_export.output_review.take().unwrap();
    assert!(transaction::write(&app.shell.data_root, &plan, &set.scratch.path("backups"), &|| false, None).is_err());
    assert_eq!(std::fs::read_to_string(&set.target).unwrap(), set.target_bytes);
}

#[test]
fn transaction_save_tracking_failure_rolls_back() {
    let set = mapset("transaction-save-error");
    let mut app = opened(&set.source);
    let before = std::fs::read_to_string(&set.source).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Volume", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 55));
    corrupt_tracking(&app, &set);
    app.save();
    wait_main(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        wait_main(&mut app);
    }
    assert!(app.is_dirty() && app.shell.error.as_deref().is_some_and(|e| e.contains("EOF")), "{:?}", app.shell.error);
    assert_eq!(std::fs::read_to_string(&set.source).unwrap(), before);
}

#[test]
fn transaction_direct_alias_failure_restores_canonical_ledger_and_stages_binary() {
    let (scratch, mut app) = mixed_preview("transaction-alias");
    let plan = app.save_export.export.preview.take().unwrap().plan;
    let canonical = plan.source.parent().unwrap().canonicalize().unwrap();
    let folder = canonical.as_path();
    let alias = scratch.path("defaults").join("..");
    let data = &app.shell.data_root;
    let ledger = crate::pending::Pending::for_mapset(data, folder).ledger().unwrap();
    let prior = ledger.scoped(crate::original_snapshot::recovery_set::optional).unwrap();
    let backups = scratch.path("backups");
    let payload = PendingManifestCommit {
        mapset_root: alias.clone(),
        backups: backups.clone(),
        staged_manifest_entries: Vec::new(),
        tick_writes: Default::default(),
        active_sample_names: BTreeSet::new(),
        retained_names: app.document_keeps(),
        auto_cleanup_stale: false,
        take_over_samples: false,
        keep: app.keep_context(),
    };
    let marker = data.join("mapset-locks").join(crate::pending::mapset_key(folder)).with_extension("journal");
    let observed = std::cell::OnceCell::new();
    let inspect = || {
        observed.get_or_init(|| std::fs::read(&marker).unwrap());
        false
    };
    dawsu_foundation::safe_write::write_new(&data.join("fail-manifest-commit"), b"blocked").unwrap();
    let stamp = transaction::fingerprint(data, &alias).unwrap();
    let error = transaction::write(data, &plan, &backups, &inspect, Some((payload, stamp))).err().unwrap();
    assert_eq!(error, "Injected manifest persistence failure");
    assert_eq!(ledger.scoped(crate::original_snapshot::recovery_set::optional).unwrap(), prior);
    assert!(!marker.exists());
    assert!(plan.mix_paths().all(|p| !p.exists()));
    let json = String::from_utf8(observed.into_inner().unwrap()).unwrap();
    assert!(json.contains(&plan.mixes[0].digest()));
    assert!(json.len() < 8192);
}

#[test]
fn transaction_external_edit_keeps_binary_recovery_and_blocks_writers() {
    let set = mapset("transaction-external");
    let other = set.scratch.path("Other.osu");
    dawsu_foundation::safe_write::write_new(&other, set.target_bytes.replace("Target", "Other").as_bytes()).unwrap();
    let mut app = assert_parity(&set.source, options(&[set.target.clone(), other.canonicalize().unwrap()]));
    corrupt_tracking(&app, &set);
    let plan = app.save_export.output_review.take().unwrap();
    let first = &plan.files[0];
    let external = b"newer external edit";
    let change_after_first = || {
        if std::fs::read(&first.path).unwrap() == first.file.to_bytes() {
            dawsu_foundation::safe_write::write_new(&first.path, external).unwrap();
        }
        false
    };
    let data = &app.shell.data_root;
    let error = transaction::write(data, &plan, &set.scratch.path("backups"), &change_after_first, None).err().unwrap();
    assert_eq!(std::fs::read(&first.path).unwrap(), external);
    let folder = set.source.parent().unwrap();
    let marker = data.join("mapset-locks").join(crate::pending::mapset_key(folder)).with_extension("journal");
    assert!(error.contains(&marker.display().to_string()), "{error}");
    assert!(crate::original_snapshot::lock(data, folder).is_err());
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(marker).unwrap()).unwrap();
    let entry = entries.iter().find(|e| e["path"] == first.path.to_str().unwrap()).unwrap();
    let prior = std::fs::read(entry["prior"].as_str().unwrap()).unwrap();
    assert_eq!(entry["before"], dawsu_foundation::digest::sha256_hex(&prior));
    assert_eq!(Some(prior), first.expected);
}

#[test]
fn transaction_cancel_after_ledger_publish_restores_absence() {
    let (scratch, mut app) = mixed_preview("transaction-cancel");
    let plan = app.save_export.export.preview.take().unwrap().plan;
    let ledger = plan.ledger.as_ref().unwrap();
    let ledger_path = ledger.scoped(|p| Ok(p.to_owned())).unwrap();
    assert!(!ledger_path.exists());
    let cancel = || ledger_path.exists();
    let error = transaction::write(&app.shell.data_root, &plan, &scratch.path("backups"), &cancel, None).err().unwrap();
    assert!(error.contains("cancelled"), "{error}");
    assert!(!ledger_path.exists());
    assert!(plan.mix_paths().all(|p| !p.exists()));
}

#[test]
fn publisher_copy_reconciles_only_written_names_and_restores_exact_metadata_on_failure() {
    for fail in [true, false] {
        let (scratch, mut app) = mixed_preview(if fail { "publisher-copy-error" } else { "publisher-copy" });
        let plan = app.save_export.output_review.take().unwrap();
        let data = &app.shell.data_root;
        let folder = plan.source.parent().unwrap();
        let mut manifest = crate::ExportOwnershipManifest::default();
        let name = plan.mixes[0].path.file_name().unwrap().to_str().unwrap();
        manifest.owned_samples.insert(name.to_ascii_uppercase(), "old".into());
        manifest.owned_samples.insert("unrelated.wav".into(), "still owned".into());
        export_manifest::save_manifest(data, folder, &manifest).unwrap();
        let path = export_manifest::manifest_path(data, folder);
        let before = std::fs::read(&path).unwrap();
        if fail {
            let _guard = crate::original_snapshot::writer(data, folder).unwrap();
            dawsu_foundation::safe_write::write_new(&crate::original_snapshot::snapshot_dir(data, folder).join("created.json"), b"{").unwrap();
        }
        let result = transaction::write(data, &plan, &scratch.path("backups"), &|| false, None);
        if fail {
            assert!(result.is_err());
            assert_eq!(std::fs::read(path).unwrap(), before);
            assert!(plan.mix_paths().all(|p| !p.exists()));
        } else {
            result.unwrap();
            manifest.owned_samples.remove(&name.to_ascii_uppercase());
            assert_eq!(transaction::strict(data, folder).unwrap().owned_samples, manifest.owned_samples);
        }
    }
}

#[test]
fn publisher_direct_collapses_legacy_alias() {
    let (scratch, mut app) = mixed_preview("publisher-direct");
    let mut plan = app.save_export.export.preview.take().unwrap().plan;
    let folder = plan.source.parent().unwrap();
    let blank = "soft-hitnormal77.wav";
    dawsu_foundation::safe_write::write_new(&folder.join(blank), &crate::STANDARD_SILENT_WAV).unwrap();
    plan.mixes.push(crate::mixes::StagedMix::indexed_bytes(folder, blank, 77, crate::STANDARD_SILENT_WAV.to_vec()));
    let data = &app.shell.data_root;
    let mut manifest = crate::ExportOwnershipManifest::default();
    let name = plan.mixes[0].path.file_name().unwrap().to_str().unwrap();
    manifest.owned_samples.insert(name.to_ascii_uppercase(), "old".into());
    export_manifest::save_manifest(data, folder, &manifest).unwrap();
    let backups = scratch.path("backups");
    let payload = PendingManifestCommit {
        mapset_root: folder.to_owned(),
        backups: backups.clone(),
        staged_manifest_entries: Vec::new(),
        tick_writes: Default::default(),
        active_sample_names: BTreeSet::new(),
        retained_names: app.document_keeps(),
        auto_cleanup_stale: false,
        take_over_samples: false,
        keep: app.keep_context(),
    };
    let stamp = transaction::fingerprint(data, folder).unwrap();
    transaction::write(data, &plan, &backups, &|| false, Some((payload, stamp))).unwrap();
    let claims = transaction::strict(data, folder).unwrap().owned_samples;
    assert!(!claims.contains_key(&name.to_ascii_uppercase()));
    assert_eq!(claims[&name.to_ascii_lowercase()], plan.mixes[0].digest());
    assert!(!claims.contains_key(blank), "reusing a mapper’s blank does not give Export ownership");
}
