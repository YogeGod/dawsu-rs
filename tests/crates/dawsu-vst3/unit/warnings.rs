use super::*;
use std::sync::Arc;

fn kontakt() -> &'static Path {
    if cfg!(windows) { Path::new(r"C:\Program Files\Common Files\VST3\Kontakt 7.vst3") } else { Path::new("/Library/Audio/Plug-Ins/VST3/Kontakt 7.vst3") }
}

const KONTAKT_SILENT: &str = "Kontakt 7 made no sound. Check its license or the loaded kit or library in the plug-in window.";

#[test]
fn an_accepted_state_gives_no_warning() {
    assert_eq!(rejected_state_warning(&Ok::<(), String>(()), kontakt(), PluginRole::Instrument), None);
}

#[test]
fn effects_get_plain_words_without_the_sampler_hint() {
    let reverb = Path::new("Valhalla Room.vst3");
    let rejected = rejected_state_warning(&Err::<(), _>("no"), reverb, PluginRole::Effect);
    assert_eq!(rejected.as_deref(), Some("Valhalla Room did not accept its saved settings; it plays its default sound."));
    assert!(!state_unreadable_message("Valhalla Room", PluginRole::Effect).contains("Kontakt"));
}

#[test]
fn an_all_zero_render_says_the_plug_in_made_no_sound() {
    let mut silence = SilenceCheck::default();
    for _ in 0..3 {
        silence.note_peak(0.0);
    }
    assert_eq!(silence.warning(kontakt()).as_deref(), Some(KONTAKT_SILENT));
}

#[test]
fn a_render_with_any_non_zero_sample_is_not_called_silent() {
    let mut silence = SilenceCheck::default();
    silence.note_peak(0.0);
    assert_eq!(silence.note(RenderResult { frames: 64, truncated: false, peak: 1e-9 }).peak, 1e-9);
    silence.note_peak(0.0);
    assert_eq!(silence.warning(kontakt()), None);
}

#[test]
fn no_render_at_all_is_not_called_silent() {
    assert_eq!(SilenceCheck::default().warning(kontakt()), None);
}

#[test]
fn a_failed_render_does_not_queue_the_silence_warning() {
    let queue = PluginWarningQueue::new();
    let mut silence = SilenceCheck::default();
    silence.note_peak(0.0);
    let failed: Result<(), String> = Err("host crashed".into());
    assert!(silence.finish(failed, kontakt(), &queue).is_err());
    assert!(queue.take_all().is_empty());
}

#[test]
fn a_state_that_cannot_be_read_warns_but_an_unloaded_instance_does_not() {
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
fn the_plug_in_name_falls_back_when_the_path_has_no_name() {
    assert_eq!(plugin_name(Path::new("")), "The plug-in");
    assert_eq!(plugin_name(kontakt()), "Kontakt 7");
}

#[test]
fn separate_warning_queues_never_leak_across_threads() {
    let q1 = Arc::new(PluginWarningQueue::new());
    let q2 = Arc::new(PluginWarningQueue::new());
    let w1 = Arc::clone(&q1);
    let t = std::thread::spawn(move || {
        w1.push("from worker 1".into());
    });
    q2.push("from main 2".into());
    t.join().unwrap();
    assert_eq!(q1.take_all(), vec!["from worker 1"]);
    assert_eq!(q2.take_all(), vec!["from main 2"]);
}
