use dawsu_application::Application;
use dawsu_osu_format::{OszImport, OszLimits, import_osz};
use dawsu_test_support::Scratch;
use std::path::Path;
use std::time::{Duration, Instant};

fn poll_until_idle(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.is_busy() {
        assert!(Instant::now() < deadline, "timed out waiting for background job");
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn minimal_osu(artist: &str, title: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:{title}\nArtist:{artist}\nCreator:Tester\nVersion:Normal\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
    )
}

fn list_unpacked(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let rel = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &format!("{rel}/"), out);
            } else {
                out.push((rel, std::fs::read(entry.path()).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

#[test]
fn suggested_osz_filename_sanitizes_metadata_and_falls_back_to_folder_name() {
    let scratch = Scratch::new("app-osz-suggested-name");
    let mut app = Application::headless();
    assert_eq!(app.suggested_osz_filename(), None, "no document open");

    // 1. Artist + Title with forbidden Windows characters and trailing dots.
    let dir1 = scratch.path("12345 Fallback Name");
    std::fs::create_dir_all(&dir1).unwrap();
    let map1 = dir1.join("Map.osu");
    std::fs::write(&map1, minimal_osu("Camellia", "Exit: <Earth?> *A/B\\C|D\"E...")).unwrap();
    app.request_open(map1);
    poll_until_idle(&mut app);
    assert_eq!(app.suggested_osz_filename().as_deref(), Some("Camellia - Exit Earth ABCDE.osz"));

    // 2. Blank Artist & Title falls back to sanitized mapset folder name.
    let dir2 = scratch.path("My Mapset Folder");
    std::fs::create_dir_all(&dir2).unwrap();
    let map2 = dir2.join("Blank.osu");
    std::fs::write(&map2, minimal_osu("", "")).unwrap();
    app.request_open(map2);
    poll_until_idle(&mut app);
    assert_eq!(app.suggested_osz_filename().as_deref(), Some("My Mapset Folder.osz"));

    // 3. Reserved Windows device name (CON) falls back to folder name.
    let dir3 = scratch.path("SafeFolder");
    std::fs::create_dir_all(&dir3).unwrap();
    let map3 = dir3.join("Reserved.osu");
    std::fs::write(&map3, minimal_osu("CON", "")).unwrap();
    app.request_open(map3);
    poll_until_idle(&mut app);
    assert_eq!(app.suggested_osz_filename().as_deref(), Some("SafeFolder.osz"));
}

#[test]
fn request_export_osz_creates_valid_archive_in_background_and_skips_staging_files() {
    let scratch = Scratch::new("app-osz-export-valid");
    let mapset = scratch.path("Mapset");
    std::fs::create_dir_all(mapset.join("sb")).unwrap();
    let map_path = mapset.join("Artist - Song (Tester) [Normal].osu");
    let map_bytes = minimal_osu("Artist", "Song");
    std::fs::write(&map_path, map_bytes.as_bytes()).unwrap();
    std::fs::write(mapset.join("audio.mp3"), b"mp3-bytes").unwrap();
    std::fs::write(mapset.join("normal-hitnormal2.wav"), b"wav-bytes").unwrap();
    std::fs::write(mapset.join("sb/bg.png"), b"png-bytes").unwrap();
    // Internal temp/staging files must be excluded from the archive.
    std::fs::write(mapset.join(".normal-hitnormal2.wav.dawsu-moving"), b"temp").unwrap();
    std::fs::write(mapset.join(".export.osz.partial-123-0"), b"partial").unwrap();

    let mut app = Application::headless();
    app.request_open(map_path);
    poll_until_idle(&mut app);
    assert!(app.document().is_some());

    let out_dir = scratch.path("Output");
    std::fs::create_dir_all(&out_dir).unwrap();
    let target = out_dir.join("Artist - Song.osz");

    app.request_export_osz(target.clone());
    assert!(app.is_busy(), "export must run on a background worker thread");
    poll_until_idle(&mut app);

    assert_eq!(app.error(), None);
    assert!(app.status().starts_with("Exported Artist - Song.osz ("), "unexpected status: {}", app.status());
    assert!(target.is_file(), "exported .osz must exist on disk");

    let songs = scratch.path("Songs");
    std::fs::create_dir_all(&songs).unwrap();
    let folder = match import_osz(&target, &songs, OszLimits::default(), &|| false, &mut |_, _| {}).unwrap() {
        OszImport::Imported { folder } => folder,
        other => panic!("expected imported folder, got {other:?}"),
    };
    assert_eq!(
        list_unpacked(&folder),
        vec![
            ("Artist - Song (Tester) [Normal].osu".to_string(), map_bytes.into_bytes()),
            ("audio.mp3".to_string(), b"mp3-bytes".to_vec()),
            ("normal-hitnormal2.wav".to_string(), b"wav-bytes".to_vec()),
            ("sb/bg.png".to_string(), b"png-bytes".to_vec()),
        ]
    );
}

#[test]
fn request_export_osz_refuses_target_inside_mapset_folder() {
    let scratch = Scratch::new("app-osz-export-inside");
    let mapset = scratch.path("Mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let map_path = mapset.join("Map.osu");
    std::fs::write(&map_path, minimal_osu("Artist", "Song")).unwrap();

    let mut app = Application::headless();
    app.request_open(map_path);
    poll_until_idle(&mut app);

    let bad_target = mapset.join("Artist - Song.osz");
    app.request_export_osz(bad_target.clone());
    poll_until_idle(&mut app);

    assert_eq!(app.error(), Some("Choose a folder outside the mapset folder."));
    assert!(!bad_target.exists(), "no archive should be written inside the mapset folder");
}

#[test]
fn export_osz_command_is_registered_and_requires_open_document() {
    let scratch = Scratch::new("app-osz-command");
    let map_path = scratch.path("Map.osu");
    std::fs::write(&map_path, minimal_osu("Artist", "Song")).unwrap();

    let mut app = Application::headless();
    assert!(
        app.shortcuts().into_iter().any(|(id, label, _)| id == "exportOsz" && label == "Export .osz…"),
        "exportOsz command must be registered in the catalogue"
    );

    app.command("exportOsz");
    assert_eq!(app.requested_edit(), None, "exportOsz must be disabled without an open document");

    app.request_open(map_path);
    poll_until_idle(&mut app);

    app.command("exportOsz");
    assert_eq!(app.requested_edit(), Some("exportOsz"));
}
