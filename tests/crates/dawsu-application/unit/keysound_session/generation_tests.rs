use super::*;
use crate::tests::{bounce_keysounds, keysounds_bounced, wait};
use dawsu_keysounding::generate::plan_generate_keysounds;
use dawsu_test_support::Scratch;
use std::fs;

fn generation_fixture(name: &str) -> (Scratch, PathBuf, Application) {
    let (scratch, folder, mut app) =
        super::tests::setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    let tid = app.keysounds_add_track("Piano", None);
    handle(&mut app, &json!({"kind":"add_note","trackId":tid,"startMs":1000.0,"endMs":1200.0,"pitch":60,"velocity":100})).unwrap();
    (scratch, folder, app)
}

fn start_generation(name: &str) -> (Scratch, PathBuf, Application) {
    let (scratch, folder, mut app) = generation_fixture(name);
    app.spawn_keysounds_bounce(json!({}), false).unwrap();
    (scratch, folder, app)
}

#[test]
fn generation_worker_finishes_without_ui_poll() {
    let (_scratch, folder, app) = start_generation("generation-independent");
    let done = app.jobs.async_jobs.keysounds_bounce.as_ref().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap().unwrap();
    assert!(matches!(done, crate::async_jobs::KeysoundsBounceWorkerDone::Generated(_)));
    assert!(folder.join("Artist - Song (Mapper) [Keysounds].osu").exists());
}

#[test]
fn generation_clears_a_marker_that_an_earlier_write_left() {
    let (_scratch, folder, mut app) = generation_fixture("generation-cut-off");
    let data = app.shell.data_root.clone();
    drop(crate::original_snapshot::writer(&data, &folder).unwrap());
    crate::tests::cut_off::arm(&data, &[&folder], &[(folder.join("other.osu"), b"never written")]);
    assert!(crate::original_snapshot::lock(&data, &folder).is_err());
    app.spawn_keysounds_bounce(json!({}), false).unwrap();
    let done = app.jobs.async_jobs.keysounds_bounce.as_ref().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap().unwrap();
    assert!(matches!(done, crate::async_jobs::KeysoundsBounceWorkerDone::Generated(_)));
    assert!(crate::original_snapshot::lock(&data, &folder).is_ok());
}

#[test]
fn generation_blocks_close_and_competing_writers_until_polled() {
    let (_scratch, _folder, mut app) = start_generation("generation-busy");
    assert!(app.is_busy());
    app.close_document_nonblocking();
    app.close_document();
    assert!(app.document().is_some());
    assert!(app.spawn_keysounds_bounce(json!({}), false).is_err());
    keysounds_bounced(&mut app).unwrap();
}

#[test]
fn generation_stale_or_cancelled_while_locked_publishes_nothing() {
    for stale in [true, false] {
        let (_scratch, folder, mut app) = generation_fixture(if stale { "generation-stale" } else { "generation-cancel" });
        let reservation = crate::original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
        app.spawn_keysounds_bounce(json!({}), false).unwrap();
        if stale {
            app.doc_session.document_generation += 1;
            app.bump_view_revision();
        } else {
            app.keysound.bounce_cancel.cancel();
            assert!(app.spawn_keysounds_bounce(json!({}), true).is_err());
            assert!(app.keysound.bounce_cancel.is_cancelled());
        }
        drop(reservation);
        assert!(keysounds_bounced(&mut app).is_err());
        assert!(!app.is_busy());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(app.document().unwrap().pending.ledger().unwrap().entries().unwrap().is_empty());
    }
}

#[test]
fn generation_refuses_shared_base_apply_in_flight_without_resetting_cancel() {
    let (_scratch, _folder, mut app) = generation_fixture("generation-owner");
    let (_send, receive) = std::sync::mpsc::channel();
    app.jobs.async_jobs.shared_base_apply_all = Some(receive);
    app.keysound.bounce_cancel.cancel();
    assert!(app.spawn_keysounds_bounce(json!({}), false).is_err());
    assert!(app.keysound.bounce_cancel.is_cancelled());
}

#[test]
fn generation_rolls_back_if_recording_fails() {
    let (_scratch, folder, mut app) = generation_fixture("generation-record");
    let lock = crate::original_snapshot::writer(&app.shell.data_root, &folder).unwrap();
    fs::write(crate::original_snapshot::snapshot_dir(&app.shell.data_root, &folder).join("created.json"), b"broken").unwrap();
    drop(lock);
    assert!(bounce_keysounds(&mut app, json!({"kind":"generate_keysounds"})).is_err());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    assert!(app.document().unwrap().pending.ledger().unwrap().entries().unwrap().is_empty());
}

use crate::{export_manifest, original_snapshot};

#[test]
fn publisher_keysounds_reconciles_ghost_and_restores_ledger_absence_on_failure() {
    for fail in [true, false] {
        let (_scratch, folder, mut app) = generation_fixture(if fail { "publisher-keys-error" } else { "publisher-keys" });
        let doc = app.doc_session.document.as_ref().unwrap();
        let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &doc.file, "Artist - Song (Mapper) [Hard].osu", &ExportSettings::default());
        let name = &plan.manifest[0].filename;
        let ledger = doc.pending.ledger().unwrap();
        let mut manifest = crate::ExportOwnershipManifest::default();
        manifest.owned_samples.insert(name.to_ascii_uppercase(), "old".into());
        export_manifest::save_manifest(&app.shell.data_root, &folder, &manifest).unwrap();
        let path = export_manifest::manifest_path(&app.shell.data_root, &folder);
        let before = std::fs::read(&path).unwrap();
        if fail {
            safe_write::write_new(&original_snapshot::snapshot_dir(&app.shell.data_root, &folder).join("created.json"), b"{").unwrap();
        }
        let result = bounce_keysounds(&mut app, json!({"kind":"generate_keysounds"}));
        if fail {
            assert!(result.unwrap_err().contains("EOF"));
            assert_eq!(std::fs::read(path).unwrap(), before);
            assert!(!folder.join(name).exists());
            assert!(ledger.scoped(original_snapshot::recovery_set::optional).unwrap().is_none());
        } else {
            result.unwrap();
            wait(&mut app);
            assert!(folder.join(name).exists());
            assert!(export_manifest::load_manifest(&app.shell.data_root, &folder).owned_samples.is_empty());
        }
    }
}

#[test]
fn publisher_keysounds_cancel_restores_overwritten_wav_and_exact_ledger() {
    let (_scratch, folder, app) = generation_fixture("publisher-keys-cancel");
    let doc = app.doc_session.document.as_ref().unwrap();
    let mut plan = plan_generate_keysounds(&app.keysound.keysounds.document, &doc.file, "Artist - Song (Mapper) [Hard].osu", &ExportSettings::default());
    let name = plan.manifest[0].filename.clone();
    let path = folder.join(&name);
    let prior = b"old sample";
    let _reservation = original_snapshot::writer(&app.shell.data_root, &folder).unwrap();
    safe_write::create(&path, prior).unwrap();
    let ledger = doc.pending.ledger().unwrap();
    ledger.add(&[PendingSample { name, sha256: sha256_hex(prior) }, PendingSample { name: "unrelated.wav".into(), sha256: "other".into() }]).unwrap();
    let before = ledger.scoped(original_snapshot::recovery_set::optional).unwrap();
    let (_, guard) =
        prepare_and_write_wavs(&folder, &app.shell.data_root.join("backups"), &mut plan, vec![vec![0.5; 64]], &BTreeSet::new(), Some(&ledger), false).unwrap();
    assert_ne!(fs::read(&path).unwrap(), prior);
    drop(guard);
    assert_eq!(fs::read(path).unwrap(), prior);
    assert_eq!(ledger.scoped(original_snapshot::recovery_set::optional).unwrap(), before);
    assert!(!export_manifest::manifest_path(&app.shell.data_root, &folder).exists());
}

#[test]
fn exported_keysounds_start_at_the_note_and_match_their_preview() {
    let (_scratch, folder, app) = generation_fixture("keysounds-start");
    let doc = app.doc_session.document.as_ref().unwrap();
    let mut plan = plan_generate_keysounds(&app.keysound.keysounds.document, &doc.file, "Artist - Song (Mapper) [Hard].osu", &ExportSettings::default());
    plan.manifest.truncate(1);
    // 100 silent frames before the note; the note itself fades in softly.
    let note: Vec<f32> = (1..=4_000).flat_map(|i| [0.5 * (i as f32 / 2_000.0).min(1.0); 2]).collect();
    let raw = || vec![[vec![0.0; 200], note.clone()].concat()];
    let want = 44 + note.len() * 2;

    let cancel = crate::bounce_plan::BounceCancelToken::new();
    let preview = crate::keysound_export::build_manifest_preview_value(&plan.manifest, 1, 0, raw(), 0, false, false, &cancel).unwrap();
    assert_eq!(preview["bouncedBytes"], want, "{preview}");

    let mut singular = dawsu_keysounding::SingularExportPlan { manifest: plan.manifest.clone(), placements: Vec::new() };
    let (staged, clips) =
        crate::keysound_export::stage_rendered_singular_samples(&folder, &mut singular, raw(), &BTreeSet::new(), &std::collections::BTreeMap::new(), false)
            .unwrap();
    assert_eq!((staged[0].1.len(), &clips[0].1.samples), (want, &note));

    let backups = app.shell.data_root.join("backups");
    let (_, _guard) = prepare_and_write_wavs(&folder, &backups, &mut plan, raw(), &BTreeSet::new(), None, false).unwrap();
    assert_eq!(fs::read(folder.join(&plan.manifest[0].filename)).unwrap(), staged[0].1);
}
