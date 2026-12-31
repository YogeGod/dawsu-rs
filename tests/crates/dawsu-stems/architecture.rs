//! Structural guardrails for `dawsu-stems` (Layer 4 · Engines):
//! - No domain, format, audio-engine, editor, graph, application, or UI references in `src/` or `../../tests/crates/dawsu-stems/unit/`.
//! - Non-test LOC is ratcheted centrally in `tests/architecture/architecture.rs`.

use dawsu_test_support::{rust_source::assert_no_reference_to, workspace_root};

#[test]
fn no_forbidden_domain_editor_graph_or_ui_references() {
    let banned =
        ["dawsu_osu_format", "dawsu_hitsounding", "dawsu_keysounding", "dawsu_editor", "dawsu_application", "dawsu_native", "egui", "eframe", "rfd", "tauri"];
    let package = workspace_root().join("crates/dawsu-stems");
    for dir in ["src", "../../tests/crates/dawsu-stems/unit"] {
        assert_no_reference_to(&banned, &package.join(dir));
    }
}
