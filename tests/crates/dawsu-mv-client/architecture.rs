#[test]
fn only_workspace_json() {
    assert_eq!(include_str!("../../../crates/dawsu-mv-client/Cargo.toml").split_once("[dependencies]").unwrap().1.trim(), "serde_json.workspace = true");
}
