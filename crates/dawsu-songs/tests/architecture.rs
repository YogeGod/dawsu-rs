use dawsu_test_support::rust_source::cargo_production_dependencies;

#[test]
fn songs_search_uses_only_foundation_and_serialization() {
    for dependency in cargo_production_dependencies(include_str!("../Cargo.toml")) {
        assert!(
            matches!(dependency.as_str(), "dawsu-foundation" | "serde" | "serde_json"),
            "unexpected Songs dependency: {dependency}",
        );
    }
}
