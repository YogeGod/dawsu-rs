use super::*;
use crate::{drums::general_midi_kit, rules::read_sample_file_name};
use dawsu_foundation::digest::sha256_hex;

fn sample(name: &str) -> SampleIdentity {
    read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.into()))
}

fn kit() -> DrumKit {
    let mut n = 0;
    let mut map = crate::drums::drum_map_from_kit("Map", &general_midi_kit(), true, &mut || {
        n += 1;
        format!("00000001-1234-1234-1234-{n:012}")
    });
    map.rows.truncate(6);
    let mut lanes = BTreeMap::new();
    let mut audio = BTreeMap::new();
    for (row, file) in map.rows.iter_mut().zip(["soft-hitclap2.ogg", "soft-hitclap3.mp3", "soft-hitclap.wav", "soft-hitclap2.ogg", "", ""]) {
        row.lane = None;
        row.slot = None;
        if file.is_empty() {
            continue;
        }
        row.lane = Some(format!("BeatmapFile|{file}"));
        lanes.insert(row.id.clone(), KitLane { identity: sample(file), slot: None, file: Some(file.into()) });
        audio.insert(file.into(), file.as_bytes().to_vec());
    }
    let skin = "Skin|soft-hitclap";
    map.rows[4].lane = Some(skin.into());
    lanes.insert(map.rows[4].id.clone(), KitLane { identity: crate::rules::lane_identity(skin).unwrap(), slot: None, file: None });
    let id = map.rows[0].id.clone();
    DrumKit {
        name: "Practice".into(),
        map,
        lanes,
        audio,
        defaults: BTreeMap::from([(id.clone(), "soft-hitclap2".into())]),
        silent_rows: BTreeSet::from([id]),
        silent_by_drum: false,
    }
}

#[test]
fn an_opened_kit_never_takes_a_number_or_file_that_is_in_use() {
    // Files, choices and numbers of the map are all in use.
    let k = kit();
    let mut dest = Occupancy::default();
    dest.files.insert("Soft-HitClap2.wav".into(), String::new());
    dest.reserved.insert(sample("soft-hitclap4.wav"));
    dest.indexes.insert(5);
    let p = plan(&k, &dest).unwrap();
    assert_eq!(p.kit.audio["soft-hitclap6.ogg"], k.audio["soft-hitclap2.ogg"]);
    assert_eq!(p.kit.map.rows[0].lane, p.kit.map.rows[3].lane);
    assert_eq!(p.kit.map.rows[1..3], k.map.rows[1..3]);
    assert_eq!(p.changes.len(), 1);
    assert_eq!(plan(&k, &dest).unwrap(), p);

    // Only a file with the same content is used again.
    let k = kit();
    let mut dest = Occupancy::default();
    dest.files.insert("Soft-HitClap2.OGG".into(), sha256_hex(&k.audio["soft-hitclap2.ogg"]));
    let p = plan(&k, &dest).unwrap();
    assert!(p.reuse.contains("Soft-HitClap2.OGG"));
    assert!(p.kit.audio.contains_key("Soft-HitClap2.OGG"));
    assert!(p.changes.is_empty());

    // A slot of the skin in the kit counts as well.
    let mut k = kit();
    let row = &k.map.rows[1];
    k.lanes.get_mut(&row.id).unwrap().slot = Some(crate::rules::lane_identity("Skin|soft-hitclap").unwrap());
    let p = plan(&k, &Occupancy::default()).unwrap();
    assert_eq!(p.kit.lanes[&row.id].slot, Some(sample("soft-hitclap4.wav")));
    assert_eq!(p.kit.lanes[&k.map.rows[4].id], k.lanes[&k.map.rows[4].id]);

    // Without a free number, the whole kit is refused.
    let dest = Occupancy { indexes: (2..=99).collect(), ..Default::default() };
    assert!(plan(&kit(), &dest).is_err());
}

#[test]
fn rejects_broken_references_bad_versions_and_unsafe_names() {
    let k = kit();
    let mut bytes = encode(&k).unwrap();
    bytes[9] = b'9';
    assert!(decode(&bytes).is_err());
    let mut bad = k.clone();
    bad.map.rows[1].id = bad.map.rows[0].id.clone();
    assert!(encode(&bad).is_err());
    let mut bad = k.clone();
    bad.audio.clear();
    assert!(encode(&bad).is_err());
    for name in ["../bad.wav", "C:evil.ogg", "dir\\file.mp3", "nul.wav", "vst-drum-042-hat.wav", "a.flac"] {
        let mut bad = k.clone();
        let data = bad.audio.remove("soft-hitclap3.mp3").unwrap();
        bad.audio.insert(name.into(), data);
        bad.lanes.get_mut(&bad.map.rows[1].id).unwrap().file = Some(name.into());
        assert!(encode(&bad).is_err(), "{name}");
    }
    let mut bad = k.clone();
    bad.audio.insert("soft-hitclap3.mp3".into(), vec![1; MAX_AUDIO_BYTES + 1]);
    assert!(encode(&bad).is_err());
    let mut bad = k.clone();
    bad.silent_rows.insert("unknown".into());
    assert!(encode(&bad).is_err());
    let mut bad = k;
    bad.defaults.insert(bad.map.rows[0].id.clone(), "soft-hitclap1".into());
    assert!(encode(&bad).is_err());

    // A sound kit comes back whole, a cut or changed file is refused.
    {
        let kit = kit();
        let mut bytes = encode(&kit).unwrap();
        assert_eq!(decode(&bytes).unwrap(), kit);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        *bytes.last_mut().unwrap() ^= 1;
        assert!(decode(&bytes).is_err());
    }

    // A skin sound cannot hide a missing file.
    let mut k = kit();
    k.map.rows[4].lane = Some("BeatmapFile|lost.wav".into());
    assert!(encode(&k).is_err());
}

#[test]
fn independent_backings_sharing_a_slot_keep_both_sounds_and_aliases() {
    let mut k = kit();
    for i in [0, 1, 3] {
        let row = &mut k.map.rows[i];
        row.slot = Some("Skin|drum-hitnormal2".into());
        k.lanes.get_mut(&row.id).unwrap().slot = Some(sample("drum-hitnormal2.wav"));
    }
    assert_eq!(decode(&encode(&k).unwrap()).unwrap(), k);
    let p = plan(&k, &Occupancy::default()).unwrap();
    assert_eq!(p.kit.audio, k.audio);
    let lane = |i: usize| &p.kit.lanes[&k.map.rows[i].id];
    assert_eq!(lane(0), lane(3));
    assert_eq!(lane(0).slot, Some(sample("drum-hitnormal2.wav")));
    assert_eq!(lane(1).slot, lane(0).slot);
    assert_eq!(p.kit, k);
    assert!(p.changes.is_empty());
    let mut dest = Occupancy::default();
    dest.reserved.insert(sample("drum-hitnormal2.wav"));
    let p = plan(&k, &dest).unwrap();
    assert_eq!(p.changes.len(), 1);
    for i in [0, 1, 3] {
        let id = &k.map.rows[i].id;
        assert_eq!(p.kit.lanes[id].slot, Some(sample("drum-hitnormal3.wav")));
        assert_eq!(p.kit.lanes[id].identity, k.lanes[id].identity);
    }
    assert_eq!(p.kit.map.rows[1].slot.as_deref(), Some("Skin|drum-hitnormal3"));
}

#[test]
fn named_conflict_reserves_unfulfilled_and_incoming_names() {
    let mut k = kit();
    for (i, name) in [(0, "Tap.ogg"), (1, "Tap-2.wav"), (3, "Tap.ogg")] {
        let row = &mut k.map.rows[i];
        let lane = k.lanes.get_mut(&row.id).unwrap();
        if let Some(data) = k.audio.remove(lane.file.as_ref().unwrap()) {
            k.audio.insert(name.into(), data);
        }
        lane.file = Some(name.into());
        lane.identity = sample(name);
        row.lane = Some(format!("BeatmapFile|{name}"));
    }
    let mut dest = Occupancy::default();
    dest.reserved.insert(sample("tap.mp3"));
    dest.reserved.insert(sample("tap-3"));
    let p = plan(&k, &dest).unwrap();
    assert_eq!(p.kit.audio["Tap-4.ogg"], k.audio["Tap.ogg"]);
    assert_eq!(p.kit.map.rows[0].lane.as_deref(), Some("BeatmapFile|Tap-4.ogg"));
    assert_eq!(p.kit.lanes[&k.map.rows[0].id].identity, sample("Tap-4.ogg"));
}

#[test]
fn numbered_skin_fallback_stays_unfilled_even_when_the_destination_has_a_file() {
    let mut k = kit();
    for (i, n) in [(0, 2), (2, 1), (3, 2)] {
        let row = &mut k.map.rows[i];
        let lane = k.lanes.get_mut(&row.id).unwrap();
        k.audio.remove(&lane.file.take().unwrap());
        row.lane = Some(format!("Skin|soft-hitclap{n}"));
    }
    assert_eq!(decode(&encode(&k).unwrap()).unwrap(), k);
    assert_eq!(plan(&k, &Occupancy::default()).unwrap().kit, k);
    let mut dest = Occupancy::default();
    dest.files.insert("Soft-HitClap.ogg".into(), String::new());
    dest.files.insert("soft-hitclap2.wav".into(), String::new());
    let p = plan(&k, &dest).unwrap();
    assert_eq!(p.kit.audio, k.audio);
    for (i, n) in [(0, 4), (2, 5), (3, 4)] {
        let row = &p.kit.map.rows[i];
        assert_eq!(row.lane, Some(format!("Skin|soft-hitclap{n}")));
        let lane = &p.kit.lanes[&row.id];
        assert_eq!(lane.identity, sample(&format!("soft-hitclap{n}.wav")));
        assert!(lane.file.is_none());
    }
    assert_eq!(p.kit.map.rows[4], k.map.rows[4]);
    k.map.rows[0].lane = Some("BeatmapFile|soft-hitclap2.wav".into());
    assert!(encode(&k).is_err());
}

#[test]
fn remapped_slot_reuse_respects_family_and_incoming_choices() {
    let mut k = kit();
    let id = k.map.rows[1].id.clone();
    let requested = sample("drum-hitnormal2.wav");
    let backing = sample("soft-hitclap3.mp3");
    k.lanes.get_mut(&id).unwrap().slot = Some(requested.clone());
    k.map.rows[1].slot = Some("Skin|drum-hitnormal2".into());
    let mut dest = Occupancy::default();
    dest.files.insert("soft-hitclap3.mp3".into(), sha256_hex(&k.audio["soft-hitclap3.mp3"]));
    dest.reserved.insert(requested);
    let prior = sample("drum-hitnormal3.wav");
    dest.reserved.insert(prior.clone());
    for name in ["soft-hitnormal3.wav", "drum-hitclap3.wav"] {
        dest.bindings.insert(backing.clone(), sample(name));
        assert_eq!(plan(&k, &dest).unwrap().kit.lanes[&id].slot, Some(sample("drum-hitnormal4.wav")));
    }
    dest.bindings.insert(backing, prior.clone());
    assert_eq!(plan(&k, &dest).unwrap().kit.lanes[&id].slot, Some(prior.clone()));
    for i in [0, 3] {
        let row = &mut k.map.rows[i];
        row.slot = Some("Skin|drum-hitnormal3".into());
        k.lanes.get_mut(&row.id).unwrap().slot = Some(prior.clone());
    }
    // The later rows request 3. Even though they must move too, the first row cannot take it.
    k.map.rows.swap(0, 1);
    let planned = plan(&k, &dest).unwrap();
    assert_eq!(planned.kit.lanes[&id].slot, Some(sample("drum-hitnormal4.wav")));
    assert_eq!(planned.kit.lanes[&k.map.rows[1].id].slot, Some(sample("drum-hitnormal5.wav")));
}
