use dawsu_application::{Document, STANDARD_SILENT_WAV, save_document};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_test_support::Scratch;

const MAP: &[u8] = b"osu file format v14\r\n// untouched comment\r\n[General]\r\nMode:0\r\n[Metadata]\r\nTitle:Test\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
fn clap() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) }
}
#[test]
fn copied_map_edit_save_reopen_keeps_untouched_bytes_and_history() {
    let scratch = Scratch::new("application-save");
    let path = scratch.path("test.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut d = Document::read(&path).unwrap();
    d.composer.add(1000.0, clap(), 80, 5.0);
    let result = save_document(&d, scratch.path("backups")).unwrap();
    assert!(result.problems.is_empty());
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"osu file format v14\r\n// untouched comment\r\n"));
    let reopened = Document::read(&path).unwrap();
    assert!(reopened.composer.hitsounds().moments()[0].has_hit(&clap()));
    assert!(d.composer.history.can_undo());
}
#[test]
fn external_edit_is_preserved_and_not_reported_as_a_successful_save() {
    let scratch = Scratch::new("application-conflict");
    let path = scratch.path("test.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut d = Document::read(&path).unwrap();
    d.composer.add(1000.0, clap(), 80, 5.0);
    std::fs::write(&path, b"external editor wrote this").unwrap();
    assert!(save_document(&d, scratch.path("backups")).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"external editor wrote this");
    assert!(d.composer.dirty());
}
#[test]
fn undo_after_save_can_be_saved_again_without_losing_the_undo() {
    let scratch = Scratch::new("application-save-undo-save");
    let path = scratch.path("test.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut d = Document::read(&path).unwrap();
    d.composer.add(1000.0, clap(), 80, 5.0);
    let first = save_document(&d, scratch.path("backups")).unwrap();
    d.file = first.file;
    d.composer.mark_saved();
    d.composer.undo();
    save_document(&d, scratch.path("backups")).unwrap();
    let reopened = Document::read(&path).unwrap();
    assert!(!reopened.composer.hitsounds().moments()[0].has_hit(&clap()));
    assert_eq!(std::fs::read(&path).unwrap(), MAP);
}

fn sample(path: &std::path::Path, data: &[i16]) {
    let size = (data.len() * 2) as u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data");
    wav.extend(size.to_le_bytes());
    wav.extend(data.iter().flat_map(|value| value.to_le_bytes()));
    std::fs::write(path, wav).unwrap();
}

#[test]
fn mixes_different_sets_and_indexes_when_saving_a_circle() {
    let scratch = Scratch::new("application-save-mix");
    let root = scratch.path("mapset");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("test.osu");
    let backups = scratch.path("backups");
    std::fs::write(&path, MAP).unwrap();
    let normal = root.join("normal-hitnormal2.wav");
    let clap = root.join("soft-hitclap3.wav");
    sample(&normal, &[8192, 0, 4096]);
    sample(&clap, &[0, 8192]);
    // The circle already uses the numbered hitnormal. At 50%, both layers should be audible.
    let original = String::from_utf8(MAP.to_vec()).unwrap().replace("0:0:0:0:", "1:0:2:50:");
    std::fs::write(&path, &original).unwrap();
    let mut d = Document::read(&path).unwrap();
    d.composer.add(1000.0, SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) }, 50, 5.0);
    let initial_files = || std::fs::read_dir(&root).unwrap().count();
    assert_eq!(initial_files(), 3);
    std::fs::write(&path, "external edit").unwrap();
    assert!(save_document(&d, backups.clone()).err().unwrap().contains("changed on disk"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "external edit");
    assert_eq!(initial_files(), 3);

    std::fs::write(&path, &original).unwrap();
    std::fs::write(&backups, "backup destination is blocked").unwrap();
    assert!(save_document(&d, backups.clone()).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(initial_files(), 3);
    std::fs::remove_file(&backups).unwrap();

    let original_clap = std::fs::read(&clap).unwrap();
    let original_normal = std::fs::read(&normal).unwrap();
    std::fs::remove_file(&clap).unwrap();
    let missing = save_document(&d, backups.clone()).err().unwrap();
    assert!(missing.contains("soft-hitclap3"), "{missing}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(initial_files(), 2);
    std::fs::write(&clap, &original_clap).unwrap();

    let saved = save_document(&d, backups.clone()).unwrap();
    assert!(saved.problems.is_empty());
    let reopened = Document::read(&path).unwrap();
    let moment = &reopened.composer.hitsounds().moments()[0];
    // Save merges per role: the hitnormal and the clap each get their own file at one new index.
    let mut hits: Vec<_> = moment.hits().cloned().collect();
    hits.sort();
    assert_eq!(hits, [std_lane(SampleSet::Normal, Hitsound::Normal, 4), std_lane(SampleSet::Soft, Hitsound::Clap, 4)]);
    assert_eq!(moment.volume(), 50);
    assert_eq!(dawsu_audio::decode(&root.join("normal-hitnormal4.wav")).unwrap().sample_rate, 48000);
    assert_frames(&root.join("normal-hitnormal4.wav"), &[0.25, 0.0, 0.125]);
    assert_frames(&root.join("soft-hitclap4.wav"), &[0.0, 0.25]);
    let bytes = std::fs::read(&path).unwrap();
    let expected = original.replace("256,192,1000,1,0,1:0:2:50:", "256,192,1000,1,8,1:2:4:50:");
    assert_eq!(bytes, expected.as_bytes());
    let backup_dir = std::fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path();
    let backup = std::fs::read_dir(backup_dir).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read_to_string(backup).unwrap(), original);
    d.file = saved.file;
    d.composer.mark_saved();
    save_document(&d, backups.clone()).unwrap();
    save_document(&reopened, backups).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(initial_files(), 5);
    assert_eq!(std::fs::read(normal).unwrap(), original_normal);
    assert_eq!(std::fs::read(clap).unwrap(), original_clap);
}

#[test]
fn mixes_slider_tail_with_reserved_indexes_and_checked_green_lines() {
    let scratch = Scratch::new("application-slider-mix");
    let root = scratch.path("mapset");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("Hard.osu");
    let sibling = root.join("Easy.osu");
    let backups = scratch.path("backups");
    let slider = "256,192,1000,2,0,L|396:192,1,140,0|0,1:0|1:0,1:0:0:0:";
    let neighbor = "256,192,2000,1,0,1:0:2:70:";
    let header = String::from_utf8(MAP.to_vec()).unwrap().replace("0,500,4,1,0,100,1,0", "0,500,4,1,2,50,1,0").replace("256,192,1000,1,0,0:0:0:0:\r\n", "");
    let old = format!("{header}{slider}\r\n{neighbor}\r\n");
    let sibling_bytes = format!("{header}256,192,3000,1,0,1:0:4:100:\r\n");
    std::fs::write(&path, &old).unwrap();
    std::fs::write(&sibling, &sibling_bytes).unwrap();
    let original_normal = root.join("normal-hitnormal2.wav");
    let original_clap = root.join("soft-hitclap3.wav");
    sample(&original_normal, &[8192, 0, 4096]);
    sample(&original_clap, &[0, 8192]);
    let normal_bytes = std::fs::read(&original_normal).unwrap();
    let clap_bytes = std::fs::read(&original_clap).unwrap();
    let generated = root.join("normal-hitnormal5.wav");
    let mut d = Document::read(&path).unwrap();
    let add = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) };
    d.composer.add(1500.0, add, 50, 1.0);
    std::fs::write(&backups, "cannot use this as a directory").unwrap();
    assert!(save_document(&d, backups.clone()).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
    assert!(!generated.exists());
    std::fs::remove_file(&backups).unwrap();
    let saved = save_document(&d, backups.clone()).unwrap();
    let new_bytes = std::fs::read(&path).unwrap();
    let reopened = Document::read(&path).unwrap();
    assert_eq!(reopened.file.line_text(reopened.file.hit_objects()[1].line()).as_deref(), Some(neighbor));
    let tail = reopened.composer.hitsounds().moments().iter().find(|m| m.time().ms() == 1500.0).unwrap();
    // Save merges per role: the tail keeps a hitnormal and gets its clap back as a clap.
    assert_eq!(tail.volume(), 50);
    let mut hits: Vec<_> = tail.hits().cloned().collect();
    hits.sort();
    assert_eq!(hits, [std_lane(SampleSet::Normal, Hitsound::Normal, 5), std_lane(SampleSet::Soft, Hitsound::Clap, 5)]);
    assert_frames(&generated, &[0.25, 0.0, 0.125]);
    assert_frames(&root.join("soft-hitclap5.wav"), &[0.0, 0.25]);
    let text = String::from_utf8(new_bytes.clone()).unwrap();
    let slider = "256,192,1000,2,0,L|396:192,1,140,0|8,1:0|1:2,1:0:0:0:";
    assert!(text.contains(&format!("{slider}\r\n{neighbor}\r\n")), "{text}");
    assert!(text.contains("1500,") && text.contains("2000,") && !text.contains("1506,"), "{text}");
    d.file = saved.file;
    d.composer.mark_saved();
    save_document(&d, backups.clone()).unwrap();
    save_document(&reopened, backups).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), new_bytes);
    assert_eq!(std::fs::read_to_string(&sibling).unwrap(), sibling_bytes);
    assert_eq!(std::fs::read(original_normal).unwrap(), normal_bytes);
    assert_eq!(std::fs::read(original_clap).unwrap(), clap_bytes);
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 6);
}

fn std_lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

fn file_names(root: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(root).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn assert_frames(path: &std::path::Path, expected: &[f32]) {
    let clip = dawsu_audio::decode(path).unwrap();
    let actual: Vec<f32> = clip.samples.chunks_exact(clip.channels).map(|frame| frame[0]).collect();
    // A mix dawsu! makes is padded with silence to 25 ms (osu! ranking, 2026-12-10).
    let padded = actual.len() > expected.len() && actual.len() == 1200 && actual[expected.len()..].iter().all(|a| *a == 0.0);
    assert!(actual.len() == expected.len() || padded, "{}: {} frames, {:?}", path.display(), actual.len(), &actual[..expected.len().min(actual.len())]);
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 0.0001, "{}: {actual:?} vs {expected:?}", path.display());
    }
}

/// A mapset whose difficulty has `objects` and the timing line `timing`, beside 48 kHz mono samples.
fn mapset(scratch: &Scratch, objects: &str, timing: &str, samples: &[(&str, &[i16])]) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = scratch.path("mapset");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("test.osu");
    let text = String::from_utf8(MAP.to_vec()).unwrap().replace("0,500,4,1,0,100,1,0", timing).replace("256,192,1000,1,0,0:0:0:0:\r\n", objects);
    std::fs::write(&path, text).unwrap();
    for (name, data) in samples {
        sample(&root.join(name), data);
    }
    (root, path)
}

fn moment_at(d: &Document, time: f64) -> dawsu_hitsounding::MomentId {
    dawsu_hitsounding::MomentId(d.composer.hitsounds().moments().iter().position(|m| m.time().ms() == time).unwrap())
}

fn set_hits(d: &mut Document, time: f64, volume: i32, hits: Vec<(SampleIdentity, i32)>) {
    let id = moment_at(d, time);
    d.composer.apply("Set hits", |h| h.set_moment_state(id, volume, hits));
}

fn sorted_hits(d: &Document, time: f64) -> Vec<SampleIdentity> {
    let mut hits: Vec<_> = d.composer.hitsounds().moment(moment_at(d, time)).hits().cloned().collect();
    hits.sort();
    hits
}

/// Reopens the saved difficulty and saves it again: nothing changes.
fn resave_unchanged(path: &std::path::Path, backups: std::path::PathBuf) {
    let bytes = std::fs::read(path).unwrap();
    save_document(&Document::read(path).unwrap(), backups).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn save_keeps_the_hitnormal_and_merges_the_finishes_into_one_file() {
    let scratch = Scratch::new("application-save-roles");
    let (root, path) = mapset(
        &scratch,
        "256,192,1000,1,0,1:0:2:80:\r\n",
        "0,500,4,1,0,100,1,0",
        &[("normal-hitnormal2.wav", &[8192, 0, 4096]), ("drum-hitfinish3.wav", &[0, 8192]), ("soft-hitfinish4.wav", &[4096])],
    );
    let before = file_names(&root);
    let mut d = Document::read(&path).unwrap();
    set_hits(
        &mut d,
        1000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 2), 80),
            (std_lane(SampleSet::Drum, Hitsound::Finish, 3), 80),
            (std_lane(SampleSet::Soft, Hitsound::Finish, 4), 80),
        ],
    );
    let saved = save_document(&d, scratch.path("backups")).unwrap();
    assert!(saved.problems.is_empty());
    let after = file_names(&root);
    eprintln!("before Save: {before:?}\nafter Save:  {after:?}\n{}", std::fs::read_to_string(&path).unwrap());
    assert!(after.iter().all(|name| !name.starts_with("dawsu-mix-")), "{after:?}");
    // The hitnormal is kept as it is. Both finishes go into one finish file; at one volume each
    // set is used once, so soft names it.
    assert_eq!(after, ["drum-hitfinish3.wav", "normal-hitnormal2.wav", "normal-hitnormal5.wav", "soft-hitfinish4.wav", "soft-hitfinish5.wav", "test.osu"]);
    assert_frames(&root.join("normal-hitnormal5.wav"), &[0.25, 0.0, 0.125]);
    assert_frames(&root.join("soft-hitfinish5.wav"), &[0.125, 0.25]);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,1000,1,4,1:2:5:80:\r\n"), "{text}");
    let reopened = Document::read(&path).unwrap();
    assert_eq!(sorted_hits(&reopened, 1000.0), [std_lane(SampleSet::Normal, Hitsound::Normal, 5), std_lane(SampleSet::Soft, Hitsound::Finish, 5)]);
    assert_eq!(reopened.composer.hitsounds().moment(moment_at(&reopened, 1000.0)).volume(), 80);
    resave_unchanged(&path, scratch.path("backups"));
    // Drawing the same sounds again and saving reuses index 5: same line, no new files.
    let bytes = std::fs::read(&path).unwrap();
    let mut again = Document::read(&path).unwrap();
    set_hits(
        &mut again,
        1000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 2), 80),
            (std_lane(SampleSet::Drum, Hitsound::Finish, 3), 80),
            (std_lane(SampleSet::Soft, Hitsound::Finish, 4), 80),
        ],
    );
    save_document(&again, scratch.path("backups")).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(file_names(&root), after);
}

#[test]
fn save_mixes_two_hitnormals_into_one_hitnormal_file() {
    let scratch = Scratch::new("application-save-two-normals");
    let (root, path) = mapset(
        &scratch,
        "256,192,1000,1,0,1:0:2:80:\r\n",
        "0,500,4,1,0,100,1,0",
        &[("normal-hitnormal2.wav", &[8192, 0]), ("soft-hitnormal3.wav", &[0, 8192])],
    );
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 1000.0, 80, vec![(std_lane(SampleSet::Normal, Hitsound::Normal, 2), 80), (std_lane(SampleSet::Soft, Hitsound::Normal, 3), 80)]);
    save_document(&d, scratch.path("backups")).unwrap();
    assert_eq!(file_names(&root), ["normal-hitnormal2.wav", "soft-hitnormal3.wav", "soft-hitnormal4.wav", "test.osu"]);
    assert_frames(&root.join("soft-hitnormal4.wav"), &[0.25, 0.25]);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,1000,1,0,2:0:4:80:\r\n"), "{text}");
    let reopened = Document::read(&path).unwrap();
    assert_eq!(sorted_hits(&reopened, 1000.0), [std_lane(SampleSet::Soft, Hitsound::Normal, 4)]);
    resave_unchanged(&path, scratch.path("backups"));
}

#[test]
fn moments_with_the_same_files_share_one_index() {
    let scratch = Scratch::new("application-save-role-reuse");
    let objects = "256,192,1000,1,0,1:0:2:80:\r\n256,192,2000,1,0,1:0:2:100:\r\n256,192,3000,1,0,1:0:2:80:\r\n256,192,4000,1,0,1:0:2:80:\r\n";
    let (root, path) = mapset(
        &scratch,
        objects,
        "0,500,4,1,0,100,1,0",
        &[("normal-hitnormal2.wav", &[8192]), ("drum-hitfinish3.wav", &[16384]), ("drum-hitwhistle3.wav", &[4096])],
    );
    let mut d = Document::read(&path).unwrap();
    let normal = std_lane(SampleSet::Normal, Hitsound::Normal, 2);
    let finish = std_lane(SampleSet::Drum, Hitsound::Finish, 3);
    // 1000 and 2000 differ in volume but play the same files.
    set_hits(&mut d, 1000.0, 80, vec![(normal.clone(), 80), (finish.clone(), 80)]);
    set_hits(&mut d, 2000.0, 100, vec![(normal.clone(), 100), (finish.clone(), 100)]);
    set_hits(&mut d, 3000.0, 80, vec![(normal.clone(), 80), (std_lane(SampleSet::Drum, Hitsound::Whistle, 3), 80)]);
    // A moment osu! can hold is written on its object, with no file.
    set_hits(&mut d, 4000.0, 80, vec![(normal.clone(), 80), (std_lane(SampleSet::Drum, Hitsound::Finish, 2), 80)]);
    save_document(&d, scratch.path("backups")).unwrap();
    assert_eq!(
        file_names(&root),
        [
            "drum-hitfinish3.wav",
            "drum-hitfinish4.wav",
            "drum-hitwhistle3.wav",
            "drum-hitwhistle4.wav",
            "normal-hitnormal2.wav",
            "normal-hitnormal4.wav",
            "test.osu",
        ]
    );
    let text = std::fs::read_to_string(&path).unwrap();
    for line in ["256,192,1000,1,4,1:3:4:80:", "256,192,2000,1,4,1:3:4:100:", "256,192,3000,1,2,1:3:4:80:", "256,192,4000,1,4,1:3:2:80:"] {
        assert!(text.contains(&format!("{line}\r\n")), "{line} in {text}");
    }
    assert_frames(&root.join("drum-hitfinish4.wav"), &[0.5]);
    assert_frames(&root.join("drum-hitwhistle4.wav"), &[0.125]);

    // A later Save of the same sounds reuses the files already in the mapset.
    let mut reopened = Document::read(&path).unwrap();
    set_hits(&mut reopened, 4000.0, 80, vec![(normal.clone(), 80), (finish.clone(), 80)]);
    save_document(&reopened, scratch.path("backups")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,4000,1,4,1:3:4:80:\r\n"), "{text}");
    assert_eq!(file_names(&root).len(), 7);
}

#[test]
fn a_slider_head_merges_per_role_through_a_green_line() {
    let scratch = Scratch::new("application-save-role-slider");
    let slider = "256,192,1000,2,0,L|396:192,1,140,0|0,1:0|1:0,1:0:0:0:\r\n";
    let (root, path) = mapset(&scratch, slider, "0,500,4,1,2,50,1,0", &[("normal-hitnormal2.wav", &[8192]), ("soft-hitclap3.wav", &[4096])]);
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 1000.0, 50, vec![(std_lane(SampleSet::Normal, Hitsound::Normal, 2), 50), (std_lane(SampleSet::Soft, Hitsound::Clap, 3), 50)]);
    let saved = save_document(&d, scratch.path("backups")).unwrap();
    assert!(saved.problems.is_empty());
    assert_eq!(file_names(&root), ["normal-hitnormal2.wav", "normal-hitnormal4.wav", "soft-hitclap3.wav", "soft-hitclap4.wav", "test.osu"]);
    assert_frames(&root.join("normal-hitnormal4.wav"), &[0.25]);
    assert_frames(&root.join("soft-hitclap4.wav"), &[0.125]);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,1000,2,0,L|396:192,1,140,8|0,1:2|1:0,1:0:0:0:\r\n"), "{text}");
    assert!(text.contains("1000,-100,4,1,4,50,0,0\r\n") && text.contains("1006,-100,4,1,2,50,0,0\r\n"), "{text}");
    let reopened = Document::read(&path).unwrap();
    assert_eq!(sorted_hits(&reopened, 1000.0), [std_lane(SampleSet::Normal, Hitsound::Normal, 4), std_lane(SampleSet::Soft, Hitsound::Clap, 4)]);
    resave_unchanged(&path, scratch.path("backups"));
}

#[test]
fn a_clap_only_merge_writes_a_blank_hitnormal_and_avoids_an_index_with_real_ones() {
    let scratch = Scratch::new("application-save-no-hitnormal");
    let objects = "256,192,1000,1,0,1:0:0:80:\r\n256,192,2000,1,0,1:0:0:80:\r\n256,192,3000,1,0,1:0:0:80:\r\n";
    let (root, path) = mapset(&scratch, objects, "0,500,4,1,0,100,1,0", &[("drum-hitclap3.wav", &[8192]), ("soft-hitclap4.wav", &[4096])]);
    let claps = || vec![(std_lane(SampleSet::Drum, Hitsound::Clap, 3), 80), (std_lane(SampleSet::Soft, Hitsound::Clap, 4), 80)];
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 1000.0, 80, claps());
    save_document(&d, scratch.path("backups")).unwrap();
    // The hitnormal is a blank, in the normal set the circle had.
    let blank = |name: &str| assert_eq!(std::fs::read(root.join(name)).unwrap(), STANDARD_SILENT_WAV, "{name}");
    assert_eq!(file_names(&root), ["drum-hitclap3.wav", "normal-hitnormal2.wav", "soft-hitclap2.wav", "soft-hitclap4.wav", "test.osu"]);
    blank("normal-hitnormal2.wav");
    assert_frames(&root.join("soft-hitclap2.wav"), &[0.375]);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,1000,1,8,1:2:2:80:\r\n"), "{text}");

    // A real soft-hitnormal2 beside the blank changes nothing: the same claps use the same files.
    sample(&root.join("soft-hitnormal2.wav"), &[100]);
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 2000.0, 80, claps());
    save_document(&d, scratch.path("backups")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,2000,1,8,1:2:2:80:\r\n"), "{text}");
    assert_eq!(file_names(&root), ["drum-hitclap3.wav", "normal-hitnormal2.wav", "soft-hitclap2.wav", "soft-hitclap4.wav", "soft-hitnormal2.wav", "test.osu"]);

    // With real hitnormals at index 2 in every set, osu! would play one of them, so the same claps
    // need another index.
    for set in ["normal", "drum"] {
        sample(&root.join(format!("{set}-hitnormal2.wav")), &[100]);
    }
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 3000.0, 80, claps());
    save_document(&d, scratch.path("backups")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,3000,1,8,1:2:5:80:\r\n"), "{text}");
    assert_eq!(
        file_names(&root),
        [
            "drum-hitclap3.wav",
            "drum-hitnormal2.wav",
            "normal-hitnormal2.wav",
            "normal-hitnormal5.wav",
            "soft-hitclap2.wav",
            "soft-hitclap4.wav",
            "soft-hitclap5.wav",
            "soft-hitnormal2.wav",
            "test.osu"
        ]
    );
    blank("normal-hitnormal5.wav");
}

fn sample_at(path: &std::path::Path, rate: u32, data: &[i16]) -> Vec<u8> {
    let size = (data.len() * 2) as u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(size.to_le_bytes());
    wav.extend(data.iter().flat_map(|value| value.to_le_bytes()));
    std::fs::write(path, &wav).unwrap();
    wav
}

#[test]
fn a_merged_file_that_would_clip_raises_the_object_volume_instead() {
    let scratch = Scratch::new("application-save-role-headroom");
    let (root, path) = mapset(
        &scratch,
        "256,192,1000,1,0,1:0:2:50:\r\n",
        "0,500,4,1,0,100,1,0",
        &[("normal-hitnormal2.wav", &[8192]), ("soft-hitclap3.wav", &[24576]), ("drum-hitclap4.wav", &[24576])],
    );
    let mut d = Document::read(&path).unwrap();
    // Two claps at 0.75 and 50% each: 0.75 in the editor, 1.5 in one file at 50%.
    set_hits(
        &mut d,
        1000.0,
        50,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 2), 50),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 3), 50),
            (std_lane(SampleSet::Drum, Hitsound::Clap, 4), 50),
        ],
    );
    save_document(&d, scratch.path("backups")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    // Owner Q3 (2026-12-10): both files are turned down by s = 0.96605 / 1.5 so the clap file
    // stays under -0.3 dBTP, and the volume rises to round(50 / s) = 78.
    assert!(text.contains("256,192,1000,1,8,1:2:5:78:\r\n"), "{text}");
    let s = dawsu_export::rc_master::WAV_CEILING / 1.5;
    assert_frames(&root.join("soft-hitclap5.wav"), &[1.5 * s]);
    assert_frames(&root.join("normal-hitnormal5.wav"), &[0.25 * s]);
}

#[test]
fn a_merge_that_would_clip_even_at_full_volume_is_turned_down_in_its_file() {
    let scratch = Scratch::new("application-save-role-clip");
    let (root, path) = mapset(
        &scratch,
        "256,192,1000,1,0,1:0:2:80:\r\n",
        "0,500,4,1,0,100,1,0",
        &[("normal-hitnormal2.wav", &[8192]), ("soft-hitclap3.wav", &[24576]), ("drum-hitclap4.wav", &[24576])],
    );
    let mut d = Document::read(&path).unwrap();
    set_hits(
        &mut d,
        1000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 2), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 3), 80),
            (std_lane(SampleSet::Drum, Hitsound::Clap, 4), 80),
        ],
    );
    save_document(&d, scratch.path("backups")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,1000,1,8,1:2:5:100:\r\n"), "{text}");
    // 1.2 would be needed at 100%, which clips: the file is turned down under -0.3 dBTP instead,
    // and the hit plays 100 x s / 80 of its drawn loudness.
    let s = dawsu_export::rc_master::WAV_CEILING / 1.5;
    assert_frames(&root.join("soft-hitclap5.wav"), &[1.5 * s]);
    assert_frames(&root.join("normal-hitnormal5.wav"), &[0.25 * s]);
}

#[test]
fn a_role_file_with_one_sound_at_full_gain_is_its_source_unchanged() {
    let scratch = Scratch::new("application-save-role-copy");
    let (root, path) =
        mapset(&scratch, "256,192,1000,1,0,1:0:2:80:\r\n", "0,500,4,1,0,100,1,0", &[("soft-hitclap3.wav", &[4096]), ("drum-hitclap4.wav", &[4096])]);
    let source = sample_at(&root.join("normal-hitnormal2.wav"), 44_100, &[8192, -8192, 4096]);
    let mut d = Document::read(&path).unwrap();
    set_hits(
        &mut d,
        1000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 2), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 3), 80),
            (std_lane(SampleSet::Drum, Hitsound::Clap, 4), 80),
        ],
    );
    save_document(&d, scratch.path("backups")).unwrap();
    assert_eq!(std::fs::read(root.join("normal-hitnormal5.wav")).unwrap(), source);
    assert_eq!(dawsu_audio::decode(&root.join("soft-hitclap5.wav")).unwrap().sample_rate, 48000);
}

#[test]
fn a_moment_whose_hitnormal_was_a_sample_file_keeps_the_timing_line_s_set() {
    let scratch = Scratch::new("application-save-role-file-normal");
    let (root, path) = mapset(
        &scratch,
        "256,192,1000,1,0,0:0:0:80:kick.wav\r\n",
        "0,500,4,2,0,100,1,0",
        &[("kick.wav", &[100]), ("drum-hitclap3.wav", &[4096]), ("soft-hitclap4.wav", &[4096])],
    );
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 1000.0, 80, vec![(std_lane(SampleSet::Drum, Hitsound::Clap, 3), 80), (std_lane(SampleSet::Soft, Hitsound::Clap, 4), 80)]);
    save_document(&d, scratch.path("backups")).unwrap();
    // The edited circle spells out the timing line's Soft bank. Its hitnormal there is a blank.
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("256,192,1000,1,8,2:0:2:80:\r\n"), "{text}");
    let reopened = Document::read(&path).unwrap();
    assert!(reopened.composer.hitsounds().moment(moment_at(&reopened, 1000.0)).has_hit(&std_lane(SampleSet::Soft, Hitsound::Normal, 2)));
    assert_eq!(std::fs::read(root.join("soft-hitnormal2.wav")).unwrap(), STANDARD_SILENT_WAV);
}

#[test]
fn an_old_fused_mix_is_kept_as_it_is_when_saving_again() {
    let scratch = Scratch::new("application-save-old-mix");
    let old = "256,192,1000,1,0,1:0:2:100:dawsu-mix-0123-1.wav";
    let (root, path) = mapset(&scratch, &format!("{old}\r\n256,192,2000,1,0,1:0:0:80:\r\n"), "0,500,4,1,0,100,1,0", &[("dawsu-mix-0123-1.wav", &[8192])]);
    let mut d = Document::read(&path).unwrap();
    d.composer.add(2000.0, clap(), 80, 5.0);
    save_document(&d, scratch.path("backups")).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("{old}\r\n256,192,2000,1,8,1:0:0:80:\r\n")), "{text}");
    assert_eq!(file_names(&root), ["dawsu-mix-0123-1.wav", "test.osu"]);
    let reopened = Document::read(&path).unwrap();
    assert_eq!(sorted_hits(&reopened, 1000.0), [SampleIdentity::File("dawsu-mix-0123-1.wav".into())]);
    resave_unchanged(&path, scratch.path("backups"));
}

#[test]
/// Without an editor project nothing can keep the left-out moment, so Save stops and names it.
fn without_a_project_a_slider_sound_on_a_hit_stops_save() {
    let scratch = Scratch::new("application-save-role-slider-sound");
    let (root, path) =
        mapset(&scratch, "256,192,1000,1,0,1:0:2:80:\r\n", "0,500,4,1,0,100,1,0", &[("normal-hitnormal2.wav", &[8192]), ("soft-sliderslide3.wav", &[4096])]);
    let before = std::fs::read(&path).unwrap();
    let mut d = Document::read(&path).unwrap();
    let slide = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(dawsu_foundation::SliderSound::Slide), index: CustomIndex::new(3) };
    set_hits(&mut d, 1000.0, 80, vec![(std_lane(SampleSet::Normal, Hitsound::Normal, 2), 80), (slide, 80)]);
    let error = save_document(&d, scratch.path("backups")).err().unwrap();
    assert!(error.contains("slider sound"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(file_names(&root), ["normal-hitnormal2.wav", "soft-sliderslide3.wav", "test.osu"]);
}

#[test]
fn the_map_chip_reads_the_title_and_version_from_the_osu_metadata() {
    let scratch = Scratch::new("application-metadata");
    let path = scratch.path("Artist - Song (Me) [Other name].osu");
    std::fs::write(&path, MAP).unwrap();
    let d = Document::read(&path).unwrap();
    assert_eq!(d.map_title(), "Test");
    assert_eq!(d.version(), "Hard");

    let bare = scratch.path("bare.osu");
    std::fs::write(&bare, b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n").unwrap();
    let d = Document::read(&bare).unwrap();
    assert_eq!(d.map_title(), "");
    assert_eq!(d.version(), "");
}

#[test]
fn hitsounding_with_only_default_sounds_on_low_volume_and_index1_map_saves_zero_wav_files() {
    let scratch = Scratch::new("application-save-defaults-no-wav");
    // Real beatmap scenario: sampleIndex=1 on timing points, volumes 60% and 80%, zero custom WAVs.
    let (root, path) = mapset(&scratch, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n", "0,500,4,1,1,60,1,0\r\n2000,-100,4,1,1,80,0,0", &[]);
    let mut d = Document::read(&path).unwrap();
    let soft_clap = std_lane(SampleSet::Soft, Hitsound::Clap, 0);
    let drum_whistle = std_lane(SampleSet::Drum, Hitsound::Whistle, 0);
    let soft_clap_row = d.composer.lanes.iter().position(|lane| *lane == soft_clap).expect("soft clap lane");
    let drum_whistle_row = d.composer.lanes.iter().position(|lane| *lane == drum_whistle).expect("drum whistle lane");

    assert_eq!(d.composer.paint_hits_on_lane(soft_clap_row, 1000.0, 1000.0), 1);
    assert!(d.composer.toggle_step_hit(drum_whistle_row, 2000.0));

    let report = save_document(&d, scratch.path("backups")).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(file_names(&root), ["test.osu"], "default hitsounds only must never export WAV copies");

    let text = std::fs::read_to_string(&path).unwrap();
    let reopened = Document::read(&path).unwrap();
    let m0 = &reopened.composer.hitsounds().moments()[0];
    let m1 = &reopened.composer.hitsounds().moments()[1];
    assert_eq!(m0.volume(), 60, "circle 1 keeps native 60% volume:\n{text}");
    assert_eq!(m1.volume(), 80, "circle 2 keeps native 80% volume:\n{text}");
    assert!(m0.hits().any(|h| matches!(h, SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), .. })));
    assert!(m1.hits().any(|h| matches!(h, SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Whistle), .. })));
}

#[test]
fn save_never_writes_unmodified_default_sound_copies_on_role_mix() {
    let scratch = Scratch::new("application-save-no-default-copies");
    // 1000 ms has custom normal-hitnormal3.wav + default soft-hitclap (IndexesDiffer);
    // 2000 ms has default normal-hitnormal + default soft-hitclap + default drum-hitwhistle (AdditionsDiffer).
    let (root, path) =
        mapset(&scratch, "256,192,1000,1,0,1:0:3:80:\r\n256,192,2000,1,0,1:0:0:80:\r\n", "0,500,4,1,0,80,1,0", &[("normal-hitnormal3.wav", &[8192])]);
    let mut d = Document::read(&path).unwrap();
    set_hits(&mut d, 1000.0, 80, vec![(std_lane(SampleSet::Normal, Hitsound::Normal, 3), 80), (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80)]);
    set_hits(
        &mut d,
        2000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 80),
        ],
    );
    let report = save_document(&d, scratch.path("backups")).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let after = file_names(&root);
    // 1000 ms reuses existing normal-hitnormal3.wav (skin soft-hitclap omitted);
    // 2000 ms skips same-slot normal-hitnormal + soft-hitclap and writes only the 1 necessary cross-set file.
    assert_eq!(after, ["normal-hitnormal3.wav", "soft-hitwhistle2.wav", "test.osu"], "unexpected files exported: {after:?}");
    let written_bytes = std::fs::read(root.join("soft-hitwhistle2.wav")).unwrap();
    assert!(!written_bytes.is_empty(), "cross-set drum-hitwhistle must be written to soft-hitwhistle2.wav");
}

#[test]
fn restore_project_hits_preserves_inherit_moment_volume_so_default_hits_save_zero_wav_files() {
    use dawsu_application::Application;
    use std::time::{Duration, Instant};

    let scratch = Scratch::new("application-reopen-project-inherit-vol");
    let (root, path) = mapset(&scratch, "256,192,1000,1,0,0:0:0:0:\r\n", "0,500,4,1,1,70,1,0", &[]);

    let wait_app = |app: &mut Application| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.is_busy() {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.error().is_none(), "{:?}", app.error());
    };

    let soft_clap = std_lane(SampleSet::Soft, Hitsound::Clap, 0);

    // Save a project containing an unanchored/loose hit at 3000 ms (forces restore_project_hits on reopen).
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(path.clone());
    wait_app(&mut app);
    assert!(app.document().unwrap().composer.inherit_moment_volume);
    let soft_clap_row = app.document().unwrap().composer.lanes.iter().position(|lane| *lane == soft_clap).expect("soft clap lane");
    app.toggle_step_hit(soft_clap_row, 3000.0);
    app.save();
    wait_app(&mut app);
    if app.save_problem_review() {
        app.answer_save_review(true);
        wait_app(&mut app);
    }

    // Reopen through a fresh Application so restore_project_hits runs.
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    reopened.request_open(path);
    wait_app(&mut reopened);
    assert!(reopened.document().unwrap().composer.inherit_moment_volume, "restore_project_hits must preserve inherit_moment_volume");

    // Toggle a default Soft Clap onto the existing 70% circle at 1000 ms -> inherits 70% and saves zero WAVs.
    let reopened_row = reopened.document().unwrap().composer.lanes.iter().position(|lane| *lane == soft_clap).expect("soft clap lane");
    reopened.toggle_step_hit(reopened_row, 1000.0);
    let hitsounds = reopened.document().unwrap().composer.hitsounds();
    let moment_1000 = hitsounds.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() <= 1.0).unwrap();
    assert_eq!(moment_1000.hit_volume(&soft_clap), 70);
    assert!(!moment_1000.has_hit_volume_overrides());
    reopened.save();
    wait_app(&mut reopened);
    if reopened.save_problem_review() {
        reopened.answer_save_review(true);
        wait_app(&mut reopened);
    }
    assert_eq!(file_names(&root), ["test.osu"], "unexpected WAV exported after project reopen: {:?}", file_names(&root));
}

#[test]
fn issue_262_six_circle_cross_set_save_skips_same_slot_skin_and_packs_into_two_indexes() {
    let scratch = Scratch::new("application-save-issue-262-six-circles");
    let objects = [
        "256,192,1000,1,0,1:0:0:80:",
        "256,192,2000,1,0,1:0:0:80:",
        "256,192,3000,1,0,1:0:0:80:",
        "256,192,4000,1,0,1:0:0:80:",
        "256,192,5000,1,0,1:0:0:80:",
        "256,192,6000,1,0,1:0:0:80:",
    ]
    .join("\r\n")
        + "\r\n";
    let (root, path) = mapset(&scratch, &objects, "0,500,4,1,0,80,1,0", &[]);
    let mut d = Document::read(&path).unwrap();
    // 6 circles using only default skin sounds from mixed sample sets at uniform 80% volume.
    // Circle 1: normal-hitnormal + soft-hitclap + drum-hitwhistle -> slot soft: writes soft-hitwhistle2.wav (drum-whistle)
    set_hits(
        &mut d,
        1000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 80),
        ],
    );
    // Circle 2: normal-hitnormal + soft-hitfinish + drum-hitclap -> slot soft: needs soft-hitfinish skin; writes soft-hitclap -> conflicts with C1's skin soft-hitclap, so packs onto index 3 (soft-hitclap3.wav)
    set_hits(
        &mut d,
        2000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Finish, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Clap, 0), 80),
        ],
    );
    // Circle 3: normal-hitnormal + soft-hitclap + drum-hitfinish -> slot soft: shares index 2! writes soft-hitfinish2.wav
    set_hits(
        &mut d,
        3000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Finish, 0), 80),
        ],
    );
    // Circle 4: normal-hitnormal + drum-hitclap + drum-hitfinish + soft-hitwhistle -> slot drum: shares index 2! writes drum-hitwhistle2.wav
    set_hits(
        &mut d,
        4000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Finish, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Whistle, 0), 80),
        ],
    );
    // Circle 5: normal-hitnormal + drum-hitwhistle + drum-hitclap + soft-hitfinish -> slot drum: shares index 3! (conflicts with C4's skin drum-hitfinish on index 2) writes drum-hitfinish3.wav
    set_hits(
        &mut d,
        5000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Finish, 0), 80),
        ],
    );
    // Circle 6: normal-hitnormal + normal-hitwhistle + normal-hitfinish + soft-hitclap -> slot normal: shares index 2! writes normal-hitclap2.wav
    set_hits(
        &mut d,
        6000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Normal, Hitsound::Whistle, 0), 80),
            (std_lane(SampleSet::Normal, Hitsound::Finish, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
        ],
    );

    let report = save_document(&d, scratch.path("backups")).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let after = file_names(&root);
    assert_eq!(
        after,
        ["drum-hitfinish3.wav", "drum-hitwhistle2.wav", "normal-hitclap2.wav", "soft-hitclap3.wav", "soft-hitfinish2.wav", "soft-hitwhistle2.wav", "test.osu",],
        "expected only cross-set files packed across indexes 2-3 with zero same-slot skin copies: {after:?}"
    );
    // Reopen verifies omitted same-slot lanes resolve to LaneSource::Skin and written cross-set lanes to File.
    let reopened = Document::read(&path).unwrap();
    let hs = reopened.composer.hitsounds();
    assert!(matches!(hs.lane(&std_lane(SampleSet::Soft, Hitsound::Clap, 2)).unwrap().source, dawsu_hitsounding::LaneSource::Skin));
    assert!(matches!(hs.lane(&std_lane(SampleSet::Soft, Hitsound::Whistle, 2)).unwrap().source, dawsu_hitsounding::LaneSource::File(_)));
    assert!(matches!(hs.lane(&std_lane(SampleSet::Normal, Hitsound::Normal, 2)).unwrap().source, dawsu_hitsounding::LaneSource::Skin));
    assert!(!dawsu_audio::decode(&root.join("soft-hitwhistle2.wav")).unwrap().samples.is_empty());
    assert!(!dawsu_audio::decode(&root.join("drum-hitwhistle2.wav")).unwrap().samples.is_empty());
    assert_ne!(
        std::fs::read(root.join("soft-hitwhistle2.wav")).unwrap(),
        std::fs::read(root.join("drum-hitwhistle2.wav")).unwrap(),
        "cross-set files must preserve distinct authored default sounds"
    );

    // Cross-diff integrity check passes cleanly on packed shared indexes with omitted skin slots.
    let listing: Vec<String> = after.iter().filter(|n| !n.ends_with(".osu")).cloned().collect();
    let saved_file = dawsu_osu_format::OsuFile::read(std::fs::read(&path).unwrap()).file;
    let integrity = dawsu_hitsounding::integrity::check(hs, &saved_file, &saved_file, &listing, &dawsu_hitsounding::copy::CopyOptions::default(), &|| false);
    assert!(matches!(integrity, dawsu_hitsounding::integrity::IntegrityOutcome::Report(ref r) if r.is_clean()), "integrity check failed: {integrity:?}");
    resave_unchanged(&path, scratch.path("backups"));
}

#[test]
fn save_packing_respects_three_moment_skin_slot_sequence() {
    let scratch = Scratch::new("application-save-three-moment-skin-slots");
    let objects = "256,192,1000,1,0,1:0:0:80:\r\n256,192,2000,1,0,1:0:0:80:\r\n256,192,3000,1,0,1:0:0:80:\r\n";
    let (root, path) = mapset(&scratch, objects, "0,500,4,1,0,80,1,0", &[]);
    let mut d = Document::read(&path).unwrap();
    // M1: normal-hitnormal + soft-hitclap (skin) + drum-hitwhistle (written as soft-hitwhistle2.wav)
    set_hits(
        &mut d,
        1000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 80),
        ],
    );
    // M2: normal-hitnormal + soft-hitclap (skin) + drum-hitfinish (written as soft-hitfinish2.wav on index 2)
    set_hits(
        &mut d,
        2000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Finish, 0), 80),
        ],
    );
    // M3: normal-hitnormal + soft-hitfinish (skin!) + drum-hitwhistle -> must NOT share index 2 -> index 3
    set_hits(
        &mut d,
        3000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Finish, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 80),
        ],
    );
    let report = save_document(&d, scratch.path("backups")).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(file_names(&root), ["soft-hitfinish2.wav", "soft-hitwhistle2.wav", "soft-hitwhistle3.wav", "test.osu"]);
    resave_unchanged(&path, scratch.path("backups"));
}

#[test]
fn save_packing_keeps_fresh_custom_hitnormal_separate_from_skin_hitnormal() {
    let scratch = Scratch::new("application-save-custom-vs-skin-hitnormal");
    let objects = "256,192,1000,1,0,1:0:0:80:\r\n256,192,2000,1,0,1:0:0:80:\r\n";
    let (root, path) = mapset(&scratch, objects, "0,500,4,1,0,80,1,0", &[("kick.wav", &[4096, 8192])]);
    let mut d = Document::read(&path).unwrap();
    // M1 writes a fresh custom hitnormal (kick.wav + normal-hitnormal mixed) + skin soft-hitclap -> index 2.
    set_hits(
        &mut d,
        1000.0,
        80,
        vec![
            (SampleIdentity::File("kick.wav".into()), 80),
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
        ],
    );
    // M2 needs skin normal-hitnormal + skin soft-hitclap + drum-hitwhistle -> cannot share index 2 -> index 3.
    set_hits(
        &mut d,
        2000.0,
        80,
        vec![
            (std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80),
            (std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80),
            (std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 80),
        ],
    );
    let report = save_document(&d, scratch.path("backups")).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(file_names(&root), ["kick.wav", "normal-hitnormal2.wav", "soft-hitwhistle3.wav", "test.osu"]);
    resave_unchanged(&path, scratch.path("backups"));
}

#[test]
fn save_no_hitnormal_pure_skin_addition_on_index_one_map_writes_zero_wavs() {
    for hs_mode in [false, true] {
        let scratch = Scratch::new(if hs_mode { "application-save-no-hitnormal-greenlines" } else { "application-save-no-hitnormal-objects" });
        let (root, path) = mapset(&scratch, "256,192,1000,1,0,1:0:0:80:\r\n", "0,500,4,1,1,80,1,0", &[]);
        let mut d = Document::read(&path).unwrap();
        d.hs_mode = hs_mode;
        // Remove hitnormal, keep only skin soft-hitclap on a sampleIndex=1 timing point.
        set_hits(&mut d, 1000.0, 80, vec![(std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80)]);
        let report = save_document(&d, scratch.path("backups")).unwrap();
        assert!(report.problems.is_empty(), "hs_mode={hs_mode} problems: {:?}", report.problems);
        assert_eq!(file_names(&root), ["test.osu"], "hs_mode={hs_mode} wrote unexpected WAVs");
        assert_eq!(report.added_greenlines, 0, "hs_mode={hs_mode} added spurious green lines");
        let saved_text = std::fs::read_to_string(&path).unwrap();
        assert!(saved_text.contains(":2:80:"), "hs_mode={hs_mode} expected empty-files custom index 2 in:\n{saved_text}");
    }
}
