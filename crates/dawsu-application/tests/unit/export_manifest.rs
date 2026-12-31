use super::*;
use dawsu_test_support::Scratch;

#[test]
#[cfg(any(unix, windows))]
fn an_owned_name_cannot_reach_a_file_outside_the_mapset_through_a_link() {
    let scratch = Scratch::new("manifest-external-link");
    let folder = scratch.path("map");
    fs::create_dir(&folder).unwrap();
    let outside = scratch.path("source.wav");
    fs::write(&outside, b"outside").unwrap();
    let name = "drum-hitclap2.wav";
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, folder.join(name)).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_file(&outside, folder.join(name)) {
        if e.raw_os_error() == Some(1314) {
            return; // Windows without permission to make symlinks.
        }
        panic!("{e}");
    }
    assert!(find_case_insensitive_file(&folder, name).unwrap().is_none());
}

#[test]
fn cleanup_moves_stale_owned_samples_and_spares_modified_or_retained_files() {
    let scratch = Scratch::new("export-manifest-cleanup");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();

    let stale_bytes = b"RIFFstale".to_vec();
    let kept_bytes = b"RIFFkept".to_vec();
    let modified_bytes = b"RIFFmapper-edited".to_vec();
    let retained_bytes = b"RIFFundo".to_vec();
    fs::write(mapset.join("dawsu-mix-stale.wav"), &stale_bytes).unwrap();
    fs::write(mapset.join("dawsu-mix-kept.wav"), &kept_bytes).unwrap();
    fs::write(mapset.join("dawsu-mix-edited.wav"), &modified_bytes).unwrap();
    fs::write(mapset.join("dawsu-mix-undo.wav"), &retained_bytes).unwrap();

    let mut manifest = ExportOwnershipManifest {
        version: MANIFEST_VERSION,
        owned_samples: BTreeMap::from([
            ("dawsu-mix-stale.wav".into(), sha256_hex(&stale_bytes)),
            ("dawsu-mix-kept.wav".into(), sha256_hex(&kept_bytes)),
            ("dawsu-mix-edited.wav".into(), sha256_hex(b"original-bytes")),
            ("dawsu-mix-undo.wav".into(), sha256_hex(&retained_bytes)),
        ]),
        ..Default::default()
    };

    let active = BTreeSet::from(["dawsu-mix-kept.wav".to_string()]);
    let retained = BTreeSet::from(["dawsu-mix-undo.wav".to_string()]);
    let plan = plan_stale_cleanup(&mapset, &manifest, &active, &retained, false, &BTreeSet::new());
    assert_eq!(plan.skipped_modified, vec!["dawsu-mix-edited.wav"], "the review counts what it keeps");
    assert_eq!(plan.skipped_retained, vec!["dawsu-mix-undo.wav"]);
    let report = cleanup_stale_samples(
        &CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups },
        &mut manifest,
        &active,
        &retained,
        false,
        &BTreeSet::new(),
        &|| true,
    );

    assert_eq!(report.error, None);
    assert_eq!(report.moved_to_removed, vec!["dawsu-mix-stale.wav"]);
    assert!(!mapset.join("dawsu-mix-stale.wav").exists());
    assert!(mapset.join("dawsu-mix-kept.wav").exists());
    assert!(mapset.join("dawsu-mix-edited.wav").exists());
    assert!(mapset.join("dawsu-mix-undo.wav").exists());
}

/// The preview's list is what the write then moves: the stale owned mix and, with Archive
/// unused mapper samples, the unused mapper sample, and nothing moves while planning.
#[test]
fn the_planned_list_names_exactly_what_the_cleanup_moves() {
    let scratch = Scratch::new("export-manifest-plan");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();
    let stale = b"RIFFstale".to_vec();
    fs::write(mapset.join("dawsu-mix-stale.wav"), &stale).unwrap();
    fs::write(mapset.join("soft-hitclap7.wav"), b"RIFFmapper").unwrap();
    fs::write(mapset.join("soft-hitclap2.wav"), b"RIFFplayed").unwrap();
    let owned = || ExportOwnershipManifest {
        version: MANIFEST_VERSION,
        owned_samples: BTreeMap::from([("dawsu-mix-stale.wav".into(), sha256_hex(&stale))]),
        ..Default::default()
    };
    let candidates = BTreeSet::from(["soft-hitclap7.wav".to_string(), "soft-hitclap2.wav".to_string()]);
    let retained = BTreeSet::from(["soft-hitclap2.wav".to_string()]);
    let none = BTreeSet::new();

    let without = plan_stale_cleanup(&mapset, &owned(), &none, &retained, false, &candidates);
    assert_eq!(without.stale_mixes, vec!["dawsu-mix-stale.wav"]);
    assert!(without.mapper_samples.is_empty(), "mapper samples only with the opt-in");
    let plan = plan_stale_cleanup(&mapset, &owned(), &none, &retained, true, &candidates);
    assert_eq!(plan.mapper_samples, vec!["soft-hitclap7.wav"]);
    assert!(mapset.join("dawsu-mix-stale.wav").is_file() && mapset.join("soft-hitclap7.wav").is_file());

    let mut manifest = owned();
    let roots = CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups };
    let report = cleanup_stale_samples(&roots, &mut manifest, &none, &retained, true, &candidates, &|| true);
    let mut planned = plan.stale_mixes.clone();
    planned.extend(plan.mapper_samples.clone());
    assert_eq!(report.moved_to_removed, planned);
    assert_eq!(report.error, None);
    assert!(backups.join("takeover-samples").join(path_digest(&mapset.canonicalize().unwrap())).join("soft-hitclap7.wav").is_file(), "backed up first");
    assert!(mapset.join("soft-hitclap2.wav").is_file());
}

/// The preview sees the written map: a mix the target names on disk but not in the planned
/// text is not kept, so the review lists it as the write will move it.
#[test]
fn folder_keeps_reads_the_planned_text_in_place_of_the_file_on_disk() {
    let scratch = Scratch::new("export-manifest-folder-keeps");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    fs::create_dir_all(&mapset).unwrap();
    let map = |events: &str| {
        format!(
            "osu file format v14\n\n[General]\nMode:0\n\n[Events]\n{events}\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
        )
    };
    fs::write(mapset.join("Target.osu"), map("Sample,1000,0,\"dawsu-mix-old.wav\",80")).unwrap();
    fs::write(mapset.join("dawsu-mix-old.wav"), b"RIFFold").unwrap();

    let mut on_disk = BTreeSet::new();
    folder_keeps(&data, &mapset, &[], &mut on_disk).unwrap();
    assert!(on_disk.contains("dawsu-mix-old.wav"), "{on_disk:?}");

    let planned = dawsu_osu_format::OsuFile::read(map("").into_bytes()).file;
    let mut written = BTreeSet::new();
    folder_keeps(&data, &mapset, &[("Target.osu".into(), &planned)], &mut written).unwrap();
    assert!(!written.contains("dawsu-mix-old.wav"), "{written:?}");

    // A sample named without its extension still plays the file.
    fs::write(mapset.join("Target.osu"), map("Sample,1000,0,\"soft-hitclap9\",80")).unwrap();
    fs::write(mapset.join("soft-hitclap9.wav"), b"RIFFmapper").unwrap();
    let mut bare = BTreeSet::new();
    folder_keeps(&data, &mapset, &[], &mut bare).unwrap();
    assert!(bare.contains("soft-hitclap9.wav"), "{bare:?}");
}

fn cleanup_one(mapset: &Path, data: &Path, backups: &Path, name: &str) -> StaleCleanupReport {
    let roots = CleanupRoots { mapset_root: mapset, data_root: data, backups_root: backups };
    let none = BTreeSet::new();
    let mut manifest = ExportOwnershipManifest::default();
    cleanup_stale_samples(&roots, &mut manifest, &none, &none, true, &BTreeSet::from([name.to_string()]), &|| true)
}

/// An archived mapper sample is dated today, so the 30-day cap of removed-samples (run at
/// every mapset open) does not delete an old file at once; a repeat archive of the same name
/// keeps the earlier copy, and the backup too.
#[test]
fn archived_files_are_dated_today_and_never_overwrite_an_earlier_copy() {
    let scratch = Scratch::new("export-manifest-redate");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();
    let sample = mapset.join("soft-hitclap9.wav");
    fs::write(&sample, b"RIFFfirst").unwrap();
    let sixty_days = std::time::Duration::from_secs(60 * 24 * 3600);
    fs::File::options().write(true).open(&sample).unwrap().set_modified(std::time::SystemTime::now() - sixty_days).unwrap();

    let report = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
    assert_eq!((report.moved_to_removed.len(), report.error), (1, None));
    let removed = data.join("removed-samples").join(path_digest(&mapset.canonicalize().unwrap()));
    let cap = std::time::Duration::from_secs(crate::pending::REMOVED_SAMPLES_DAYS * 24 * 3600);
    crate::pending::cap_removed_samples(&data, cap, crate::pending::REMOVED_SAMPLES_BYTES);
    assert!(removed.join("soft-hitclap9.wav").is_file(), "a 60-day-old file archived today survives the cap");

    fs::write(&sample, b"RIFFsecond").unwrap();
    let again = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
    assert_eq!(again.error, None);
    assert_eq!(fs::read(removed.join("soft-hitclap9.wav")).unwrap(), b"RIFFfirst");
    assert_eq!(fs::read(removed.join("soft-hitclap9-2.wav")).unwrap(), b"RIFFsecond");
    let backed = backups.join("takeover-samples").join(path_digest(&mapset.canonicalize().unwrap()));
    assert_eq!(fs::read(backed.join("soft-hitclap9.wav")).unwrap(), b"RIFFfirst");
    assert_eq!(fs::read(backed.join("soft-hitclap9-2.wav")).unwrap(), b"RIFFsecond");
}

/// A read-only mapper sample is archived dated today too, so the 30-day cap keeps it.
#[test]
fn a_read_only_file_is_archived_dated_today() {
    let scratch = Scratch::new("export-manifest-read-only");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();
    let sample = mapset.join("soft-hitclap9.wav");
    fs::write(&sample, b"RIFFold").unwrap();
    fs::File::options().write(true).open(&sample).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60 * 24 * 3600)).unwrap();
    let set_read_only = |path: &Path, on: bool| {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(on);
        fs::set_permissions(path, permissions).unwrap();
    };
    set_read_only(&sample, true);

    let report = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
    let digest = path_digest(&mapset.canonicalize().unwrap());
    let archived = data.join("removed-samples").join(&digest).join("soft-hitclap9.wav");
    let cap = std::time::Duration::from_secs(crate::pending::REMOVED_SAMPLES_DAYS * 24 * 3600);
    crate::pending::cap_removed_samples(&data, cap, crate::pending::REMOVED_SAMPLES_BYTES);
    // Leaves nothing read-only behind, so the scratch folder can go.
    for path in [&sample, &archived, &backups.join("takeover-samples").join(&digest).join("soft-hitclap9.wav")] {
        if path.is_file() {
            set_read_only(path, false);
        }
    }
    assert_eq!((report.moved_to_removed.len(), report.error), (1, None));
    assert!(archived.is_file(), "a read-only 60-day-old file archived today survives the cap");
}

/// No backup, no move: the mapper's file stays in the mapset and the report says why.
#[test]
fn a_failed_backup_keeps_the_file_in_the_mapset() {
    let scratch = Scratch::new("export-manifest-backup-fails");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();
    fs::write(&backups, b"a file where the backup folder should be").unwrap();
    fs::write(mapset.join("soft-hitclap9.wav"), b"RIFFmapper").unwrap();

    let report = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
    assert!(report.moved_to_removed.is_empty());
    assert!(report.error.as_deref().is_some_and(|e| e.contains("Could not back up")), "{:?}", report.error);
    assert!(mapset.join("soft-hitclap9.wav").is_file());
}

/// R-UX-EXPORT-M6 review: a clean-up stopped part way reports the files it moved and why it
/// stopped, and the rest stay in the mapset.
#[test]
fn a_cleanup_stopped_part_way_reports_the_moved_files_and_keeps_the_rest() {
    let scratch = Scratch::new("export-manifest-stopped-part-way");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();
    let names = ["soft-hitclap8.wav", "soft-hitclap9.wav"];
    for name in names {
        fs::write(mapset.join(name), b"RIFFmapper").unwrap();
    }
    let roots = CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups };
    let none = BTreeSet::new();
    let mut manifest = ExportOwnershipManifest::default();
    let candidates: BTreeSet<String> = names.iter().map(|n| n.to_string()).collect();
    // The map changes after the first move.
    let asked = std::cell::Cell::new(0);
    let report = cleanup_stale_samples(&roots, &mut manifest, &none, &none, true, &candidates, &|| {
        asked.set(asked.get() + 1);
        asked.get() == 1
    });
    assert_eq!(report.moved_to_removed.len(), 1, "{report:?}");
    assert_eq!(report.error.as_deref(), Some(MAP_CHANGED));
    let moved = &report.moved_to_removed[0];
    let kept: Vec<&str> = names.iter().copied().filter(|n| n != moved).collect();
    assert!(!mapset.join(moved).exists(), "the first file moved");
    assert!(mapset.join(kept[0]).is_file(), "the file after the stop stays in the mapset");
    let removed = data.join("removed-samples").join(path_digest(&mapset.canonicalize().unwrap()));
    assert!(removed.join(moved).is_file(), "the moved file is in removed-samples");
}

const SWEEP_MAP: &str = "osu file format v14\n\n[General]\nMode:MODE\n\n[TimingPoints]\n0,500,4,1,INDEX,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

/// The sweep's keep rules hold a mapper sample: one a sibling difficulty's dawsu! project
/// names, one whose index a mania difficulty may use. The open difficulty's own project
/// does not count while it is open, as in the sweep.
#[test]
fn mapper_samples_follow_the_sweeps_keep_rules() {
    let scratch = Scratch::new("export-manifest-sweep-rules");
    let mapset = scratch.path("mapset");
    let projects = scratch.path("projects");
    fs::create_dir_all(&mapset).unwrap();
    let open = mapset.join("Open.osu");
    let sibling = mapset.join("Sibling.osu");
    fs::write(&open, SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0")).unwrap();
    fs::write(&sibling, SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0")).unwrap();
    fs::write(mapset.join("Mania.osu"), SWEEP_MAP.replace("MODE", "3").replace("INDEX", "7")).unwrap();
    for (path, name) in [(&sibling, "soft-hitclap9"), (&open, "soft-hitclap6")] {
        let mut project = crate::project::Project::load(&projects, None, path).unwrap();
        let mut settings = project.settings.clone();
        settings.hidden_lanes = Some(BTreeSet::from([name.to_string()]));
        project.save(settings).unwrap();
    }
    let keep = KeepContext { project_root: Some(projects), open, presence: None };
    let candidates: BTreeSet<String> = ["soft-hitclap9.wav", "soft-hitclap7.wav", "soft-hitclap6.wav", "soft-hitclap5.wav"].map(String::from).into();

    let released = released_by_sweep_rules(&mapset, &mapset, candidates, true, &keep).unwrap();
    assert_eq!(released, BTreeSet::from(["soft-hitclap5.wav".to_string(), "soft-hitclap6.wav".to_string()]));
}

/// Another live dawsu! session on the mapset: the preview lists nothing to archive.
#[test]
fn another_live_session_keeps_every_file() {
    let scratch = Scratch::new("export-manifest-others-live");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    fs::create_dir_all(&mapset).unwrap();
    let mine = crate::pending::Presence::enter(&data, &mapset).unwrap();
    let keep = KeepContext { presence: Some(std::sync::Arc::new(mine)), ..Default::default() };
    assert!(!keep.others_live());
    let _other = crate::pending::Presence::enter(&data, &mapset).unwrap();
    assert!(keep.others_live(), "the other session's hold counts");
}

/// A difficulty that changes after the keep rules were read stops the clean-up before its
/// next move, as the sweep's map-stamp recheck does.
#[test]
fn a_difficulty_change_after_the_keep_rules_were_read_stops_the_move() {
    let scratch = Scratch::new("export-manifest-stamps");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    let backups = scratch.path("backups");
    fs::create_dir_all(&mapset).unwrap();
    let target = mapset.join("Target.osu");
    fs::write(&target, SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0")).unwrap();
    fs::write(mapset.join("soft-hitclap9.wav"), b"RIFFmapper").unwrap();
    let stamps = crate::sweep::map_stamps(&mapset);
    fs::write(&target, format!("{}// edited in osu!\n", SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0"))).unwrap();

    let roots = CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups };
    let none = BTreeSet::new();
    let candidates = BTreeSet::from(["soft-hitclap9.wav".to_string()]);
    let mut manifest = ExportOwnershipManifest::default();
    let still_current = || crate::sweep::map_stamps(&mapset) == stamps;
    let report = cleanup_stale_samples(&roots, &mut manifest, &none, &none, true, &candidates, &still_current);
    assert!(report.moved_to_removed.is_empty());
    assert_eq!(report.error.as_deref(), Some(MAP_CHANGED));
    assert!(mapset.join("soft-hitclap9.wav").is_file());
}

/// Only top-level files named as osu! hitsound samples are takeover candidates: never the
/// song, a storyboard or skin sound, or a file in a subfolder.
#[test]
fn takeover_candidates_are_only_top_level_hitsound_samples() {
    let files = [
        "audio.ogg",
        "soft-hitclap3.wav",
        "Normal-HitNormal.wav",
        "sb/soft-hitclap4.wav",
        "sb\\drum-hitfinish5.wav",
        "combobreak.wav",
        "taiko-normal-hitclap.wav",
        "boom.wav",
        "map.osu",
    ]
    .map(String::from);
    assert_eq!(takeover_candidates(&files), BTreeSet::from(["normal-hitnormal.wav".to_string(), "soft-hitclap3.wav".to_string()]));
}

#[test]
fn passthrough_preserves_wav_and_ogg_sources_only_in_source_mode() {
    let scratch = Scratch::new("passthrough");
    let ogg = scratch.path("clap.ogg");
    fs::write(&ogg, b"OggS1234").unwrap();
    assert_eq!(passthrough_single_sample(&ogg, SingleSampleFormat::Source), Some(("ogg".into(), b"OggS1234".to_vec())));
    assert_eq!(passthrough_single_sample(&ogg, SingleSampleFormat::MatchMixFormat), None);
}

fn temporaries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".tmp")).collect();
    names.sort();
    names
}

fn manifest_owning(name: &str) -> ExportOwnershipManifest {
    ExportOwnershipManifest { version: MANIFEST_VERSION, owned_samples: BTreeMap::from([(name.to_string(), "00".to_string())]), ..Default::default() }
}

#[test]
fn save_manifest_overwrites_existing_file_and_leaves_no_temporaries() {
    let scratch = Scratch::new("export-manifest-overwrite");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    fs::create_dir_all(&mapset).unwrap();
    save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-a.wav")).unwrap();
    let updated = manifest_owning("dawsu-mix-b.wav");
    save_manifest(&data, &mapset, &updated).unwrap();
    assert_eq!(load_manifest(&data, &mapset), updated);
    assert!(temporaries(&data.join("export-manifests")).is_empty());
}

#[cfg(windows)]
#[test]
fn save_manifest_waits_out_a_brief_windows_share_lock() {
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new("export-manifest-brief-lock");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    fs::create_dir_all(&mapset).unwrap();
    save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-a.wav")).unwrap();
    let path = manifest_path(&data, &mapset);
    let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        drop(holder);
    });
    let updated = manifest_owning("dawsu-mix-b.wav");
    let result = save_manifest(&data, &mapset, &updated);
    release.join().unwrap();
    result.unwrap();
    assert_eq!(load_manifest(&data, &mapset), updated);
    assert!(temporaries(&data.join("export-manifests")).is_empty());
}

#[cfg(windows)]
#[test]
fn save_manifest_keeps_live_file_when_windows_share_lock_persists() {
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new("export-manifest-held-lock");
    let mapset = scratch.path("mapset");
    let data = scratch.path("data");
    fs::create_dir_all(&mapset).unwrap();
    save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-a.wav")).unwrap();
    let path = manifest_path(&data, &mapset);
    let original = fs::read(&path).unwrap();
    let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    let result = save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-b.wav"));
    drop(holder);
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(temporaries(&data.join("export-manifests")).is_empty());
}
