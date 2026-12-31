#[test]
fn published_skin_return_records_a_vacant_slot_and_keeps_private_records() {
    let scratch = dawsu_test_support::Scratch::new("slot-return-retry");
    let marker = scratch.path("map.journal");
    let slot = scratch.path("drum-hitnormal9.wav");
    let record = scratch.path("created.json");
    let files = BTreeMap::from([(slot.clone(), (Some("prior audio".into()), None)), (record, (Some("prior record".into()), None))]);
    let mut retry = Retry { marker: marker.clone(), journal_hash: "journal".into(), files, ledger: None };
    retry.write_checkpoint(None, true).unwrap();
    retry.files.get_mut(&slot).unwrap().0 = None;
    assert_eq!(fs::read_to_string(marker.with_extension("retry")).unwrap(), retry.digest(&retry.journal_hash).unwrap());
}
