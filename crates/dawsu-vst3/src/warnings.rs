//! Plain-words warnings for VST3 plug-ins that reject their saved settings, cannot hand over
//! their settings, or render nothing but silence (for example an unlicensed sampler library).
//!
//! Each [`crate::Vst3Manager`] owns an `Arc<PluginWarningQueue>` shared with its worker threads,
//! so parallel tests and separate managers never leak warnings into one another.

use crate::types::{PluginRole, Vst3Error};
use dawsu_audio_instruments::host::{HostError, HostSession, ProcessTransport, RenderResult, Vst3HostConfig};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct WarningStore {
    pending: Vec<String>,
    shown: String,
}

/// Instance-owned warning queue shared between [`crate::Vst3Manager`] and worker threads.
#[derive(Default)]
pub struct PluginWarningQueue {
    store: Mutex<WarningStore>,
}

impl PluginWarningQueue {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, WarningStore> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, message: String) {
        let mut store = self.lock();
        if !store.pending.contains(&message) {
            store.pending.push(message);
        }
    }

    pub fn take_all(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().pending)
    }

    /// Records the warning text currently shown on the UI status line.
    pub fn set_shown(&self, text: &str) {
        self.lock().shown.clone_from(&text.to_string());
    }

    /// Takes the last warning text shown on the UI status line.
    pub fn take_shown(&self) -> String {
        std::mem::take(&mut self.lock().shown)
    }

    fn apply_state_as<E>(&self, result: Result<(), E>, plugin_path: &Path, role: PluginRole) {
        if let Some(warning) = rejected_state_warning(&result, plugin_path, role) {
            self.push(warning);
        }
    }

    /// Queues a warning when an instrument rejected its saved settings. The caller goes on rendering.
    pub fn apply_state<E>(&self, result: Result<(), E>, plugin_path: &Path) {
        self.apply_state_as(result, plugin_path, PluginRole::Instrument);
    }

    /// Queues a warning when an effect rejected its saved settings. The caller goes on.
    pub fn apply_fx_state<E>(&self, result: Result<(), E>, plugin_path: &Path) {
        self.apply_state_as(result, plugin_path, PluginRole::Effect);
    }

    fn state_or_warn_as(&self, result: Result<String, Vst3Error>, plugin_path: &Path, role: PluginRole) -> Option<String> {
        match result {
            Ok(state) => Some(state),
            Err(Vst3Error::PluginNotFound(_)) => None,
            Err(_) => {
                self.push(state_unreadable_message(&plugin_name(plugin_path), role));
                None
            }
        }
    }

    /// Returns an instrument's state, or queues a warning when it could not hand it over.
    /// An instance that is not loaded (the caller falls back to a saved state) gives no warning.
    pub fn state_or_warn(&self, result: Result<String, Vst3Error>, plugin_path: &Path) -> Option<String> {
        self.state_or_warn_as(result, plugin_path, PluginRole::Instrument)
    }

    /// Like [`Self::state_or_warn`], for an effect.
    pub fn fx_state_or_warn(&self, result: Result<String, Vst3Error>, plugin_path: &Path) -> Option<String> {
        self.state_or_warn_as(result, plugin_path, PluginRole::Effect)
    }

    /// Spawns an offline render session and loads `state_b64` into it. A rejected state queues a
    /// warning and the session still renders (with the plug-in's default sound).
    pub fn spawn_offline(&self, config: &Vst3HostConfig, state_b64: Option<&str>) -> Result<(HostSession<ProcessTransport>, SilenceCheck), HostError> {
        let mut session = HostSession::spawn(config)?;
        if let Some(state) = state_b64
            && !state.is_empty()
        {
            self.apply_state(session.set_state(state), &config.plugin_path);
        }
        Ok((session, SilenceCheck::default()))
    }
}

/// The plug-in name shown to the user: the bundle file name without `.vst3`.
pub fn plugin_name(plugin_path: &Path) -> String {
    plugin_path.file_stem().and_then(|s| s.to_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("The plug-in").to_string()
}

/// Instruments may be samplers whose settings carry the loaded library; effects get plain words.
fn sampler_hint(role: PluginRole) -> &'static str {
    match role {
        PluginRole::Instrument => " (for a sampler like Kontakt: the loaded library)",
        PluginRole::Effect => "",
    }
}

pub fn state_rejected_message(name: &str, role: PluginRole) -> String {
    let hint = sampler_hint(role);
    format!("{name} did not accept its saved settings{hint}; it plays its default sound.")
}

pub fn state_unreadable_message(name: &str, role: PluginRole) -> String {
    let hint = sampler_hint(role);
    format!("{name} did not hand over its settings{hint}; renders and saves may use its default sound.")
}

pub fn no_sound_message(name: &str) -> String {
    format!("{name} made no sound. Check its license or the loaded kit or library in the plug-in window.")
}

/// The warning for a failed `set_state`, if it failed.
pub fn rejected_state_warning<E>(result: &Result<(), E>, plugin_path: &Path, role: PluginRole) -> Option<String> {
    result.is_err().then(|| state_rejected_message(&plugin_name(plugin_path), role))
}

/// Tracks whether any render of one plug-in session produced a sample other than exact `0.0`.
#[derive(Debug, Default)]
pub struct SilenceCheck {
    renders: usize,
    heard: bool,
}

impl SilenceCheck {
    /// Records one render's peak and hands the render result back unchanged.
    pub fn note(&mut self, rendered: RenderResult) -> RenderResult {
        self.note_peak(rendered.peak);
        rendered
    }

    pub fn note_peak(&mut self, peak: f32) {
        self.renders += 1;
        self.heard |= peak != 0.0;
    }

    /// The "made no sound" warning when at least one render ran and every peak was exactly `0.0`.
    pub fn warning(&self, plugin_path: &Path) -> Option<String> {
        (self.renders > 0 && !self.heard).then(|| no_sound_message(&plugin_name(plugin_path)))
    }

    /// Queues the "made no sound" warning for a successful all-silent render; returns `result`.
    pub fn finish<T, E>(&self, result: Result<T, E>, plugin_path: &Path, warnings: &PluginWarningQueue) -> Result<T, E> {
        if result.is_ok()
            && let Some(warning) = self.warning(plugin_path)
        {
            warnings.push(warning);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct FakeSession {
        reject_state: bool,
        peak: f32,
        renders: usize,
    }

    impl FakeSession {
        fn set_state(&mut self, _state: &str) -> Result<(), String> {
            if self.reject_state { Err("state rejected".into()) } else { Ok(()) }
        }

        fn render(&mut self) -> Result<RenderResult, String> {
            self.renders += 1;
            Ok(RenderResult { frames: 64, truncated: false, peak: self.peak })
        }
    }

    fn kontakt() -> &'static Path {
        if cfg!(windows) { Path::new(r"C:\Program Files\Common Files\VST3\Kontakt 7.vst3") } else { Path::new("/Library/Audio/Plug-Ins/VST3/Kontakt 7.vst3") }
    }

    const KONTAKT_REJECTED: &str = "Kontakt 7 did not accept its saved settings (for a sampler like Kontakt: the loaded library); it plays its default sound.";
    const KONTAKT_SILENT: &str = "Kontakt 7 made no sound. Check its license or the loaded kit or library in the plug-in window.";

    #[test]
    fn a_rejected_state_warns_in_plain_words_and_the_render_still_runs() {
        let mut session = FakeSession { reject_state: true, peak: 0.5, renders: 0 };
        let warning = rejected_state_warning(&session.set_state("blob"), kontakt(), PluginRole::Instrument);
        let mut silence = SilenceCheck::default();
        let rendered = silence.note(session.render().expect("render runs"));
        assert_eq!(session.renders, 1, "the render must still run after a rejected state");
        assert_eq!(rendered.peak, 0.5);
        assert_eq!(warning.as_deref(), Some(KONTAKT_REJECTED));
        assert_eq!(silence.warning(kontakt()), None);
    }

    #[test]
    fn an_accepted_state_gives_no_warning() {
        let mut session = FakeSession { reject_state: false, peak: 0.5, renders: 0 };
        let result = session.set_state("blob");
        assert_eq!(rejected_state_warning(&result, kontakt(), PluginRole::Instrument), None);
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
        let mut session = FakeSession { reject_state: false, peak: 0.0, renders: 0 };
        let mut silence = SilenceCheck::default();
        for _ in 0..3 {
            silence.note(session.render().unwrap());
        }
        assert_eq!(silence.warning(kontakt()).as_deref(), Some(KONTAKT_SILENT));
    }

    #[test]
    fn a_render_with_any_non_zero_sample_is_not_called_silent() {
        let mut silence = SilenceCheck::default();
        silence.note_peak(0.0);
        silence.note_peak(1e-9);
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
}
