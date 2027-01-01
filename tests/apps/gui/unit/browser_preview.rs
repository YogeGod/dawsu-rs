use super::*;

#[test]
fn loading_preview_keeps_assign_and_import_in_place() {
    use egui_kittest::{Harness, kittest::Queryable};

    let button_rows = |loading| {
        let harness = Harness::builder().with_context_setup(crate::theme::apply).build_ui(move |ui| {
            let snapshot = MediaPreviewSnapshot {
                key: "kick.wav".into(),
                label: "kick.wav".into(),
                outline: None,
                wave: None,
                metadata: None,
                loading,
                playing: false,
                position_ms: 0.,
                duration_ms: if loading { 0. } else { 420. },
                error: None,
            };
            let footer = PreviewFooterState {
                auto_play: false,
                similar_active: false,
                selected_count: 2,
                selected_is_flac: false,
                file: Some("kick.wav"),
                short: String::new(),
                target: Some("Kick".into()),
                blocked: None,
                slider: false,
                secondary: "Add 2 lanes".into(),
                can_delete_mapset: false,
                keysounds: false,
                auto_fit_pack: false,
                trim_to_attack: false,
                favorite: None,
                wave_h: 48.,
                notes: vec![],
            };
            show(ui, Some(&snapshot), footer);
        });
        ["Assign to Kick", "Add 2 lanes"].map(|label| harness.get_by_label(label).rect().y_range())
    };
    assert_eq!(button_rows(true), button_rows(false));
}
