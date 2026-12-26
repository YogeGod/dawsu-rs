//! Structural guardrails for `dawsu-audio` (Layer 4 · Engines):
//! - No domain, format, editor, graph, application, or UI references in `src/`.
//! - Allowed workspace dependencies and non-test LOC are checked centrally in
//!   `crates/dawsu-test-support/tests/architecture.rs`.

use dawsu_test_support::{rust_source::assert_no_reference_to, workspace_root};

#[test]
fn no_forbidden_domain_editor_graph_or_ui_references() {
    let banned =
        ["dawsu_osu_format", "dawsu_hitsounding", "dawsu_keysounding", "dawsu_editor", "dawsu_application", "dawsu_native", "egui", "eframe", "rfd", "tauri"];
    assert_no_reference_to(&banned, &workspace_root().join("crates/dawsu-audio/src"));
}
