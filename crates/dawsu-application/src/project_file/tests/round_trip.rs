//! A project packed on one computer opens on another, in another folder, with everything in it.

use super::*;
use crate::{Application, FxSlotConfig, MixerFxSession};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::MomentId;
use std::time::{Duration, Instant};

/// A 16-bit mono WAV of 200 equal samples.
pub(super) fn wave(value: i16) -> Vec<u8> {
    let mut wav = b"RIFF\xb4\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x90\x01\0\0".to_vec();
    wav.extend((0..200).flat_map(|_| value.to_le_bytes()));
    wav
}

pub(super) fn settle(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.jobs.busy || app.jobs.song_loading {
        app.poll();
        assert!(Instant::now() < deadline, "a job timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

pub(super) fn open_app(computer: &Computer, defaults: &Path, map: &Path) -> Application {
    let mut app = Application::headless_with_projects(computer.data.clone());
    app.shell.preferences.default_samples = defaults.to_path_buf();
    app.request_open(map.to_path_buf());
    settle(&mut app);
    app
}

fn hit(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

/// A map edited and saved in dawsu! itself, with one of everything a session holds.
pub(super) fn edited(scratch: &Scratch, here: &Computer, defaults: &Path) -> PathBuf {
    let map = mapset(scratch);
    let folder = map.parent().unwrap();
    for name in ["hard.osu", "easy.osu"] {
        let text = std::fs::read_to_string(folder.join(name)).unwrap().replace("audio.mp3", "audio.wav");
        std::fs::write(folder.join(name), text).unwrap();
    }
    // Without the video, which a project leaves out, the two folders list the same files.
    std::fs::remove_file(folder.join("video.mp4")).unwrap();
    std::fs::write(folder.join("audio.wav"), wave(100)).unwrap();
    std::fs::write(folder.join("soft-hitclap2.wav"), wave(2000)).unwrap();
    std::fs::create_dir_all(defaults).unwrap();
    std::fs::write(defaults.join("normal-hitnormal.wav"), wave(3000)).unwrap();
    std::fs::write(defaults.join("drum-hitclap.wav"), wave(4000)).unwrap();

    let mut app = open_app(here, defaults, &map);
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| {
        let clap = hit(SampleSet::Soft, Hitsound::Clap, 2);
        hits.add_hit(MomentId(0), clap.clone());
        hits.set_hit_volume(MomentId(0), &clap, 35);
        let loose = hits.add_moment(SongTime::from_ms(1750.0), 80);
        hits.add_hit(loose, hit(SampleSet::Drum, Hitsound::Clap, 0));
    });
    app.save();
    settle(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        settle(&mut app);
    }
    assert!(!app.is_dirty(), "saved");
    drop(app);

    here.save_session(&map, |s| {
        let layout = s.lane_layout.get_or_insert_default();
        layout.lane_names.insert("Skin|normal-hitnormal".into(), "Kick".into());
        layout.lane_colours.insert("Skin|normal-hitnormal".into(), "#ff8800".into());
        layout.lane_order = vec!["Skin|drum-hitclap".into(), "Skin|normal-hitnormal".into()];
        s.lane_gains.insert("Skin|normal-hitnormal".into(), 0.5);
        s.drum_view_enabled = Some(true);
        s.wave_gain = Some(2.0);
        s.time_signatures = Some(vec![crate::EditorTimeSignature { bar: 2, numerator: 7, denominator: 8 }]);
        let slot: FxSlotConfig =
            serde_json::from_value(json!({"slot_id": "1", "plugin_path": "", "name": "Reverb", "wet_dry": 0.25, "state_a_b64": "QUJD"})).unwrap();
        s.mixer_fx = Some(MixerFxSession { strips: BTreeMap::from([("master".into(), vec![slot])]) });
    });
    map
}

#[test]
fn a_project_opens_on_another_computer_with_the_same_hits_and_lanes() {
    let scratch = Scratch::new("project-file-app");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let defaults = scratch.path("defaults");
    let map = edited(&scratch, &here, &defaults);
    let before = open_app(&here, &defaults, &map);
    // Not the whole data folder: the open app holds its own lock files there.
    let records = || stores::PACKED.iter().map(|name| tree(&here.data.join(name))).collect::<Vec<_>>();
    let (songs, data) = (tree(&scratch.path("Songs")), records());

    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();
    assert_eq!(tree(&scratch.path("Songs")), songs, "packing changes nothing in the map's folder");
    assert_eq!(records(), data, "and nothing in the data folder");

    let opened = there.open(&file, &scratch.path("there/open-projects/one")).unwrap();
    assert_eq!(there.session(&opened.map), here.session(&map), "the whole session");
    let after = open_app(&there, &defaults, &opened.map);
    let (a, b) = (before.document().unwrap(), after.document().unwrap());
    assert_eq!(b.composer.hitsounds(), a.composer.hitsounds());
    let loose = |d: &crate::Document| d.composer.hitsounds().moments().iter().filter(|m| m.place() == dawsu_hitsounding::Place::NoObject).count();
    assert_eq!(loose(b), 1, "the loose hit came along");
    assert_eq!(b.composer.lanes, a.composer.lanes);
    assert_eq!(b.lane_layout(), a.lane_layout());
    assert_eq!(b.lane_layout().unwrap().lane_names["Skin|normal-hitnormal"], "Kick");
    assert_eq!(b.time_signatures, a.time_signatures);
    assert!(b.project_save_block.is_none(), "{:?}", b.project_save_block);
}

#[test]
fn every_record_comes_back_for_the_new_folder() {
    let scratch = Scratch::new("project-file-records");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    let sha256 = fill_records(&here, &map);
    here.save_session(&map, |s| {
        s.pending_samples = Some(vec![crate::pending::PendingSample { name: "Soft-Hitclap5.WAV".into(), sha256: sha256.clone() }]);
    });
    let mut keysounds = dawsu_keysounding::KeysoundProject::new(map.to_string_lossy(), "Keysounds");
    keysounds.document.add_track("Lead", 0, false);
    let easy = map.with_file_name("easy.osu").canonicalize().unwrap();
    stores::create(&stores::keysounds_path(&here.roots(), &easy), keysounds.to_json().unwrap().as_bytes()).unwrap();

    let file = scratch.path("Song.dawsuhs");
    let packed = here.pack(&map, &file).unwrap();
    assert!(packed.missing_sounds.is_empty());
    let opened = there.open(&file, &scratch.path("there/open-projects/one")).unwrap();
    assert_eq!(opened.save_id, packed.save_id);
    assert_eq!(opened.origin, packed.origin);

    let folder = opened.map.parent().unwrap();
    assert_eq!(opened.map, folder.join("hard.osu"));
    let mut expected = tree(map.parent().unwrap());
    expected.remove("video.mp4");
    assert_eq!(tree(folder), expected, "the mapset without its video");
    assert_eq!(opened.origin.left_out_videos, ["video.mp4"]);
    assert_eq!(opened.origin.imported.len(), expected.len());
    assert_eq!(opened.origin.imported["sb/bg.png"], dawsu_foundation::digest::sha256_hex(b"picture"));

    let old = map.canonicalize().unwrap();
    for store in stores::MapsetStore::ALL {
        let read = |computer: &Computer, folder: &Path| -> Value {
            serde_json::from_slice(&std::fs::read(store.path(&computer.roots(), folder)).unwrap_or_else(|e| panic!("{store:?}: {e}"))).unwrap()
        };
        let (was, is) = (store.checked(&serde_json::to_vec(&read(&here, old.parent().unwrap())).unwrap()).unwrap(), read(&there, folder));
        assert_eq!(serde_json::from_slice::<Value>(&was).unwrap(), is, "{store:?}");
    }
    assert!(stores::generated_path(&there.roots(), &opened.map).is_file(), "the Generate record");
    let last_export = std::fs::read(stores::last_export_path(&there.roots(), &opened.map).unwrap()).unwrap();
    assert_eq!(last_export, last_export_record(), "what the last Export wrote");
    let read = |path: PathBuf| dawsu_keysounding::KeysoundProject::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(read(stores::keysounds_path(&there.roots(), &folder.join("easy.osu"))).document, keysounds.document, "of the other difficulty");
    assert_eq!(std::fs::read(there.data.join("pending-samples").join(format!("{sha256}.wav"))).unwrap(), b"RIFF kept sound");
    assert!(!opened.map.parent().unwrap().parent().unwrap().join("sounds").exists(), "no staging folder is left");
}

/// dawsu! takes a damaged record for none, so it does not stop a save either.
#[test]
fn a_damaged_record_of_the_last_export_is_left_out() {
    let scratch = Scratch::new("project-file-damaged-export");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    fill_records(&here, &map);
    let record = stores::last_export_path(&here.roots(), &map.canonicalize().unwrap()).unwrap();
    std::fs::write(&record, b"{ not json").unwrap();
    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();
    assert!(entries(&file).keys().all(|name| !name.starts_with("data/last-exports/")));
}

#[test]
fn an_old_editor_session_and_an_open_keysound_file_come_along() {
    let scratch = Scratch::new("project-file-legacy");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    let key = dawsu_foundation::display_path(map.canonicalize().unwrap()).to_lowercase();
    let hash = dawsu_foundation::digest::sha256_hex(key.as_bytes());
    let legacy = scratch.path("old-editor");
    std::fs::create_dir_all(&legacy).unwrap();
    let old = br#"{"Version":3,"LocatorLeft":21,"SongOffset":-3.5,"Unanchored":[{"Lane":"Skin|soft-hitclap","Time":250}]}"#;
    std::fs::write(legacy.join(format!("Hard-{}.json", hash[..12].to_uppercase())), old).unwrap();
    let mut keysounds = dawsu_keysounding::KeysoundProject::new("", "Mine");
    keysounds.document.add_track("Elsewhere", 0, false);
    let elsewhere = scratch.path("mine.dawsuks");
    std::fs::write(&elsewhere, keysounds.to_json().unwrap()).unwrap();

    let request =
        PackRequest { map: &map, roots: DataRoots { legacy: Some(&legacy), ..here.roots() }, open_keysounds: Some(&elsewhere), origin: None, plugins: &[] };
    let file = scratch.path("Song.dawsuhs");
    pack_project(&request, &file, RUN, &mut |_, _| {}).unwrap();
    let opened = there.open(&file, &scratch.path("there/one")).unwrap();
    let session = there.session(&opened.map);
    assert_eq!((session.locator_left, session.song_offset), (21.0, -3.5));
    assert_eq!(session.unanchored.unwrap().len(), 1);
    let json = std::fs::read_to_string(stores::keysounds_path(&there.roots(), &opened.map)).unwrap();
    assert!(json.contains("Elsewhere"));
}

/// Generate names its difficulty after the song, and many artists and titles have a comma.
#[test]
fn a_generated_difficulty_with_a_comma_in_its_name_comes_along() {
    let scratch = Scratch::new("project-file-comma");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    let source = dawsu_osu_format::OsuFile::read(MAP_TEXT.replace("Artist:Artist", "Artist:One, Two").into_bytes()).file;
    let name = dawsu_hitsounding::generate::file_name_for(&source, "hard.osu", "Hitsounds");
    assert_eq!(name, "One, Two - Song (Mapper) [Hitsounds].osu");
    let record = json!({"version": 1, "file_name": name, "sha256": "0", "mixes": ["normal-hitnormal9.wav"]});
    let bytes = serde_json::to_vec(&record).unwrap();
    stores::create(&stores::generated_path(&here.roots(), &map.canonicalize().unwrap()), &bytes).unwrap();

    let file = scratch.path("Song.dawsuhs");
    here.pack(&map, &file).unwrap();
    let opened = there.open(&file, &scratch.path("there/one")).unwrap();
    let kept: Value = serde_json::from_slice(&std::fs::read(stores::generated_path(&there.roots(), &opened.map)).unwrap()).unwrap();
    assert_eq!(kept, record);
}

#[test]
fn an_open_keysound_file_that_is_gone_stops_the_pack() {
    let scratch = Scratch::new("project-file-keysounds-gone");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    let gone = scratch.path("moved-away.dawsuks");
    let request = PackRequest { map: &map, roots: here.roots(), open_keysounds: Some(&gone), origin: None, plugins: &[] };
    let error = pack_project(&request, &scratch.path("Song.dawsuhs"), RUN, &mut |_, _| {}).unwrap_err();
    assert!(error.contains("keysound project of hard.osu") && error.contains("so nothing was saved"), "{error}");
    assert!(!scratch.path("Song.dawsuhs").exists());
}

#[test]
fn a_video_that_was_added_later_is_listed_as_left_out() {
    let scratch = Scratch::new("project-file-later-video");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    let first = here.pack(&map, &scratch.path("a.dawsuhs")).unwrap();
    std::fs::write(map.with_file_name("later.avi"), b"later").unwrap();
    let request = PackRequest { map: &map, roots: here.roots(), open_keysounds: None, origin: Some(&first.origin), plugins: &[] };
    let again = pack_project(&request, &scratch.path("b.dawsuhs"), RUN, &mut |_, _| {}).unwrap();
    assert_eq!(again.origin.left_out_videos, ["video.mp4", "later.avi"]);
    assert_eq!(again.origin.imported, first.origin.imported);
}

#[test]
fn a_second_save_keeps_what_the_project_was_made_from() {
    let scratch = Scratch::new("project-file-origin");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    let (first, second) = (scratch.path("a.dawsuhs"), scratch.path("b.dawsuhs"));
    let packed = here.pack(&map, &first).unwrap();
    let opened = there.open(&first, &scratch.path("there/one")).unwrap();
    std::fs::write(&opened.map, MAP_TEXT.replace("Hard", "Insane")).unwrap();
    let request = PackRequest { map: &opened.map, roots: there.roots(), open_keysounds: None, origin: Some(&opened.origin), plugins: &[] };
    let again = pack_project(&request, &second, RUN, &mut |_, _| {}).unwrap();
    assert_eq!(again.origin, packed.origin, "the hashes and the left-out video of the first import");
    assert_ne!(again.save_id, packed.save_id);
}

#[test]
fn packing_twice_gives_the_same_content_but_for_the_ids() {
    let scratch = Scratch::new("project-file-same");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    fill_records(&here, &map);
    here.save_session(&map, |s| s.lane_gains = BTreeMap::from([("Skin|soft-hitclap".into(), 0.5)]));
    let packed = here.pack(&map, &scratch.path("a.dawsuhs")).unwrap();
    let request = PackRequest { map: &map, roots: here.roots(), open_keysounds: None, origin: Some(&packed.origin), plugins: &[] };
    pack_project(&request, &scratch.path("b.dawsuhs"), RUN, &mut |_, _| {}).unwrap();
    let [mut a, mut b] = ["a.dawsuhs", "b.dawsuhs"].map(|name| entries(&scratch.path(name)));
    for side in [&mut a, &mut b] {
        edit(side, MANIFEST, |m| m["save_id"] = Value::Null);
    }
    assert_eq!(a, b);
}

#[test]
fn a_video_that_a_difficulty_uses_as_its_song_stays_in() {
    let scratch = Scratch::new("project-file-video-song");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    std::fs::write(&map, MAP_TEXT.replace("audio.mp3", "Video.MP4")).unwrap();
    std::fs::write(map.with_file_name("other.avi"), b"other").unwrap();
    let packed = here.pack(&map, &scratch.path("Song.dawsuhs")).unwrap();
    assert_eq!(packed.origin.left_out_videos, ["other.avi"]);
    assert!(entries(&scratch.path("Song.dawsuhs")).contains_key("map/video.mp4"));
}

#[test]
fn a_kept_sound_that_is_gone_is_named_and_one_that_changed_stops_the_pack() {
    let scratch = Scratch::new("project-file-sounds");
    let (here, there) = (Computer::new(&scratch, "here"), Computer::new(&scratch, "there"));
    let map = mapset(&scratch);
    let sha256 = dawsu_foundation::digest::sha256_hex(b"sound");
    here.save_session(&map, |s| {
        s.pending_samples = Some(vec![crate::pending::PendingSample { name: "soft-hitclap5.wav".into(), sha256: sha256.clone() }]);
    });
    let file = scratch.path("Song.dawsuhs");
    assert_eq!(here.pack(&map, &file).unwrap().missing_sounds, ["soft-hitclap5.wav"]);
    there.open(&file, &scratch.path("there/one")).unwrap();

    stores::create(&here.data.join("pending-samples").join(format!("{sha256}.wav")), b"other").unwrap();
    let error = here.pack(&map, &scratch.path("again.dawsuhs")).unwrap_err();
    assert!(error.contains("soft-hitclap5.wav changed"), "{error}");
    assert!(!scratch.path("again.dawsuhs").exists());
}
