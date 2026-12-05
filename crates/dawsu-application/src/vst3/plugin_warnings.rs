//! Plain-words warnings for VST3 plug-ins that reject their saved settings, cannot hand over
//! their settings, or render nothing but silence (for example an unlicensed sampler library).
//!
//! Worker threads queue the warnings here; the main thread shows them on the status line with
//! [`crate::Application::apply_plugin_warnings`]. A warning never aborts a render.

use dawsu_audio_instruments::host::{
    HostError, HostSession, ProcessTransport, RenderResult, Vst3HostConfig,
};
use super::Vst3Error;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The plug-in name shown to the user: the bundle file name without `.vst3`.
pub(crate) fn plugin_name(plugin_path: &Path) -> String {
    plugin_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("The plug-in")
        .to_string()
}

pub(crate) fn state_rejected_message(name: &str) -> String {
    format!(
        "{name} did not accept its saved settings (for a sampler like Kontakt: the loaded library); it plays its default sound."
    )
}

pub(crate) fn state_unreadable_message(name: &str) -> String {
    format!(
        "{name} did not hand over its settings (for a sampler like Kontakt: the loaded library); renders and saves may use its default sound."
    )
}

pub(crate) fn no_sound_message(name: &str) -> String {
    format!("{name} made no sound. Check its licence or the loaded kit or library in the plug-in window.")
}

/// The warning for a failed `set_state`, if it failed.
pub(crate) fn rejected_state_warning<E>(result: &Result<(), E>, plugin_path: &Path) -> Option<String> {
    result.is_err().then(|| state_rejected_message(&plugin_name(plugin_path)))
}

/// Queues a warning when the plug-in rejected its saved settings. The caller goes on rendering.
pub(crate) fn apply_state<E>(result: Result<(), E>, plugin_path: &Path) {
    if let Some(warning) = rejected_state_warning(&result, plugin_path) {
        push(warning);
    }
}

/// Returns the plug-in state, or queues a warning when the plug-in could not hand it over.
/// An instance that is not loaded (the caller falls back to a saved state) gives no warning.
pub(crate) fn state_or_warn(result: Result<String, Vst3Error>, plugin_path: &Path) -> Option<String> {
    match result {
        Ok(state) => Some(state),
        Err(Vst3Error::PluginNotFound(_)) => None,
        Err(_) => {
            push(state_unreadable_message(&plugin_name(plugin_path)));
            None
        }
    }
}

/// Spawns an offline render session and loads `state_b64` into it. A rejected state queues a
/// warning and the session still renders (with the plug-in's default sound).
pub(crate) fn spawn_offline(
    config: &Vst3HostConfig,
    state_b64: Option<&str>,
) -> Result<(HostSession<ProcessTransport>, SilenceCheck), HostError> {
    let mut session = HostSession::spawn(config)?;
    if let Some(state) = state_b64
        && !state.is_empty()
    {
        apply_state(session.set_state(state), &config.plugin_path);
    }
    Ok((session, SilenceCheck::default()))
}

/// Tracks whether any render of one plug-in session produced a sample other than exact `0.0`.
#[derive(Debug, Default)]
pub(crate) struct SilenceCheck {
    renders: usize,
    heard: bool,
}

impl SilenceCheck {
    /// Records one render's peak and hands the render result back unchanged.
    pub(crate) fn note(&mut self, rendered: RenderResult) -> RenderResult {
        self.note_peak(rendered.peak);
        rendered
    }

    pub(crate) fn note_peak(&mut self, peak: f32) {
        self.renders += 1;
        self.heard |= peak != 0.0;
    }

    /// The "made no sound" warning when at least one render ran and every peak was exactly `0.0`.
    pub(crate) fn warning(&self, plugin_path: &Path) -> Option<String> {
        (self.renders > 0 && !self.heard).then(|| no_sound_message(&plugin_name(plugin_path)))
    }

    /// Queues the "made no sound" warning for a successful all-silent render; returns `result`.
    pub(crate) fn finish<T, E>(&self, result: Result<T, E>, plugin_path: &Path) -> Result<T, E> {
        if result.is_ok()
            && let Some(warning) = self.warning(plugin_path)
        {
            push(warning);
        }
        result
    }
}

pub(crate) fn push(message: String) {
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    if !pending.contains(&message) {
        pending.push(message);
    }
}

pub(crate) fn take_all() -> Vec<String> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(PoisonError::into_inner))
}

impl crate::Application {
    /// Shows every queued plug-in warning on the status line (main thread).
    pub(crate) fn apply_plugin_warnings(&mut self) {
        let warnings = take_all();
        self.show_plugin_warnings(&warnings);
    }

    pub(crate) fn show_plugin_warnings(&mut self, warnings: &[String]) {
        if warnings.is_empty() {
            return;
        }
        self.status = warnings.join(" ");
        self.bump_view_revision();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake plug-in session: its `set_state` fails, its render returns a fixed peak.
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
        Path::new(r"C:\Program Files\Common Files\VST3\Kontakt 7.vst3")
    }

    #[test]
    fn a_rejected_state_warns_in_plain_words_and_the_render_still_runs() {
        let mut session = FakeSession { reject_state: true, peak: 0.5, renders: 0 };
        let warning = rejected_state_warning(&session.set_state("blob"), kontakt());
        let mut silence = SilenceCheck::default();
        let rendered = silence.note(session.render().expect("render runs"));
        assert_eq!(session.renders, 1, "the render must still run after a rejected state");
        assert_eq!(rendered.peak, 0.5);
        assert_eq!(
            warning.as_deref(),
            Some(
                "Kontakt 7 did not accept its saved settings (for a sampler like Kontakt: the loaded library); it plays its default sound."
            )
        );
        assert_eq!(silence.warning(kontakt()), None);
    }

    #[test]
    fn an_accepted_state_gives_no_warning() {
        let mut session = FakeSession { reject_state: false, peak: 0.5, renders: 0 };
        assert_eq!(rejected_state_warning(&session.set_state("blob"), kontakt()), None);
    }

    #[test]
    fn an_all_zero_render_says_the_plug_in_made_no_sound() {
        let mut session = FakeSession { reject_state: false, peak: 0.0, renders: 0 };
        let mut silence = SilenceCheck::default();
        for _ in 0..3 {
            silence.note(session.render().unwrap());
        }
        assert_eq!(
            silence.warning(kontakt()).as_deref(),
            Some("Kontakt 7 made no sound. Check its licence or the loaded kit or library in the plug-in window.")
        );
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
        let mut silence = SilenceCheck::default();
        silence.note_peak(0.0);
        let path = Path::new("silence-check-failed-render-only.vst3");
        let failed: Result<(), String> = Err("host crashed".into());
        assert!(silence.finish(failed, path).is_err());
        assert!(!PENDING.lock().unwrap().iter().any(|m| m.starts_with("silence-check-failed-render-only")));
    }

    #[test]
    fn a_state_that_cannot_be_read_warns_but_an_unloaded_instance_does_not() {
        let path = Path::new("state-or-warn-test-plugin.vst3");
        let unloaded = state_or_warn(Err(Vst3Error::PluginNotFound("vst3-9".into())), path);
        assert_eq!(unloaded, None);
        assert_eq!(state_or_warn(Ok("blob".into()), path).as_deref(), Some("blob"));
        assert!(state_unreadable_message("Kontakt 7").starts_with("Kontakt 7 did not hand over its settings"));
    }

    #[test]
    fn the_plug_in_name_falls_back_when_the_path_has_no_name() {
        assert_eq!(plugin_name(Path::new("")), "The plug-in");
        assert_eq!(plugin_name(kontakt()), "Kontakt 7");
    }

    #[test]
    fn warnings_go_to_the_status_line_and_none_keeps_it() {
        let mut app = crate::Application {
            status: "Rendered 3 drum samples".into(),
            ..Default::default()
        };
        app.show_plugin_warnings(&[]);
        assert_eq!(app.status, "Rendered 3 drum samples");
        app.show_plugin_warnings(&[no_sound_message("Kontakt 7"), state_rejected_message("Kontakt 7")]);
        assert!(app.status.starts_with("Kontakt 7 made no sound."));
        assert!(app.status.contains("did not accept its saved settings"));
    }
}
