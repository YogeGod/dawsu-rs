use super::*;

fn record(digest: &[u8], object: usize) -> Record {
    Record {
        map_digest: sha256_hex(digest),
        moments: vec![MomentRecord {
            object,
            node: Some(1),
            time_bits: 2500f64.to_bits(),
            default_volume: 80,
            hits: vec![HitRecord { lane: "Skin|soft-hitclap".into(), volume: 80 }, HitRecord { lane: "Skin|drum-hitclap".into(), volume: 60 }],
            plays: None,
        }],
        bodies: Vec::new(),
    }
}

#[test]
fn a_staged_record_counts_for_the_new_file_only_once_promoted_or_after_a_crash() {
    let (old, new) = (b"old".as_slice(), b"new".as_slice());
    let mut unwritten = Unwritten::default();
    unwritten.set_current(record(old, 0));
    unwritten.stage(old, record(new, 1));
    // A crash between the `.osu` write and the promote: the new file finds its pending record.
    assert_eq!(unwritten.for_digest(&sha256_hex(new)).map(|r| r.moments[0].object), Some(1));
    assert_eq!(unwritten.for_digest(&sha256_hex(old)).map(|r| r.moments[0].object), Some(0));
    unwritten.promote(new);
    assert_eq!(unwritten.current.as_ref().map(|r| r.moments[0].object), Some(1));
    assert!(unwritten.pending.is_none() && unwritten.before.is_none());
    unwritten.stage(new, Record { map_digest: sha256_hex(new), ..Record::default() });
    assert!(unwritten.for_digest(&sha256_hex(new)).is_some_and(|r| r.moments[0].object == 1), "the same bytes keep the old record until promoted");
    unwritten.promote(new);
    assert!(unwritten.is_empty());
    assert_eq!(times(&unwritten.current.iter().collect::<Vec<_>>()), (Vec::<f64>::new(), 0));
}

#[test]
fn the_record_round_trips_and_a_body_list_may_be_missing() {
    let mut unwritten = Unwritten::default();
    unwritten.set_current(record(b"map", 41));
    let json = serde_json::to_value(&unwritten).unwrap();
    assert_eq!(json["current"]["moments"][0]["hits"][1]["lane"], "Skin|drum-hitclap");
    assert_eq!(serde_json::from_value::<Unwritten>(json).unwrap(), unwritten);
    let old: Unwritten = serde_json::from_str(r#"{"current":{"map_digest":"x","moments":[]}}"#).unwrap();
    assert!(old.is_empty());
    assert_eq!(clock(62_500.4), "01:02.500");
}
