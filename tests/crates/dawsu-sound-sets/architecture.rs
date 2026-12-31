use dawsu_test_support::rust_source::cargo_production_dependencies;

#[test]
fn sound_sets_use_only_foundation_osu_format_hitsounding_and_serialization() {
    for dependency in cargo_production_dependencies(include_str!("../../../crates/dawsu-sound-sets/Cargo.toml")) {
        assert!(
            matches!(dependency.as_str(), "dawsu-foundation" | "dawsu-osu-format" | "dawsu-hitsounding" | "serde" | "serde_json"),
            "unexpected sound sets dependency: {dependency}",
        );
    }
}
