//! Export into one `.osz`: the archive holds the mapset as Export would leave it, and the mapset
//! folder stays as it was.

use super::*;
use dawsu_osu_format::{OszImport, OszLimits, import_osz};
use std::collections::BTreeMap;

struct Set {
    scratch: Scratch,
    app: Application,
    target: PathBuf,
}

/// A mapset with a clap drawn in Source, a plain Target, a third difficulty and a song.
fn set(name: &str) -> Set {
    let scratch = Scratch::new(name);
    let folder = scratch.path("set");
    std::fs::create_dir_all(folder.join("sb")).unwrap();
    let plain = |version: &str| MAP.replace("DIFF", version).replace("EVENTS", "");
    std::fs::write(folder.join("Source.osu"), plain("Source").replace("1000,1,0,", "1000,1,8,")).unwrap();
    std::fs::write(folder.join("Target.osu"), plain("Target")).unwrap();
    std::fs::write(folder.join("Other.osu"), plain("Other")).unwrap();
    std::fs::write(folder.join("song.mp3"), b"song").unwrap();
    std::fs::write(folder.join("sb/bg.png"), b"png").unwrap();
    let mut app = Application::headless();
    app.shell.data_root = scratch.path("data");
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
    set.app.run_export_osz(id, archive.clone()).unwrap();
    assert!(set.app.is_busy() && set.app.has_active_background_jobs());
    wait_main(&mut set.app);

    assert_eq!((set.app.error(), set.app.export_status().write_error), (None, None));
    assert!(set.app.status().starts_with("Exported out.osz ("), "{}", set.app.status());
    assert_eq!(files(&folder), before, "the mapset is only read");
    assert!(!set.app.backups_folder().exists(), "nothing to back up");
    let packed = set.unpacked(&archive);
    assert_ne!(packed["Target.osu"], before["Target.osu"], "the clap is in it");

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
    std::fs::write(set.scratch.path("set").join("Other.osu"), MAP.replace("DIFF", "Changed").replace("EVENTS", "")).unwrap();
    let archive = set.scratch.path("out.osz");
    set.app.run_export_osz(id, archive.clone()).unwrap();
    wait_main(&mut set.app);
    assert_eq!(set.app.export_status().write_error, Some("The mapset folder changed in the meantime. Try again."));
    assert!(!archive.exists());
}

#[test]
fn the_osz_choice_is_not_kept_with_the_map() {
    let mut set = set("export-osz-kept");
    set.check();
    assert_eq!(set.app.document().unwrap().export_choices().unwrap().write_mode, ExportWriteMode::Direct, "older builds cannot read another value");
}
