//! `#[doc(hidden)]` hooks the headless and `egui_kittest` tests use to set state directly.

use super::{Application, OutputProblem};

impl Application {
    #[doc(hidden)]
    pub fn set_busy_for_test(&mut self, busy: bool) {
        self.jobs.busy = busy;
        self.bump_view_revision();
    }
    /// A key pressed on the MIDI keyboard at `time_ms`.
    #[doc(hidden)]
    pub fn record_midi_note_for_test(&mut self, time_ms: f64, pitch: u8) {
        let event = dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 0, pitch, velocity: 100 };
        self.keysound.midi_recorder.record_event(time_ms, event);
    }
    #[doc(hidden)]
    pub fn set_song_loading_for_test(&mut self, loading: bool) {
        self.jobs.song_loading = loading;
        self.bump_view_revision();
    }
    /// Lists one output problem per time on the open difficulty, as a Save check would.
    #[doc(hidden)]
    pub fn set_output_problems_for_test(&mut self, times: &[f64]) {
        let Some(doc) = self.doc_session.document.as_ref() else { return };
        let path = doc.path.clone();
        self.save_export.output_problem_revision = Some((doc.composer.history.version(), doc.hs_mode));
        self.save_export.output_problems = times
            .iter()
            .map(|&time| OutputProblem { target: path.clone(), timeline: path.clone(), time, message: format!("Problem at {time} ms"), next_step: "Fix it." })
            .collect();
        self.bump_view_revision();
    }
    #[doc(hidden)]
    pub fn set_drum_vst_state_b64_for_test(&mut self, state_b64: Option<String>) {
        self.plugins.drum_vst_state_b64 = state_b64;
        self.bump_view_revision();
    }
    #[doc(hidden)]
    pub fn set_vst3_manager_for_test(&mut self, manager: super::vst3::Vst3Manager) {
        self.plugins.vst3 = manager;
        self.bump_view_revision();
    }
}
