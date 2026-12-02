use dawsu_test_support::rust_source::cargo_production_dependencies;

#[test]
fn export_encoding_uses_only_vorbis() {
    assert_eq!(
        cargo_production_dependencies(include_str!("../Cargo.toml")),
        ["vorbis_rs"]
    );
}
