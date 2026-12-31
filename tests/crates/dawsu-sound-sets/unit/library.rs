use super::*;
use dawsu_hitsounding::sound_sets::{Kept, SetLane, SetMember, SetSource, write_dawsuset};
use dawsu_test_support::Scratch;

pub(crate) const SET_ID: &str = "9e7b1d18-3186-4778-9a6a-b6baef95cbe7";

pub(crate) fn wav(frame: i16) -> Vec<u8> {
    dawsu_test_support::wav16(48_000, 1, &[frame])
}

pub(crate) fn set_text(name: &str, frames: &[(&str, i16)]) -> String {
    let members = frames
        .iter()
        .enumerate()
        .map(|(i, (lane, frame))| SetMember {
            id: format!("aaaaaaaa-0000-4000-8000-{i:012}"),
            original_key: format!("BeatmapFile|{lane}"),
            lane: SetLane { source: SetSource::File, name: lane.to_string(), missing: false, kept: Kept::default() },
            slot: lane.trim_end_matches(".wav").to_string(),
            volume: 60,
            audio: wav(*frame),
            kept: Kept::default(),
        })
        .collect();
    write_dawsuset(&SoundSet { id: SET_ID.into(), name: name.into(), members, library_id: None, kept: Kept::default() }).unwrap()
}

#[test]
fn a_library_set_file_is_read_again_only_when_its_time_or_size_changes() {
    let scratch = Scratch::new("library-cache");
    let path = scratch.path("cached.dawsuset");
    let text = set_text("Kick", &[("drum-hitnormal.wav", 1)]);
    std::fs::write(&path, &text).unwrap();
    let metadata = std::fs::metadata(&path).unwrap();
    assert_eq!(library_id(&path, &metadata).as_deref(), Some(SET_ID));
    // Same size and time, other bytes: the cached id is used, the file is not read again.
    std::fs::write(&path, "x".repeat(text.len())).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(metadata.modified().unwrap()).unwrap();
    assert_eq!(library_id(&path, &std::fs::metadata(&path).unwrap()).as_deref(), Some(SET_ID));
    std::fs::write(&path, "x").unwrap();
    assert_eq!(library_id(&path, &std::fs::metadata(&path).unwrap()), None, "a changed size reads it again");
}

#[test]
fn a_library_file_name_is_the_old_apps_label_and_id() {
    let id = "1c0ffee0-0000-4000-8000-000000000001";
    for (name, file) in [("CON", "CON-"), ("com1", "com1-"), ("COM\u{b9}", "COM\u{b9}-"), ("Kick.", "Kick.-"), ("Kick  ", "Kick  -"), ("a/b:c*d?", "a_b_c_d_-")]
    {
        assert_eq!(set_file_name(name, id), format!("{file}{id}.dawsuset"), "{name}");
    }
    let long_a = format!("{}a", "x".repeat(80));
    let long_b = format!("{}b", "x".repeat(80));
    let other = "1c0ffee0-0000-4000-8000-000000000002";
    assert_eq!(set_file_name(&long_a, id), format!("{}-{id}.dawsuset", "x".repeat(80)), "cut to 80 characters");
    assert_ne!(set_file_name(&long_a, id), set_file_name(&long_b, other), "two sets sharing the first 80 characters get their own files");
}

#[test]
fn a_file_with_no_modified_time_has_a_stamp_so_it_is_not_read_again_and_again() {
    let error = || Err(std::io::Error::other("no time"));
    assert!(stamp_of(error(), 10).is_some(), "a stamp the index can match");
    assert_eq!(stamp_of(error(), 10), stamp_of(error(), 10));
    assert_ne!(stamp_of(error(), 10), stamp_of(Ok(std::time::UNIX_EPOCH), 10));
}

#[test]
fn compute_update_prompts_skips_snapshot_load_while_scanning_or_up_to_date() {
    let scratch = Scratch::new("prompt-lazy-load");
    let library = scratch.path("lib");
    let folder = library.join(LIBRARY_FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    let text = set_text("Kick", &[("drum-hitnormal.wav", 100)]);
    let set_path = folder.join("Kick.dawsuset");
    std::fs::write(&set_path, &text).unwrap();
    let current_digest = sha256_hex(text.as_bytes());

    let osu = dawsu_osu_format::OsuFile::read(
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n".to_vec(),
    )
    .file;
    let dawsu_hitsounding::Decompiled::Done(mut hits) = dawsu_hitsounding::decompile(&osu, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile");
    };
    let lane = dawsu_foundation::SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Drum,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
        index: dawsu_foundation::CustomIndex::new(2),
    };
    hits.place_sound_set(dawsu_hitsounding::MomentId(0), SET_ID, "old-digest", 100, &[("m1".into(), lane.clone(), 60)]);

    // First call before background index finishes: returns StillReading without calling load_entries.
    let mut calls = 0usize;
    let check = compute_update_prompts(Some(&library), &hits, None, || {
        calls += 1;
        Vec::new()
    });
    assert_eq!(check, PromptCheck::StillReading);
    assert_eq!(calls, 0, "must not read snapshot record while library scan is in flight");

    // Index the file directly so the check completes.
    index_written(&set_path, text.as_bytes());
    let mut accepted = BTreeMap::new();
    accepted.insert(SET_ID.to_string(), current_digest.clone());
    let check = compute_update_prompts(Some(&library), &hits, Some(&accepted), || {
        calls += 1;
        Vec::new()
    });
    assert_eq!(check, PromptCheck::Ready(Vec::new()));
    assert_eq!(calls, 0, "must not read snapshot record when newer digest was already accepted");

    // Without acceptance, load_entries runs exactly once and yields one prompt.
    let check = compute_update_prompts(Some(&library), &hits, None, || {
        calls += 1;
        Vec::new()
    });
    assert_eq!(calls, 1);
    let PromptCheck::Ready(prompts) = check else { panic!("expected Ready") };
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].set_id, SET_ID);
    assert_eq!(prompts[0].digest, current_digest);
}
