use crate::{Application, export_manifest::*, original_snapshot, pending::PendingSample};
use dawsu_test_support::Scratch;
use std::{fs, path::PathBuf};

fn setup(s: &Scratch) -> (Application, PathBuf, ExportOwnershipManifest) {
    sample_setup(s, false)
}

fn sample_setup(s: &Scratch, played: bool) -> (Application, PathBuf, ExportOwnershipManifest) {
    let root = s.path("mapset");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("map.osu");
    let name = if played { "voice.wav" } else { "" };
    fs::write(&path, format!("osu file format v14\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:80:{name}\n")).unwrap();
    if played {
        fs::write(root.join("voice.wav"), b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0ab").unwrap();
    }
    let mut app = Application::headless();
    app.data_root = s.path("data");
    app.request_open(path);
    let start = std::time::Instant::now();
    while app.busy || !app.has_original_snapshot() {
        app.poll();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let root = root.canonicalize().unwrap();
    let _guard = original_snapshot::lock(&app.data_root, &root).unwrap();
    if !played {
        fs::write(root.join("voice.wav"), b"mix").unwrap();
    }
    let entry = PendingSample { name: "voice.wav".into(), sha256: dawsu_foundation::digest::sha256_hex(&fs::read(root.join("voice.wav")).unwrap()) };
    let mut manifest = ExportOwnershipManifest::default();
    manifest.owned_samples.insert(entry.name.clone(), entry.sha256.clone());
    app.document().unwrap().pending.ledger().unwrap().add(&[entry]).unwrap();
    save_manifest(&app.data_root, &root, &manifest).unwrap();
    (app, root, manifest)
}

#[test]
fn sweep_forgets_direct_claim() {
    let s = Scratch::new("sweep-direct");
    let (mut app, root, _) = setup(&s);
    app.start_sweep(false);
    app.poll_sweep(true);
    assert!(!root.join("voice.wav").exists());
    assert!(load_manifest(&app.data_root, &root).owned_samples.is_empty());
}

#[test]
fn archive_forgets_pending_claim() {
    let s = Scratch::new("archive-pending");
    let (app, root, manifest) = setup(&s);
    let report = run_commit_cleanup(CommitCleanup {
        stamp: crate::export::transaction::fingerprint(&app.data_root, &root).unwrap(),
        data_root: app.data_root.clone(),
        mapset_root: root.clone(),
        backups: s.path("backups"),
        manifest,
        active: Default::default(),
        retained: Default::default(),
        take_over_samples: false,
        keep: Default::default(),
    });
    assert_eq!(report.moved_to_removed, ["voice.wav"], "{report:?}");
    assert!(app.document().unwrap().pending.ledger().unwrap().strict_entries().unwrap().is_empty());
}

#[test]
fn delete_refuses_busy_mapset() {
    let s = Scratch::new("delete-busy");
    let (mut app, root, _) = setup(&s);
    let _guard = original_snapshot::lock(&app.data_root, &root).unwrap();
    let path = app.document().unwrap().path.clone();
    assert!(app.delete_mapset_samples(&path, &["voice.wav".into()]).is_err());
    assert!(root.join("voice.wav").exists());
}
#[test]
fn sweep_after_revert_can_undo() {
    let s = Scratch::new("sweep-undo-records");
    let (mut app, root, _) = setup(&s);
    original_snapshot::capture_once(&app.data_root, &root).unwrap();
    original_snapshot::restore(&app.data_root, &root).unwrap();
    app.start_sweep(false);
    app.poll_sweep(true);
    assert!(!root.join("voice.wav").exists());
    original_snapshot::undo_revert(&app.data_root, &root).unwrap();
    assert_eq!(fs::read(root.join("voice.wav")).unwrap(), b"mix");
}

#[test]
fn sweep_does_not_bless_external_ledger_change() {
    let s = Scratch::new("sweep-drift");
    let (mut app, root, mut manifest) = setup(&s);
    original_snapshot::capture_once(&app.data_root, &root).unwrap();
    original_snapshot::restore(&app.data_root, &root).unwrap();
    manifest.owned_samples.insert("foreign.wav".into(), "different".into());
    save_manifest(&app.data_root, &root, &manifest).unwrap();
    app.start_sweep(false);
    app.poll_sweep(true);
    assert!(root.join("voice.wav").exists());
    assert!(original_snapshot::undo_revert(&app.data_root, &root).unwrap_err().contains("Ownership changed"));
}

#[test]
fn delete_and_lane_undo_keep_both_records_after_revert() {
    let s = Scratch::new("lane-undo-records");
    let (mut app, root, manifest) = sample_setup(&s, true);
    let path = app.document().unwrap().path.clone();
    original_snapshot::capture_once(&app.data_root, &root).unwrap();
    original_snapshot::restore(&app.data_root, &root).unwrap();
    app.delete_mapset_samples(&path, &["voice.wav".into()]).unwrap();
    assert!(load_manifest(&app.data_root, &root).owned_samples.is_empty());
    let busy = original_snapshot::lock(&app.data_root, &root).unwrap();
    assert!(app.undo_with_layout().is_err());
    assert!(!root.join("voice.wav").exists());
    drop(busy);
    app.undo_with_layout().unwrap();
    assert_eq!(load_manifest(&app.data_root, &root).owned_samples, manifest.owned_samples);
    assert_eq!(app.document().unwrap().pending.ledger().unwrap().strict_entries().unwrap().len(), 1);
    original_snapshot::undo_revert(&app.data_root, &root).unwrap();
}

#[test]
fn sweep_retains_external_audio_and_releases_old_claims() {
    let s = Scratch::new("sweep-external");
    let (mut app, root, _) = setup(&s);
    fs::write(root.join("voice.wav"), b"foreign").unwrap();
    app.start_sweep(false);
    app.poll_sweep(true);
    assert_eq!(fs::read(root.join("voice.wav")).unwrap(), b"foreign");
    assert!(load_manifest(&app.data_root, &root).owned_samples.is_empty());
    assert!(app.document().unwrap().pending.ledger().unwrap().strict_entries().unwrap().is_empty());
    original_snapshot::capture_once(&app.data_root, &root).unwrap();
    original_snapshot::restore(&app.data_root, &root).unwrap();
}

#[test]
fn pending_move_finishes_off_poll_under_the_mapset_lock() {
    let s = Scratch::new("sweep-finalize");
    let (mut app, root, _) = sample_setup(&s, true);
    let path = app.document().unwrap().path.clone();
    let projects = s.path("projects");
    app.project = Some(crate::project::Project::load(&projects, None, &path).unwrap());
    app.project_root = Some(projects);
    // A saved mix no longer names its source, but the open editor still plays it.
    fs::write(&path, fs::read_to_string(&path).unwrap().replace("voice.wav", "")).unwrap();
    let staged = super::run(app.sweep_request(false).unwrap());
    assert_eq!(staged.to_pending.len(), 1);
    let (send, recv) = std::sync::mpsc::channel();
    send.send(staged).unwrap();
    app.sweep = Some(recv);
    let guard = original_snapshot::lock(&app.data_root, &root).unwrap();
    assert!(app.poll_sweep(false).is_none());
    assert!(root.join(".voice.wav.dawsu-moving").exists());
    drop(guard);
    assert!(app.poll_sweep(true).is_some());
    assert!(!root.join(".voice.wav.dawsu-moving").exists());
    assert!(app.document().unwrap().pending.get("voice.wav").is_some());
    assert!(app.document().unwrap().pending.ledger().unwrap().strict_entries().unwrap().is_empty());
    assert!(load_manifest(&app.data_root, &root).owned_samples.is_empty());
}
