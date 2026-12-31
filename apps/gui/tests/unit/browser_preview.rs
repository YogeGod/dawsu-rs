use super::*;
use dawsu_application::media_pool::AudioCodec;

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

#[test]
fn formats_preview_metadata_for_pcm_and_lossy() {
    let wav = AudioFileMetadata { duration_ms: 420.0, sample_rate: 48_000, channels: 2, bit_depth: Some(24), codec: AudioCodec::Wav };
    assert_eq!(format_preview_meta(420.0, Some(wav)), "0.42s · 48k · 24b");

    let ogg = AudioFileMetadata { duration_ms: 510.0, sample_rate: 44_100, channels: 2, bit_depth: None, codec: AudioCodec::Ogg };
    assert_eq!(format_preview_meta(510.0, Some(ogg)), "0.51s · 44.1k · OGG");
}
