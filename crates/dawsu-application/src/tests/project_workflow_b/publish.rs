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
