use super::natural_cmp;
use std::cmp::Ordering;

#[test]
fn natural_cmp_orders_numeric_suffixes_naturally() {
    assert_eq!(natural_cmp("Custom Drum Map 2", "Custom Drum Map 10"), Ordering::Less);
    assert_eq!(natural_cmp("drum-hitclap2.wav", "drum-hitclap11.wav"), Ordering::Less);
    assert_eq!(natural_cmp("Map 10", "map 2"), Ordering::Greater);
    assert_eq!(natural_cmp("Snare", "snare"), Ordering::Equal);
}
