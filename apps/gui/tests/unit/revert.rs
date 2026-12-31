use super::*;

#[test]
fn dismissed_preview_releases_the_modal() {
    let mut state = Revert { asking: Some(("yesterday".into(), vec![])), ..Default::default() };
    let mut app = Application::headless();
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(Default::default(), |ui| window(ui.ctx(), &mut app, &mut state));
    out.textures_delta.clear();
    assert!(!state.modal());
}

/// The dialog does not say the revert is final while File › Undo revert sits in the menu,
/// and does not promise unsaved edits back (the pre-revert backup holds the saved files).
#[test]
fn the_revert_dialog_points_to_undo_revert_and_names_what_it_restores() {
    assert!(LOSS_LINE.contains("File › Undo revert"), "{LOSS_LINE}");
    assert!(LOSS_LINE.contains("not unsaved changes"), "{LOSS_LINE}");
    assert!(LOSS_LINE.contains("Edit › Undo can't"), "{LOSS_LINE}");
    // The backup holds the saved files only: the dialog must not say nothing is lost.
    assert!(!BACKUP_LINE.contains("nothing is lost"), "{BACKUP_LINE}");
    assert!(BACKUP_LINE.contains("saved files"), "{BACKUP_LINE}");
    // Unsaved changes are named once, in the loss line, not again in the muted line (R-S5 L1).
    assert!(!BACKUP_LINE.contains("unsaved"), "{BACKUP_LINE}");
}
