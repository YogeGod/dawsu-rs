//! Export into one `.osz`: the archive holds the mapset as Export would leave it, and the mapset
//! folder stays as it was.

use super::*;
use dawsu_foundation::safe_write::write_new;
use dawsu_osu_format::{OszImport, OszLimits, import_osz};
use std::collections::BTreeMap;

struct Set {
    scratch: Scratch,
    app: Application,
    target: PathBuf,
}

/// A mapset where Source plays two samples at once, which Export mixes into a new file for Target. A
/// third difficulty, a song, and a sample dawsu! made earlier that nothing plays are in it too.
fn set(name: &str) -> Set {
    let scratch = Scratch::new(name);
    let folder = scratch.path("set");
    std::fs::create_dir_all(folder.join("sb")).unwrap();
    let plain = |version: &str| MAP.replace("DIFF", version).replace("EVENTS", "");
    let two = "256,192,1000,1,0,1:0:3:0:\n300,192,1000,1,0,2:0:4:0:";
    write_new(&folder.join("Source.osu"), plain("Source").replace("256,192,1000,1,0,0:0:0:0:", two).as_bytes()).unwrap();
    write_new(&folder.join("Target.osu"), plain("Target").as_bytes()).unwrap();
    write_new(&folder.join("Other.osu"), plain("Other").as_bytes()).unwrap();
    write_new(&folder.join("song.mp3"), b"song").unwrap();
    for (name, value) in [("normal-hitnormal3.wav", 0.125), ("soft-hitnormal4.wav", 0.25)] {
        write_new(&folder.join(name), &dawsu_export::mixdown::encode_wav16(&[value; 4096]).unwrap()).unwrap();
    }
    write_new(&folder.join("dawsu-mix-old.wav"), b"RIFFold").unwrap();
    write_new(&folder.join("sb/bg.png"), b"png").unwrap();
    let mut app = Application::headless();
    app.shell.data_root = scratch.path("data");
    let manifest = export_manifest::ExportOwnershipManifest {
        version: export_manifest::MANIFEST_VERSION,
        owned_samples: BTreeMap::from([("dawsu-mix-old.wav".into(), dawsu_foundation::digest::sha256_hex(b"RIFFold"))]),
        ..Default::default()
    };
    export_manifest::save_manifest(&app.shell.data_root, &folder.canonicalize().unwrap(), &manifest).unwrap();
    app.doc_session.project_root = Some(scratch.path("data").join("projects"));
    app.request_open(folder.join("Source.osu").canonicalize().unwrap());
    wait_main(&mut app);
    assert_eq!(app.shell.error, None);
    let target = folder.join("Target.osu").canonicalize().unwrap();
    Set { scratch, app, target }
}

impl Set {
    fn check(&mut self) -> u64 {
        let options = ExportOptions { targets: vec![self.target.clone()], write_mode: ExportWriteMode::Osz, ..ExportOptions::default() };
        let id = self.app.request_export_preview(options).unwrap();
        wait_preview(&mut self.app);
        assert_eq!(self.app.export_status().error, None);
        id
    }

    /// The sample files that are not in the mapset yet.
    fn new_samples(&self) -> Vec<PathBuf> {
        self.app.export_status().preview.unwrap().plan.created_mix_paths().map(std::path::Path::to_path_buf).collect()
    }

    fn unpacked(&self, archive: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
        let songs = self.scratch.path("songs");
        std::fs::create_dir_all(&songs).unwrap();
        match import_osz(archive, &songs, OszLimits::default(), &|| false, &mut |_, _| {}).unwrap() {
            OszImport::Imported { folder } => files(&folder),
            other => panic!("{other:?}"),
        }
    }
}

fn files(folder: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            found.extend(files(&path).into_iter().map(|(inner, bytes)| (format!("{name}/{inner}"), bytes)));
        } else {
            found.insert(name, std::fs::read(path).unwrap());
        }
    }
    found
}

#[test]
fn the_osz_has_what_a_direct_export_writes_and_the_mapset_stays() {
    let mut set = set("export-osz-same");
    let folder = set.scratch.path("set");
    let before = files(&folder);
    let archive = set.scratch.path("out.osz");
    let id = set.check();
    let made: Vec<String> = set.new_samples().iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert!(!made.is_empty(), "Export makes a sample file for this map");
    set.app.run_export_osz(id, archive.clone()).unwrap();
    assert!(set.app.is_busy() && set.app.has_active_background_jobs());
    wait_main(&mut set.app);

    assert_eq!((set.app.error(), set.app.export_status().write_error), (None, None));
    assert!(set.app.status().starts_with("Exported out.osz ("), "{}", set.app.status());
    assert_eq!(files(&folder), before, "the mapset is only read");
    assert!(!set.app.backups_folder().exists(), "nothing to back up");
    let packed = set.unpacked(&archive);
    assert_ne!(packed["Target.osu"], before["Target.osu"], "the new hitsounds are in it");
    assert!(made.iter().all(|name| packed.contains_key(name)) && !packed.contains_key("dawsu-mix-old.wav"));

    let options = ExportOptions { targets: vec![set.target.clone()], ..ExportOptions::default() };
    let id = set.app.request_export_preview(options).unwrap();
    wait_preview(&mut set.app);
    set.app.run_export(id).unwrap();
    wait_main(&mut set.app);
    assert_eq!(packed, files(&folder), "byte for byte what Export writes into the mapset");
}

#[test]
fn a_refused_osz_keeps_the_check_and_writes_nothing() {
    let mut set = set("export-osz-refused");
    let id = set.check();
    assert!(set.app.run_export(id).is_err(), "a check for an .osz never writes into the mapset");
    let inside = set.scratch.path("set").join("inside.osz");
    set.app.run_export_osz(id, inside.clone()).unwrap();
    wait_main(&mut set.app);
    assert!(set.app.export_status().write_error.is_some() && !inside.exists());
    assert_eq!(set.app.export_status().preview.map(|preview| preview.id), Some(id), "the check can be used again");

    // Another program changes a difficulty that Export does not write.
    write_new(&set.scratch.path("set").join("Other.osu"), MAP.replace("DIFF", "Changed").replace("EVENTS", "").as_bytes()).unwrap();
    let archive = set.scratch.path("out.osz");
    set.app.run_export_osz(id, archive.clone()).unwrap();
    wait_main(&mut set.app);
    assert_eq!(set.app.export_status().write_error, Some("The mapset folder changed in the meantime. Try again."));
    assert!(!archive.exists());
}

/// Another program puts a sound where the check planned a new one. A Direct write refuses that too.
#[test]
fn a_sample_changed_since_the_check_is_never_replaced_in_the_osz() {
    let mut set = set("export-osz-sample");
    let id = set.check();
    let taken = set.new_samples().remove(0);
    write_new(&taken, b"the mapper's own").unwrap();
    let archive = set.scratch.path("out.osz");
    set.app.run_export_osz(id, archive.clone()).unwrap();
    wait_main(&mut set.app);
    assert!(set.app.export_status().write_error.is_some() && !archive.exists());
    assert_eq!(std::fs::read(&taken).unwrap(), b"the mapper's own");
}

/// Choosing .osz must not let Save write into the difficulties of a map set to Hitsound-only.
#[test]
fn the_osz_choice_leaves_the_kept_one_alone() {
    let mut set = set("export-osz-on-save");
    let choices = ExportChoices { write_mode: ExportWriteMode::HitsoundOnly, on_save: true, ..ExportChoices::default() };
    set.app.doc_session.document.as_mut().unwrap().export_choices = Some(choices);
    set.check();
    assert_eq!(set.app.document().unwrap().export_choices().unwrap().write_mode, ExportWriteMode::HitsoundOnly);
    assert!(set.app.export_on_save_targets().is_err());
}

#[test]
fn the_osz_choice_is_not_kept_with_the_map() {
    let mut set = set("export-osz-kept");
    set.check();
    assert_eq!(set.app.document().unwrap().export_choices().unwrap().write_mode, ExportWriteMode::Direct, "older builds cannot read another value");
}

/// What the mapper changed in Target since the last Export goes into the archive too. An .osz writes
/// nothing into the mapset, so it is no Export into Target to remember.
#[test]
fn a_change_of_the_mapper_is_in_the_osz() {
    let mut set = set("export-osz-own-change");
    let options = ExportOptions { targets: vec![set.target.clone()], ..ExportOptions::default() };
    let id = set.app.request_export_preview(options).unwrap();
    wait_preview(&mut set.app);
    set.app.run_export(id).unwrap();
    wait_main(&mut set.app);
    assert_eq!(set.app.error(), None);

    let written = std::fs::read_to_string(&set.target).unwrap();
    let hit = left_out_tests::line(&written, "256,192,1000,").to_owned();
    let changed = written.replace(&hit, "256,192,1000,1,8,0:0:0:35:");
    write_new(&set.target, changed.as_bytes()).unwrap();
    let record = crate::export::last_export::path(&set.app.shell.data_root, &set.target).unwrap();
    let before = std::fs::read(&record).unwrap();
    let id = set.check();
    assert_eq!(set.app.export_status().preview.unwrap().plan.own[0].kept.len(), 1);
    let archive = set.scratch.path("out.osz");
    set.app.run_export_osz(id, archive.clone()).unwrap();
    wait_main(&mut set.app);
    assert_eq!((set.app.error(), set.app.export_status().write_error), (None, None));
    let packed = String::from_utf8(set.unpacked(&archive).remove("Target.osu").unwrap()).unwrap();
    assert!(left_out_tests::line(&packed, "256,192,1000,").starts_with("256,192,1000,1,8,"), "{packed}");
    assert!(set.app.status().contains("1 change of yours kept."), "{}", set.app.status());
    assert_eq!(std::fs::read(&record).unwrap(), before);
}
