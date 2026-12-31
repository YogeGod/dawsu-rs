use super::*;

#[test]
fn design_c_layer_names_keep_the_index_and_distinguish_custom_audio() {
    assert_eq!(layer_name("normal-hitnormal20.wav"), "Normal 20");
    assert_eq!(layer_name("normal-hitfinish20.wav"), "Finish 20");
    assert_eq!(layer_name("soft-hitclap3.ogg"), "Clap 3 · Soft");
    assert_eq!(layer_name("拍手 21.wav"), "拍手 21.wav");
    assert_eq!(layer_name("normal-drums21.wav"), "normal-drums21.wav");
}

#[test]
fn formats_skin_custom_vst3_and_multi_moment_summaries_clearly() {
    let skin = ResolvedSoundSummary { name: "drum-hitnormal.wav".into(), origin: SoundOrigin::Skin, volume: 80, muted_by_mixer: false, vst_note: Some(36) };
    let line = format_sound_line(&skin);
    assert!(line.contains("In osu!: drum-hitnormal.wav (skin) · 80%"), "{line}");
    assert!(line.contains("Live: VST3 note 36"), "{line}");

    let custom = ResolvedSoundSummary { name: "kick.wav".into(), origin: SoundOrigin::Custom, volume: 95, muted_by_mixer: true, vst_note: None };
    assert_eq!(format_sound_line(&custom), "kick.wav · 95% · muted");

    let summary = MomentPlaybackSummary {
        time_ms: 1000,
        sounds: vec![custom],
        overflow_count: 2,
        extra_moments: 3,
        set_merge_note: Some("Mixed sample sets (additions): needs mix on Save".into()),
    };
    let one_line = format_summary_line(&summary);
    assert!(one_line.contains("kick.wav · 95% · muted"));
    assert!(one_line.contains("(+2 more sounds)"));
    assert!(one_line.contains("(+3 more)"));
}
