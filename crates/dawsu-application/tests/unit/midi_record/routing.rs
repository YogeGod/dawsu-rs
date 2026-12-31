#[test]
fn overlapping_shared_lane_requires_distinct_ranges() {
    let lane = SampleIdentity::File("snare.wav".into());
    let row = |id: &str| (lane.clone(), id.to_owned(), None, Some([60, 90]));
    let routes =
        Routes { defaults: Default::default(), grids: HashMap::new(), fallback: HashMap::new(), rows: [(38, vec![row("ghost"), row("accent")])].into() };
    let note = RecordedMidiNote { time_ms: 0., pitch: 38, velocity: 72, channel: 0, duration_ms: None };
    assert!(routes.resolve(&note, Some(&lane)).is_err());
}
