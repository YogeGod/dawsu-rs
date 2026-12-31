use super::*;

#[test]
fn optional_strength_and_input_range_round_trip_and_reject_invalid_values() {
    let legacy = write_dawsudrum(&map(vec![row(1, "Snare", None, Some(38))])).unwrap();
    assert!(!legacy.contains("Strength"));
    let custom = legacy.replace("\"MidiNote\"", r#""Strength":69,"InputVelocity":[20,79],"MidiNote""#);
    assert_ne!(custom, legacy);
    let saved = write_dawsudrum(&read_dawsudrum(&custom).unwrap()).unwrap();
    assert!(saved.contains("Strength") && saved.contains("InputVelocity"));
    assert!(read_dawsudrum(&custom.replace("[20,79]", "[90,10]")).is_err());
    assert!(read_dawsudrum(&custom.replace(":69,", ":128,")).is_err());
}
