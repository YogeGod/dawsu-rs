//! Plain-words warnings for VST3 plug-ins that reject their saved settings, cannot hand over
//! their settings, or render nothing but silence (for example an unlicensed sampler library).
//!
//! Worker threads queue the warnings here; the main thread shows them on the status line with
//! [`crate::Application::apply_plugin_warnings`] (every poll; cheap and revision-neutral when
//! nothing is queued). A status line set after a render keeps them first through
//! [`crate::Application::set_status_after_plugin_render`]. A warning never aborts a render.

use super::{PluginRole, Vst3Error};
use dawsu_audio_instruments::host::{HostError, HostSession, ProcessTransport, RenderResult, Vst3HostConfig};
use std::path::Path;

/// Queued warnings plus the text last put on the status line by `show_plugin_warnings`.
#[derive(Default)]
struct Store {
    pending: Vec<String>,
    shown: String,
}

// Production: one queue for the process, filled by worker threads. Unit tests: one queue per
// test thread, so parallel `cargo test` threads never drain each other's warnings.
#[cfg(not(test))]
fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    use std::sync::{Mutex, PoisonError};
    static STORE: Mutex<Store> = Mutex::new(Store { pending: Vec::new(), shown: String::new() });
    f(&mut STORE.lock().unwrap_or_else(PoisonError::into_inner))
}

#[cfg(test)]
fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    thread_local! {
        static STORE: std::cell::RefCell<Store> = std::cell::RefCell::default();
    }
    STORE.with(|store| f(&mut store.borrow_mut()))
}

/// The plug-in name shown to the user: the bundle file name without `.vst3`.
pub(crate) fn plugin_name(plugin_path: &Path) -> String {
    plugin_path.file_stem().and_then(|s| s.to_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("The plug-in").to_string()
}

/// Instruments may be samplers whose settings carry the loaded library; effects get plain words.
fn sampler_hint(role: PluginRole) -> &'static str {
    match role {
        PluginRole::Instrument => " (for a sampler like Kontakt: the loaded library)",
        PluginRole::Effect => "",
    }
}

pub(crate) fn state_rejected_message(name: &str, role: PluginRole) -> String {
    let hint = sampler_hint(role);
    format!("{name} did not accept its saved settings{hint}; it plays its default sound.")
}

pub(crate) fn state_unreadable_message(name: &str, role: PluginRole) -> String {
    let hint = sampler_hint(role);
    format!("{name} did not hand over its settings{hint}; renders and saves may use its default sound.")
}

pub(crate) fn no_sound_message(name: &str) -> String {
    format!("{name} made no sound. Check its license or the loaded kit or library in the plug-in window.")
}

/// The warning for a failed `set_state`, if it failed.
pub(crate) fn rejected_state_warning<E>(result: &Result<(), E>, plugin_path: &Path, role: PluginRole) -> Option<String> {
    result.is_err().then(|| state_rejected_message(&plugin_name(plugin_path), role))
}

fn apply_state_as<E>(result: Result<(), E>, plugin_path: &Path, role: PluginRole) {
    if let Some(warning) = rejected_state_warning(&result, plugin_path, role) {
        push(warning);
    }
}

/// Queues a warning when an instrument rejected its saved settings. The caller goes on rendering.
pub(crate) fn apply_state<E>(result: Result<(), E>, plugin_path: &Path) {
    apply_state_as(result, plugin_path, PluginRole::Instrument);
}

/// Queues a warning when an effect rejected its saved settings. The caller goes on.
pub(crate) fn apply_fx_state<E>(result: Result<(), E>, plugin_path: &Path) {
    apply_state_as(result, plugin_path, PluginRole::Effect);
}

fn state_or_warn_as(result: Result<String, Vst3Error>, plugin_path: &Path, role: PluginRole) -> Option<String> {
    match result {
        Ok(state) => Some(state),
        Err(Vst3Error::PluginNotFound(_)) => None,
        Err(_) => {
            push(state_unreadable_message(&plugin_name(plugin_path), role));
            None
        }
    }
}

/// Returns an instrument's state, or queues a warning when it could not hand it over.
/// An instance that is not loaded (the caller falls back to a saved state) gives no warning.
pub(crate) fn state_or_warn(result: Result<String, Vst3Error>, plugin_path: &Path) -> Option<String> {
    state_or_warn_as(result, plugin_path, PluginRole::Instrument)
}

/// Like [`state_or_warn`], for an effect.
pub(crate) fn fx_state_or_warn(result: Result<String, Vst3Error>, plugin_path: &Path) -> Option<String> {
    state_or_warn_as(result, plugin_path, PluginRole::Effect)
}

/// Spawns an offline render session and loads `state_b64` into it. A rejected state queues a
/// warning and the session still renders (with the plug-in's default sound).
pub(crate) fn spawn_offline(config: &Vst3HostConfig, state_b64: Option<&str>) -> Result<(HostSession<ProcessTransport>, SilenceCheck), HostError> {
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
    with_store(|store| {
        if !store.pending.contains(&message) {
            store.pending.push(message);
        }
    });
}

pub(crate) fn take_all() -> Vec<String> {
    with_store(|store| std::mem::take(&mut store.pending))
}

impl crate::Application {
    /// Shows every queued plug-in warning on the status line (main thread). Called on every
    /// poll: with nothing queued it changes nothing and does not bump the view revision.
    pub(crate) fn apply_plugin_warnings(&mut self) {
        let warnings = take_all();
        self.show_plugin_warnings(&warnings);
    }

    pub(crate) fn show_plugin_warnings(&mut self, warnings: &[String]) {
        if warnings.is_empty() {
            return;
        }
        self.shell.status = warnings.join(" ");
        with_store(|store| store.shown.clone_from(&self.shell.status));
        self.bump_view_revision();
    }

    /// Sets the status line after a plug-in render finished. Plug-in warnings from that render
    /// (still on the status line, or still queued) come first, so `done` never hides them.
    pub fn set_status_after_plugin_render(&mut self, done: impl Into<String>) {
        let shown = with_store(|store| std::mem::take(&mut store.shown));
        let mut parts = Vec::new();
        if !shown.is_empty() && self.shell.status == shown {
            parts.push(shown);
        }
        parts.extend(take_all());
        parts.push(done.into());
        self.shell.status = parts.join(" ");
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

    /// A plug-in path in the running system's own spelling: `\` separates folders only on Windows.
    fn kontakt() -> &'static Path {
        if cfg!(windows) { Path::new(r"C:\Program Files\Common Files\VST3\Kontakt 7.vst3") } else { Path::new("/Library/Audio/Plug-Ins/VST3/Kontakt 7.vst3") }
    }

    fn app_with_status(status: &str) -> crate::Application {
        let mut app = crate::Application::headless();
        app.shell.status = status.into();
        app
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
        let mut silence = SilenceCheck::default();
        silence.note_peak(0.0);
        let failed: Result<(), String> = Err("host crashed".into());
        assert!(silence.finish(failed, kontakt()).is_err());
        assert!(take_all().is_empty());
    }

    #[test]
    fn a_state_that_cannot_be_read_warns_but_an_unloaded_instance_does_not() {
        let unloaded = state_or_warn(Err(Vst3Error::PluginNotFound("vst3-9".into())), kontakt());
        assert_eq!(unloaded, None);
        assert!(take_all().is_empty(), "an unloaded instance is the normal saved-state fallback");
        assert_eq!(state_or_warn(Ok("blob".into()), kontakt()).as_deref(), Some("blob"));
        let failed = fx_state_or_warn(Err(Vst3Error::Bounce("pipe".into())), kontakt());
        assert_eq!(failed, None);
        assert_eq!(take_all(), vec!["Kontakt 7 did not hand over its settings; renders and saves may use its default sound."]);
    }

    #[test]
    fn the_plug_in_name_falls_back_when_the_path_has_no_name() {
        assert_eq!(plugin_name(Path::new("")), "The plug-in");
        assert_eq!(plugin_name(kontakt()), "Kontakt 7");
    }

    #[test]
    fn queued_warnings_show_on_the_status_line_after_a_poll() {
        let mut app = app_with_status("Rendered 3 drum samples");
        // A worker rejects the state and renders silence, as `spawn_offline` + `finish` do.
        apply_state(Err::<(), _>("rejected"), kontakt());
        let mut silence = SilenceCheck::default();
        silence.note_peak(0.0);
        assert!(silence.finish(Ok::<_, String>(()), kontakt()).is_ok());
        apply_state(Err::<(), _>("rejected again"), kontakt()); // repeat: shown once
        app.apply_plugin_warnings(); // what `poll_async_jobs` does every poll
        assert_eq!(app.shell.status, format!("{KONTAKT_REJECTED} {KONTAKT_SILENT}"));
        assert!(take_all().is_empty(), "the poll drained the queue");
    }

    #[test]
    fn an_empty_poll_keeps_the_status_and_the_view_revision() {
        let mut app = app_with_status("Rendered 3 drum samples");
        let revision = app.editor_view.view_revision;
        app.apply_plugin_warnings();
        app.apply_plugin_warnings();
        assert_eq!(app.shell.status, "Rendered 3 drum samples");
        assert_eq!(app.editor_view.view_revision, revision, "an empty poll must not invalidate the UI");
    }

    #[test]
    fn the_done_status_after_a_render_keeps_the_warning_first() {
        let mut app = app_with_status("idle");
        push(no_sound_message("Kontakt 7"));
        app.apply_plugin_warnings();
        app.set_status_after_plugin_render("Bounced VST3 drums: staged 3 samples across 9 hits.");
        assert_eq!(app.shell.status, format!("{KONTAKT_SILENT} Bounced VST3 drums: staged 3 samples across 9 hits."));
        // Not yet drained (no poll in between): still comes first.
        push(no_sound_message("Kontakt 7"));
        app.set_status_after_plugin_render("Done.");
        assert_eq!(app.shell.status, format!("{KONTAKT_SILENT} Done."));
    }

    #[test]
    fn the_done_status_without_warnings_is_just_the_done_text() {
        let mut app = app_with_status("idle");
        push(no_sound_message("Kontakt 7"));
        app.apply_plugin_warnings();
        app.set_status("The user did something else.");
        app.set_status_after_plugin_render("Done.");
        assert_eq!(app.shell.status, "Done.", "a warning no longer on screen is not brought back");
        app.set_status_after_plugin_render("Done again.");
        assert_eq!(app.shell.status, "Done again.");
    }
}
