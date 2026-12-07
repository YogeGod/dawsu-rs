//! Sound sets and their snapshot in a mapset (hitsound domain design doc Responsibilities 15 and
//! 16, invariant 11; the last-four-parts plan, part D). Old cases are from the old app's
//! `SoundSetTests.cs` at c81774e.

use dawsu_hitsounding::sound_sets::*;
use std::collections::BTreeSet;

const ID: &str = "9e7b1d18-3186-4778-9a6a-b6baef95cbe7";

fn member(n: u32, source: SetSource, name: &str, slot: &str, volume: i32, audio: &[u8]) -> SetMember {
    SetMember {
        id: format!("aaaaaaaa-0000-4000-8000-{n:012}"),
        original_key: format!("BeatmapFile|{name}"),
        lane: SetLane { source, name: name.into(), missing: false, kept: Kept::default() },
        slot: slot.into(),
        volume,
        audio: audio.to_vec(),
        kept: Kept::default(),
    }
}

fn set(members: Vec<SetMember>) -> SoundSet {
    SoundSet { id: ID.into(), name: "Cymbal stack".into(), members, library_id: None, kept: Kept::default() }
}

fn snapshot(s: &SoundSet, folder: &[&str], used: &[u32], previous: Option<&SoundSet>, existing: &dyn Fn(&str) -> Option<Vec<u8>>) -> Snapshot {
    let folder: Vec<String> = folder.iter().map(|f| f.to_string()).collect();
    plan_snapshot(s, &folder, &used.iter().copied().collect::<BTreeSet<u32>>(), previous, existing).unwrap()
}

#[test]
fn a_sound_set_file_round_trips_and_writing_refuses_what_reading_would() {
    let s = set(vec![
        member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 20, b"kick"),
        member(2, SetSource::Skin, "soft-hitfinish", "soft-hitfinish", 100, b"crash"),
    ]);
    let text = write_dawsuset(&s).unwrap();
    assert!(text.contains("\"Source\": 1") && text.contains("\"Audio\": \"Y3Jhc2g=\""));
    assert_eq!(read_dawsuset(&text).unwrap(), s);
    for bad in [
        set(vec![]),
        set(vec![member(1, SetSource::File, "drum-hitnormal.wav", "soft-hitnormal", 20, b"k")]),
        set(vec![member(1, SetSource::File, "kick.wav", "drum-hitnormal", 20, b"k")]),
        set(vec![member(1, SetSource::File, "kick.wav", "normal-hitnormal", 101, b"k")]),
        set(vec![member(1, SetSource::File, "kick.wav", "normal-hitnormal", 20, b"")]),
        set(vec![member(1, SetSource::File, "../kick.wav", "normal-hitnormal", 20, b"k")]),
        set(vec![member(1, SetSource::Storyboard, "kick.wav", "normal-hitnormal", 20, b"k")]),
        set(vec![member(1, SetSource::File, "soft-sliderslide.wav", "soft-hitnormal", 20, b"k")]),
        set(vec![member(1, SetSource::File, "a.wav", "normal-hitnormal", 20, b"k"), member(1, SetSource::File, "b.wav", "normal-hitnormal", 20, b"k")]),
    ] {
        assert!(write_dawsuset(&bad).is_err(), "{bad:?}");
    }
    let mut missing = set(vec![member(1, SetSource::File, "kick.wav", "normal-hitnormal", 20, b"k")]);
    missing.members[0].lane.missing = true;
    assert!(write_dawsuset(&missing).is_err(), "a missing lane");
    assert!(read_dawsuset("not json").is_err());
}

#[test]
fn placing_a_set_plays_each_member_at_its_volume_times_the_gain() {
    let s = set(vec![
        member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 25, b"k"),
        member(2, SetSource::Skin, "soft-hitclap", "soft-hitclap", 80, b"c"),
    ]);
    assert_eq!(placement_hits(&s, 100), [("BeatmapFile|drum-hitnormal.wav".to_string(), 25), ("Skin|soft-hitclap".to_string(), 80)]);
    assert_eq!(placement_hits(&s, 50).iter().map(|h| h.1).collect::<Vec<_>>(), [12, 40], "12.5 rounds half to even");
    assert_eq!(placement_hits(&s, 200).iter().map(|h| h.1).collect::<Vec<_>>(), [50, 100], "clamped to 100");
}

#[test]
fn a_snapshot_names_each_sample_by_its_role_at_the_lowest_free_index() {
    let s = set(vec![
        member(1, SetSource::File, "drum-hitnormal.OGG", "drum-hitnormal", 20, b"kick"),
        member(2, SetSource::Skin, "soft-hitclap", "soft-hitclap", 80, b"clap"),
    ]);
    // Index 2 is taken by a file (any extension) and 3 by a difficulty, so the first free is 4,
    // and every member shares it: one object plays one custom index.
    let snap = snapshot(&s, &["soft-hitclap2.ogg", "map.osu"], &[3], None, &|_| None);
    assert_eq!(snap.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["drum-hitnormal4.ogg", "soft-hitclap4.wav"]);
    assert_eq!(snap.files[0].1, b"kick");
    assert!(snap.set.members.iter().all(|m| m.lane.source == SetSource::File));
    assert_eq!(snap.set.members[1].lane.name, "soft-hitclap4.wav");
    assert_eq!(snap.set.members[1].original_key, "BeatmapFile|soft-hitclap", "the original key stays");
}

#[test]
fn invariant_11_a_set_placed_again_reuses_its_snapshot() {
    let s = set(vec![member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 20, b"kick")]);
    let first = snapshot(&s, &[], &[], None, &|_| None);
    let on_disk = |name: &str| (name == "drum-hitnormal2.wav").then(|| b"kick".to_vec());
    let again = snapshot(&first.set, &["drum-hitnormal2.wav"], &[], Some(&first.set), &on_disk);
    assert!(again.files.is_empty(), "no new file");
    assert_eq!(again.set, first.set);
    // Changed on disk: a new file, never the changed one.
    let changed = |name: &str| (name == "drum-hitnormal2.wav").then(|| b"other".to_vec());
    assert_eq!(
        snapshot(&first.set, &["drum-hitnormal2.wav"], &[], Some(&first.set), &changed).files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
        ["drum-hitnormal3.wav"]
    );
}

#[test]
fn a_repeated_role_takes_the_next_free_index_after_the_shared_one() {
    let s = set(vec![
        member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 20, b"kick"),
        member(2, SetSource::File, "drum-hitclap.wav", "drum-hitclap", 50, b"clap"),
        member(3, SetSource::File, "drum-hitclap2.wav", "drum-hitclap", 50, b"clap2"),
    ]);
    let snap = snapshot(&s, &["normal-hitnormal3.wav"], &[], None, &|_| None);
    assert_eq!(snap.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["drum-hitnormal2.wav", "drum-hitclap2.wav", "drum-hitclap4.wav"]);
}

#[test]
fn a_snapshot_is_reused_whole_or_copied_again_whole() {
    let s = set(vec![
        member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 20, b"kick"),
        member(2, SetSource::File, "drum-hitclap.wav", "drum-hitclap", 50, b"clap"),
    ]);
    let first = snapshot(&s, &[], &[], None, &|_| None);
    let folder = ["drum-hitnormal2.wav", "drum-hitclap2.wav"];
    // The library set, not the snapshot, is planned again: the record supplies the files.
    let both = |name: &str| match name {
        "drum-hitnormal2.wav" => Some(b"kick".to_vec()),
        "drum-hitclap2.wav" => Some(b"clap".to_vec()),
        _ => None,
    };
    let again = snapshot(&s, &folder, &[], Some(&first.set), &both);
    assert!(again.files.is_empty());
    assert_eq!(again.set, first.set);
    // One member's file changed: the whole set is copied again at one new index.
    let one = |name: &str| (name == "drum-hitnormal2.wav").then(|| b"kick".to_vec());
    let fresh = snapshot(&s, &folder, &[], Some(&first.set), &one);
    assert_eq!(fresh.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["drum-hitnormal3.wav", "drum-hitclap3.wav"]);
    // A member's audio changed in the library: copied again too.
    let mut edited = s.clone();
    edited.members[1].audio = b"clap!".to_vec();
    assert_eq!(snapshot(&edited, &folder, &[], Some(&first.set), &both).files.len(), 2);
}

#[test]
fn a_file_with_the_same_bytes_is_never_taken_as_the_snapshot() {
    let s = set(vec![member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 20, b"kick")]);
    let same = |_: &str| Some(b"kick".to_vec());
    let snap = snapshot(&s, &["drum-hitnormal2.wav"], &[], None, &same);
    assert_eq!(snap.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["drum-hitnormal3.wav"]);
}

#[test]
fn an_unsupported_extension_is_refused() {
    let s = set(vec![member(1, SetSource::File, "kick.flac", "normal-hitnormal", 20, b"k")]);
    assert!(plan_snapshot(&s, &[], &BTreeSet::new(), None, &|_| None).is_err());
}

/// The local corpus (Yoge's files, not committed): `DAWSU_DRUM_CORPUS` holds the old app's
/// `.dawsuset` files as `set-*.dawsuset`. Each reads and writes back as equal JSON, no key ignored.
#[test]
fn the_local_corpus_sound_set_files_round_trip() {
    let Ok(dir) = std::env::var("DAWSU_DRUM_CORPUS") else {
        eprintln!("skipped: DAWSU_DRUM_CORPUS is not set");
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "dawsuset")).collect();
    files.sort();
    assert_eq!(files.len(), 10, "the corpus's .dawsuset files");
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let s = read_dawsuset(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let written = write_dawsuset(&s).unwrap();
        let (a, b): (serde_json::Value, serde_json::Value) =
            (serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap(), serde_json::from_str(&written).unwrap());
        assert_eq!(a, b, "{}", path.display());
        assert_eq!(read_dawsuset(&written).unwrap(), s);
        eprintln!("{}: \"{}\", {} members", path.file_name().unwrap().to_string_lossy(), s.name, s.members.len());
    }
}

// ---------------------------------------------------------------- placements (the link, in Hitsounds)

fn map_hits() -> dawsu_hitsounding::Hitsounds {
    let text = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let file = dawsu_osu_format::OsuFile::read(text.to_vec()).file;
    match dawsu_hitsounding::decompile(&file, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("decompile"),
    }
}

fn lane(key: &str) -> dawsu_foundation::SampleIdentity {
    dawsu_hitsounding::rules::read_sample_file_name(key).unwrap()
}

#[test]
fn a_placement_records_which_hits_it_added_and_unlinking_keeps_the_hits() {
    use dawsu_hitsounding::MomentId;
    let mut h = map_hits();
    let moment = MomentId(0);
    let before: Vec<_> = h.moment(moment).hits().cloned().collect();
    assert_eq!(before.len(), 1, "the circle's hitnormal");
    let clap = lane("drum-hitclap2.wav");
    let hits = vec![("m1".to_string(), before[0].clone(), 40), ("m2".to_string(), clap.clone(), 55)];
    let id = h.place_sound_set(moment, ID, "digest", 100, &hits).expect("placed");
    let p = &h.placements()[0];
    assert_eq!((p.id, p.moment, p.set_id.as_str(), p.gain), (id, moment, ID, 100));
    assert_eq!(
        p.applied.iter().map(|a| (a.member_id.as_str(), a.added)).collect::<Vec<_>>(),
        [("m1", false), ("m2", true)],
        "a hit already on the moment is not added"
    );
    assert_eq!(h.moment(moment).hit_volume(&clap), 55);
    assert_eq!(h.moment(moment).hit_volume(&before[0]), 70, "the existing hit is untouched");
    assert!(h.place_sound_set(moment, ID, "digest", 100, &hits).is_none(), "one placement per set per moment");
    h.unlink_placement(id);
    assert!(h.placements().is_empty());
    assert!(h.moment(moment).has_hit(&clap), "unlinking keeps the hits");
}

// ---------------------------------------------------------------- capturing a selection

fn hit(source: SetSource, name: &str, original_key: &str, volume: i32, audio: &[u8]) -> CapturedHit {
    CapturedHit {
        lane: SetLane { source, name: name.into(), missing: false, kept: Kept::default() },
        original_key: original_key.into(),
        volume,
        audio: audio.to_vec(),
    }
}

#[test]
fn capturing_takes_each_hits_lane_role_volume_and_audio_like_the_old_app() {
    let mut n = 0;
    let mut ids = || {
        n += 1;
        format!("bbbbbbbb-0000-4000-8000-{n:012}")
    };
    let s = capture(
        &mut ids,
        "  Kick and clap ",
        vec![
            hit(SetSource::File, "drum-hitnormal2.wav", "BeatmapFile|drum-hitnormal2.wav", 50, b"kick"),
            hit(SetSource::Skin, "soft-hitwhistle", "Skin|soft-hitwhistle", 80, b"whistle"),
            hit(SetSource::File, "kick.ogg", "BeatmapFile|kick.ogg", 0, b"thud"),
        ],
    )
    .unwrap();
    assert_eq!(s.name, "Kick and clap", "the name is trimmed");
    assert_eq!(s.id, "bbbbbbbb-0000-4000-8000-000000000001");
    assert_eq!(s.library_id, None);
    assert_eq!(
        s.members.iter().map(|m| (m.slot.as_str(), m.volume, m.audio.as_slice(), m.original_key.as_str())).collect::<Vec<_>>(),
        [
            ("drum-hitnormal", 50, &b"kick"[..], "BeatmapFile|drum-hitnormal2.wav"),
            ("soft-hitwhistle", 80, &b"whistle"[..], "Skin|soft-hitwhistle"),
            ("normal-hitnormal", 0, &b"thud"[..], "BeatmapFile|kick.ogg"),
        ],
        "a file with no sample name plays as a normal hitnormal"
    );
    assert_eq!(
        s.members.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["bbbbbbbb-0000-4000-8000-000000000002", "bbbbbbbb-0000-4000-8000-000000000003", "bbbbbbbb-0000-4000-8000-000000000004"]
    );
    assert_eq!(read_dawsuset(&write_dawsuset(&s).unwrap()).unwrap(), s);
}

#[test]
fn capturing_refuses_slider_sounds_and_what_a_set_can_not_hold() {
    let mut ids = {
        let mut n = 0;
        move || {
            n += 1;
            format!("bbbbbbbb-0000-4000-8000-{n:012}")
        }
    };
    let slider = capture(&mut ids, "Slide", vec![hit(SetSource::File, "soft-sliderslide.wav", "BeatmapFile|soft-sliderslide.wav", 50, b"s")]).unwrap_err();
    assert!(slider.to_string().contains("hitnormal, whistle, finish or clap"), "{slider}");
    assert!(capture(&mut ids, "  ", vec![hit(SetSource::File, "drum-hitclap.wav", "BeatmapFile|drum-hitclap.wav", 50, b"c")]).is_err(), "a blank name");
    assert!(capture(&mut ids, "Empty", vec![]).is_err(), "no sounds");
    assert!(capture(&mut ids, "Silent", vec![hit(SetSource::File, "drum-hitclap.wav", "BeatmapFile|drum-hitclap.wav", 50, b"")]).is_err(), "no audio");
}

// ---------------------------------------------------------------- updating a linked placement (step 3)

fn placed() -> (dawsu_hitsounding::Hitsounds, u64, dawsu_hitsounding::MomentId) {
    let mut h = map_hits();
    let moment = dawsu_hitsounding::MomentId(0);
    let normal = h.moment(moment).hits().next().unwrap().clone();
    h.remove_hit(moment, &normal);
    let hits = vec![
        ("m1".to_string(), lane("drum-hitnormal2.wav"), 60),
        ("m2".to_string(), lane("drum-hitclap2.wav"), 60),
        ("m3".to_string(), lane("drum-hitfinish2.wav"), 60),
    ];
    let id = h.place_sound_set(moment, ID, "v1", 100, &hits).unwrap();
    (h, id, moment)
}

fn sounds(h: &dawsu_hitsounding::Hitsounds, moment: dawsu_hitsounding::MomentId) -> Vec<(String, i32)> {
    let mut sounds: Vec<_> = h.moment(moment).hits().map(|l| (format!("{l:?}"), h.moment(moment).hit_volume(l))).collect();
    sounds.sort();
    sounds
}

fn edits(h: &dawsu_hitsounding::Hitsounds) -> Vec<bool> {
    let p = &h.placements()[0];
    p.applied.iter().map(|a| h.is_member_edited(p, a)).collect()
}

#[test]
fn an_update_keeps_a_hand_edited_member_and_re_renders_the_rest() {
    let (mut h, id, moment) = placed();
    assert_eq!(edits(&h), [false, false, false]);
    // The mapper turns the clap down by hand and deletes the finish.
    h.set_hit_volume(moment, &lane("drum-hitclap2.wav"), 30);
    h.remove_hit(moment, &lane("drum-hitfinish2.wav"));
    assert_eq!(edits(&h), [false, true, true]);
    // The set changes volumes and moves to index 3 (new audio), and drops m3 and adds m4.
    let new = vec![
        ("m1".to_string(), lane("drum-hitnormal3.wav"), 80),
        ("m2".to_string(), lane("drum-hitclap3.wav"), 80),
        ("m4".to_string(), lane("drum-hitwhistle3.wav"), 50),
    ];
    h.update_placement(id, "v2", 100, &new);
    let mut want = vec![
        (format!("{:?}", lane("drum-hitnormal3.wav")), 80),
        (format!("{:?}", lane("drum-hitclap2.wav")), 30),
        (format!("{:?}", lane("drum-hitwhistle3.wav")), 50),
    ];
    want.sort();
    assert_eq!(sounds(&h, moment), want, "the edited clap stays on its old file at its own volume; the deleted finish stays deleted");
    let p = &h.placements()[0];
    assert_eq!((p.set_digest.as_str(), p.accepted_digest.as_deref()), ("v2", None));
    assert_eq!(
        p.applied.iter().map(|a| (a.member_id.as_str(), format!("{:?}", a.lane), a.volume)).collect::<Vec<_>>(),
        [
            ("m1", format!("{:?}", lane("drum-hitnormal3.wav")), 80),
            ("m2", format!("{:?}", lane("drum-hitclap2.wav")), 60),
            ("m4", format!("{:?}", lane("drum-hitwhistle3.wav")), 50),
        ],
        "the edited member's record still names its real hit"
    );
    assert_eq!(edits(&h), [false, true, false]);
    // Reset puts the clap back to what was placed.
    h.reset_placement(id);
    assert_eq!(edits(&h), [false, false, false]);
    assert_eq!(h.moment(moment).hit_volume(&lane("drum-hitclap2.wav")), 60);
}

#[test]
fn a_volume_edit_that_flattens_member_gains_marks_them_edited_and_a_gain_change_keeps_edits() {
    let (mut h, id, moment) = placed();
    h.set_hit_volume(moment, &lane("drum-hitclap2.wav"), 30);
    h.set_volume(moment, 45);
    assert_eq!(edits(&h), [true, true, true], "the moment's volume replaced every member's");
    h.reset_placement(id);
    assert_eq!(edits(&h), [false, false, false]);
    h.set_hit_volume(moment, &lane("drum-hitclap2.wav"), 30);
    let half = vec![
        ("m1".to_string(), lane("drum-hitnormal2.wav"), 30),
        ("m2".to_string(), lane("drum-hitclap2.wav"), 30),
        ("m3".to_string(), lane("drum-hitfinish2.wav"), 30),
    ];
    h.update_placement(id, "v1", 50, &half);
    assert_eq!(h.placements()[0].gain, 50);
    assert_eq!(h.moment(moment).hit_volume(&lane("drum-hitnormal2.wav")), 30);
    // The clap's hand edit happens to equal the new value: it plays as placed now.
    assert_eq!(edits(&h), [false, false, false]);
}

#[test]
fn unlinking_keeps_every_hit_and_an_unknown_placement_changes_nothing() {
    let (mut h, id, moment) = placed();
    let before = sounds(&h, moment);
    let untouched = h.clone();
    h.update_placement(id + 1, "v2", 100, &[]);
    h.reset_placement(id + 1);
    assert_eq!(h, untouched, "a placement that isn't there changes nothing");
    h.unlink_placement(id);
    assert!(h.placements().is_empty());
    assert_eq!(sounds(&h, moment), before);
}

#[test]
fn a_sounding_member_never_plays_below_5_percent_and_a_silent_one_stays_silent() {
    let s = set(vec![
        member(1, SetSource::File, "drum-hitnormal.wav", "drum-hitnormal", 6, b"k"),
        member(2, SetSource::File, "drum-hitclap.wav", "drum-hitclap", 0, b"c"),
    ]);
    assert_eq!(placement_hits(&s, 5).iter().map(|h| h.1).collect::<Vec<_>>(), [5, 0]);
    assert_eq!(placement_hits(&s, 100).iter().map(|h| h.1).collect::<Vec<_>>(), [6, 0]);
}

#[test]
fn an_update_never_removes_a_hitnormal_no_placement_added_and_leaves_the_sets_new_one_out() {
    let mut h = map_hits();
    let moment = dawsu_hitsounding::MomentId(0);
    let own = h.moment(moment).hits().next().unwrap().clone();
    let clap = vec![("m2".to_string(), lane("drum-hitclap2.wav"), 60)];
    let id = h.place_sound_set(moment, ID, "v1", 100, &clap).unwrap();
    let with_normal = vec![("m1".to_string(), lane("drum-hitnormal2.wav"), 60), clap[0].clone()];
    assert!(h.update_placement(id, "v2", 100, &with_normal), "reports the kept hitnormal");
    assert!(h.moment(moment).has_hit(&own), "your own hitnormal stays (D3)");
    assert!(!h.moment(moment).has_hit(&lane("drum-hitnormal2.wav")), "so the set's new one is not added");
    assert!(h.placements()[0].applied.iter().all(|a| a.member_id != "m1"));
}

#[test]
fn an_update_keeps_a_hand_edited_hitnormal_the_placement_added_when_the_set_gains_a_hitnormal() {
    let mut h = map_hits();
    let moment = dawsu_hitsounding::MomentId(0);
    let own = h.moment(moment).hits().next().unwrap().clone();
    h.remove_hit(moment, &own);
    // An additions-only set moved the moment's hitnormal to its index (D6b); the mapper then
    // changed that hitnormal's volume.
    let moved = lane("normal-hitnormal2.wav");
    let placed = vec![("m2".to_string(), lane("drum-hitclap2.wav"), 60), ("moment-hitnormal".to_string(), moved.clone(), 70)];
    let id = h.place_sound_set(moment, ID, "v1", 100, &placed).unwrap();
    h.set_hit_volume(moment, &moved, 40);
    let with_normal = vec![("m1".to_string(), lane("drum-hitnormal2.wav"), 60), placed[0].clone()];
    assert!(h.update_placement(id, "v2", 100, &with_normal));
    assert_eq!(h.moment(moment).hit_volume(&moved), 40, "the hand edit stays");
    assert!(!h.moment(moment).has_hit(&lane("drum-hitnormal2.wav")));
}

#[test]
fn an_update_replaces_a_hitnormal_the_placement_moved_when_the_set_gains_one() {
    let mut h = map_hits();
    let moment = dawsu_hitsounding::MomentId(0);
    let own = h.moment(moment).hits().next().unwrap().clone();
    h.remove_hit(moment, &own);
    let moved = lane("normal-hitnormal2.wav");
    let placed = vec![("m2".to_string(), lane("drum-hitclap2.wav"), 60), ("moment-hitnormal".to_string(), moved.clone(), 70)];
    let id = h.place_sound_set(moment, ID, "v1", 100, &placed).unwrap();
    let with_normal = vec![("m1".to_string(), lane("drum-hitnormal2.wav"), 60), placed[0].clone()];
    assert!(!h.update_placement(id, "v2", 100, &with_normal));
    assert!(!h.moment(moment).has_hit(&moved));
    assert!(h.moment(moment).has_hit(&lane("drum-hitnormal2.wav")));
}

#[test]
fn an_update_that_drops_the_sets_hitnormal_leaves_it_as_an_ordinary_hit() {
    let (mut h, id, moment) = placed();
    let additions = vec![("m2".to_string(), lane("drum-hitclap2.wav"), 60), ("m3".to_string(), lane("drum-hitfinish2.wav"), 60)];
    h.update_placement(id, "v2", 100, &additions);
    assert!(h.moment(moment).has_hit(&lane("drum-hitnormal2.wav")), "the object keeps a hitnormal");
    assert!(h.placements()[0].applied.iter().all(|a| a.member_id != "m1"), "no longer linked");
}
