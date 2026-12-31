use super::*;

#[test]
fn all_workbench_fixtures_build_and_open_cleanly() {
    let root = std::env::temp_dir().join(format!("dawsu-workbench-test-{}", std::process::id()));
    for kind in FixtureKind::ALL {
        let _native = load_fixture(&root, kind);
    }
    let _ = fs::remove_dir_all(&root);
}
