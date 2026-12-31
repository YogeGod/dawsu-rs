use dawsu_test_support::rust_source::cargo_production_dependencies;

#[test]
fn vst3_dependencies_stay_in_layer_4() {
    assert_eq!(
        cargo_production_dependencies(include_str!("../../../crates/dawsu-vst3/Cargo.toml")),
        ["dawsu-audio", "dawsu-audio-instruments", "dawsu-foundation", "dawsu-hitsounding", "serde", "serde_json"]
    );
}
