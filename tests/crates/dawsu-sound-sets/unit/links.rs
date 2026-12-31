use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};

#[test]
fn validate_placement_gain_checks_bounds() {
    assert!(validate_placement_gain(4).is_err());
    assert!(validate_placement_gain(5).is_ok());
    assert!(validate_placement_gain(100).is_ok());
    assert!(validate_placement_gain(101).is_err());
}

#[test]
fn build_and_restore_links_handles_match_and_external_edit_mismatch() {
    let raw = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,8,3:0:2:60:\n";
    let file = OsuFile::read(raw.to_vec()).file;
    let folder = vec!["drum-hitnormal2.wav".to_string(), "drum-hitclap2.wav".to_string()];
    let dawsu_hitsounding::Decompiled::Done(mut hits) = dawsu_hitsounding::decompile(&file, &folder, &|| false, &mut |_, _| {}) else {
        panic!("decompile");
    };
    let clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) };
    hits.place_sound_set(MomentId(0), "set-1", "digest-1", 100, &[("m1".into(), clap.clone(), 60)]);

    let record = build_links(&hits, &file, &file, &BTreeMap::new(), false, &[], &BTreeMap::new());
    assert_eq!(record.placements.len(), 1);
    assert_eq!(record.placements[0].applied[0].lane, "Standard|drum-hitclap2.wav");

    let mut links = Links::default();
    links.set_current(record);
    let restored = restore_links(&file, &hits, &links, 0);
    assert_eq!(restored.placements.as_ref().map(Vec::len), Some(1));
    assert!(restored.kept.is_empty());
    assert!(restored.warning.is_none());

    // osu! saved the map and left the hit alone: the link is back.
    let read = |text: String| {
        let file = OsuFile::read(text.into_bytes()).file;
        let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, &folder, &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        (file, hits)
    };
    let text = std::str::from_utf8(raw).unwrap();
    let object = "256,192,1000,1,8,3:0:2:60:\n";
    let on = |restored: &RestoredLinks| restored.placements.as_ref().map(|p| p.iter().map(|p| p.moment.0).collect::<Vec<_>>());
    let (changed, now) = read(text.replace(object, &format!("100,100,500,1,0,0:0:0:0:\n{object}")));
    let followed = restore_links(&changed, &now, &links, 0);
    assert_eq!((on(&followed), followed.kept.len(), followed.warning), (Some(vec![1]), 0, None));
    assert_eq!(on(&restore_links(&changed, &now, &links, 300)), Some(vec![1]), "others moved, and it has another number");
    let (moved, now) = read(text.replace(",1000,", ",1006,"));
    assert_eq!(on(&restore_links(&moved, &now, &links, 6)), Some(vec![0]));
    let (later, now) = read(format!("{text}100,100,2300,1,0,0:0:0:0:\n"));
    assert_eq!(on(&restore_links(&later, &now, &links, 300)), Some(vec![0]), "only a later part moved");

    // Where it is not certain, the link stays kept and is named: another time, another sound,
    // two hits that could be it, no object any more.
    for changed in [text.replace(",1000,", ",1006,"), text.replace(",8,3:0:2:60:", ",0,3:0:0:60:"), format!("{text}{object}"), text.replace(object, "")] {
        let (changed, now) = read(changed);
        let missed = restore_links(&changed, &now, &links, 0);
        assert_eq!((on(&missed), missed.kept.len()), (Some(vec![]), 1));
        assert!(missed.warning.as_deref().is_some_and(|w| w.contains("Link not restored") && w.contains("00:01.000")), "{:?}", missed.warning);
    }

    // A Save was cut off before osu! saved: nothing is guessed.
    let mut cut_off = links.clone();
    cut_off.stage(raw, LinkRecord { map_digest: "new".into(), placements: Vec::new() });
    let mismatch = restore_links(&changed, &now, &cut_off, 0);
    assert!(mismatch.placements.is_none());
    assert_eq!(mismatch.kept.len(), 1);
    assert!(mismatch.warning.as_deref().is_some_and(|w| w.contains("changed outside dawsu!")));

    // Accepting a version updates both current and pending records.
    links.accept_version("set-1", "digest-2");
    assert_eq!(links.current.as_ref().unwrap().placements[0].accepted_digest.as_deref(), Some("digest-2"));
}
