use dawsu_test_support::rust_source::cargo_production_dependencies;

#[test]
fn export_dependencies_stay_in_the_output_layer() {
    assert_eq!(
        cargo_production_dependencies(include_str!("../../../crates/dawsu-export/Cargo.toml")),
        ["dawsu-audio", "dawsu-foundation", "dawsu-hitsounding", "dawsu-osu-format", "serde", "vorbis_rs"]
    );
}
