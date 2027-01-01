use super::*;

fn kontakt() -> &'static Path {
    if cfg!(windows) { Path::new(r"C:\Program Files\Common Files\VST3\Kontakt 7.vst3") } else { Path::new("/Library/Audio/Plug-Ins/VST3/Kontakt 7.vst3") }
}

const KONTAKT_SILENT: &str = "Kontakt 7 made no sound. Check its license or the loaded kit or library in the plug-in window.";

#[test]
fn only_settings_that_were_refused_or_not_handed_over_give_a_warning() {
    assert_eq!(rejected_state_warning(&Ok::<(), String>(()), kontakt(), PluginRole::Instrument), None);

    let reverb = Path::new("Valhalla Room.vst3");
    let rejected = rejected_state_warning(&Err::<(), _>("no"), reverb, PluginRole::Effect);
    assert_eq!(rejected.as_deref(), Some("Valhalla Room did not accept its saved settings; it plays its default sound."));
    assert!(!state_unreadable_message("Valhalla Room", PluginRole::Effect).contains("Kontakt"));

    let queue = PluginWarningQueue::new();
    let unloaded = queue.state_or_warn(Err(Vst3Error::PluginNotFound("vst3-9".into())), kontakt());
    assert_eq!(unloaded, None);
    assert!(queue.take_all().is_empty(), "an unloaded instance is the normal saved-state fallback");
    assert_eq!(queue.state_or_warn(Ok("blob".into()), kontakt()).as_deref(), Some("blob"));
    let failed = queue.fx_state_or_warn(Err(Vst3Error::Bounce("pipe".into())), kontakt());
    assert_eq!(failed, None);
    assert_eq!(queue.take_all(), vec!["Kontakt 7 did not hand over its settings; renders and saves may use its default sound."]);
}

#[test]
fn a_plug_in_is_called_silent_only_when_it_rendered_and_made_no_sound() {
    let mut silence = SilenceCheck::default();
    for _ in 0..3 {
        silence.note_peak(0.0);
    }
    assert_eq!(silence.warning(kontakt()).as_deref(), Some(KONTAKT_SILENT));

    let mut silence = SilenceCheck::default();
    silence.note_peak(0.0);
    assert_eq!(silence.note(RenderResult { frames: 64, truncated: false, peak: 1e-9 }).peak, 1e-9);
    silence.note_peak(0.0);
    assert_eq!(silence.warning(kontakt()), None);

    // No render at all.
    assert_eq!(SilenceCheck::default().warning(kontakt()), None);

    // A render that failed.
    let queue = PluginWarningQueue::new();
    let mut silence = SilenceCheck::default();
    silence.note_peak(0.0);
    let failed: Result<(), String> = Err("host crashed".into());
    assert!(silence.finish(failed, kontakt(), &queue).is_err());
    assert!(queue.take_all().is_empty());
}
