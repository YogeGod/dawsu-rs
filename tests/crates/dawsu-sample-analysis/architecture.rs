use dawsu_test_support::rust_source::cargo_production_dependencies;

#[test]
fn sample_analysis_uses_only_foundation_audio_and_serialization() {
    for dependency in cargo_production_dependencies(include_str!("../../../crates/dawsu-sample-analysis/Cargo.toml")) {
        assert!(
            matches!(dependency.as_str(), "dawsu-foundation" | "dawsu-audio" | "serde" | "serde_json"),
            "unexpected sample analysis dependency: {dependency}",
        );
    }
}
