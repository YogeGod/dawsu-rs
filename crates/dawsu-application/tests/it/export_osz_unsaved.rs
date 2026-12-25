//! Owner check (2026-12-11, build 3 plan "Export test"): does `Export .osz…` with unsaved edits
//! write the same `.osu` bytes that Save writes for that document?
//!
//! Measured answer: no. `request_export_osz` packs the mapset folder as it is on disk
//! (`app_save_io/osz_export.rs`), so unsaved edits are left out. The app's unsaved-edits prompt
//! offers "Save & Export…" (Save first, then the archive holds the Save bytes) or "Export saved
//! files as-is…" (the archive holds the last saved bytes). This test pins both results.

use dawsu_application::Application;
use dawsu_osu_format::{OszImport, OszLimits, import_osz};
use dawsu_test_support::Scratch;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAP: &str = "Artist - Song (Tester) [Normal].osu";

fn poll_until_idle(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.is_busy() {
        assert!(Instant::now() < deadline, "timed out waiting for background job: {}", app.status());
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn map_text() -> String {
    "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Tester\nVersion:Normal\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n".into()
}

/// The `.osu` bytes inside the archive at `osz`.
fn osu_bytes_in(osz: &Path, songs: &Path) -> Vec<u8> {
    std::fs::create_dir_all(songs).unwrap();
    let folder = match import_osz(osz, songs, OszLimits::default(), &|| false, &mut |_, _| {}).unwrap() {
        OszImport::Imported { folder } => folder,
        other => panic!("expected an imported folder, got {other:?}"),
    };
    std::fs::read(folder.join(MAP)).unwrap()
}

fn export(app: &mut Application, target: PathBuf) {
    app.request_export_osz(target.clone());
    poll_until_idle(app);
    assert_eq!(app.error(), None);
    assert!(target.is_file(), "{}", app.status());
}

#[test]
fn export_osz_with_unsaved_edits_packs_the_saved_file_and_save_first_packs_the_save_bytes() {
    let scratch = Scratch::new("app-osz-export-unsaved");
    let mapset = scratch.path("Mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let map_path = mapset.join(MAP);
    let before = map_text().into_bytes();
    std::fs::write(&map_path, &before).unwrap();
    std::fs::write(mapset.join("audio.mp3"), b"mp3-bytes").unwrap();
    let out = scratch.path("Output");
    std::fs::create_dir_all(&out).unwrap();

    let mut app = Application::headless();
    app.request_open(map_path.clone());
    poll_until_idle(&mut app);
    assert!(app.document().is_some(), "{:?}", app.error());

    // An unsaved edit: the hit's volume.
    app.command("selectAll");
    app.selection_volume(42, false);
    assert!(app.is_dirty());

    // "Export saved files as-is…": the archive holds the bytes on disk, not the edit.
    export(&mut app, out.join("as-is.osz"));
    let as_is = osu_bytes_in(&out.join("as-is.osz"), &scratch.path("Songs-as-is"));
    assert_eq!(as_is, before, "export with unsaved edits packs the last saved file");

    // "Save & Export…": Save, then export. The archive holds exactly the Save bytes.
    app.save();
    poll_until_idle(&mut app);
    assert!(!app.is_dirty(), "{:?}", app.error());
    let saved = std::fs::read(&map_path).unwrap();
    assert_ne!(saved, before, "the edit reached the saved file");
    export(&mut app, out.join("saved.osz"));
    let after_save = osu_bytes_in(&out.join("saved.osz"), &scratch.path("Songs-saved"));
    assert_eq!(after_save, saved, "export after Save packs the Save bytes");
    assert_ne!(as_is, saved, "so Export with unsaved edits differs from what Save writes");
}
