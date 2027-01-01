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
