//! Switching to another difficulty of the open song: the time, the part of the timeline in view and
//! its zoom come along. Everything else is the difficulty's own, as in any other open.

use crate::mapset_overview::path_key;
use crate::{Application, MIN_ZOOM, OpenSource, safe_child};
use std::path::{Path, PathBuf};

/// A switch under way, also while a question, a Save or an export holds it up.
pub(crate) struct Switch {
    target: PathBuf,
    /// The first time in view and the zoom, as last drawn.
    view: (f64, f64),
    /// The song of the difficulty it leaves, once the open runs.
    song: Option<PathBuf>,
}

/// What the difficulty that opens takes over.
pub(super) struct Passage {
    position_ms: f64,
    view: (f64, f64),
    /// How long the song is, which the new difficulty knows only once it has read it.
    song_ms: f64,
}

impl Application {
    /// Opens another difficulty of this mapset where the mapper is now. `view_start_ms` and `zoom`
    /// are what the timeline shows. With another song it opens like any map.
    pub fn switch_difficulty(&mut self, path: PathBuf, view_start_ms: f64, zoom: f64) {
        self.begin_open(path.clone(), Some(Switch { target: path, view: (view_start_ms, zoom), song: None }));
    }

    /// The timeline moved while a switch waits or loads. Without one this does nothing.
    pub fn note_switch_view(&mut self, view_start_ms: f64, zoom: f64) {
        if let Some(switch) = &mut self.doc_session.switch {
            switch.view = (view_start_ms, zoom);
        }
    }

    /// Goes on with an open that waited, and with its switch if it is one.
    pub(crate) fn resume_open(&mut self, path: PathBuf) {
        let switch = self.doc_session.switch.take();
        self.begin_open(path, switch);
    }

    /// True when `source` is the switch asked for. The song then stops where it is. It also goes on
    /// loading, for when the open fails.
    pub(super) fn start_switch(&mut self, source: &OpenSource) -> bool {
        let Some(mut switch) = self.doc_session.switch.take() else { return false };
        let (OpenSource::Map(path) | OpenSource::Moved(path, _) | OpenSource::Recovery(_, Some(path))) = source else { return false };
        let Some(document) = self.doc_session.document.as_ref() else { return false };
        let Some(folder) = document.path.parent() else { return false };
        if !same_path(path, &switch.target) || !path.parent().is_some_and(|other| same_path(other, folder)) {
            return false;
        }
        switch.song = document.file.general("AudioFilename").and_then(|name| safe_child(folder, &name).ok());
        if switch.song.is_none() {
            return false;
        }
        self.doc_session.switch = Some(switch);
        self.halt();
        true
    }

    /// Stops without Return on Stop and without a jump that the timeline would follow.
    fn halt(&mut self) {
        self.jobs.pending_play_on_song = false;
        let position = self.position_ms();
        if let Some(playing) = &mut self.playback.simulated_playing {
            *playing = false;
        }
        if let Some(audio) = &self.playback.audio {
            audio.play(false);
        }
        self.playback.playback_start = position;
        self.playback.return_position = position;
    }

    /// Ends the switch as `opened` takes the place of the open difficulty. What the mapper did while
    /// it loaded counts: the position is the one of now.
    pub(super) fn take_passage(&mut self, opened: &Path, song: Option<&Path>) -> Option<Passage> {
        let switch = self.doc_session.switch.take()?;
        if !same_path(opened, &switch.target) || !switch.song.as_deref().zip(song).is_some_and(|(old, new)| same_path(old, new)) {
            return None;
        }
        self.halt();
        Some(Passage { position_ms: self.position_ms(), view: switch.view, song_ms: self.duration_ms() })
    }

    /// The song has to be loading already: until it is there, its known length bounds the position.
    pub(super) fn land_on(&mut self, passage: Passage) {
        self.jobs.switched_song_ms = Some(passage.song_ms);
        let (start, zoom) = passage.view;
        if zoom.is_finite() {
            self.editor_view.zoom = zoom.clamp(MIN_ZOOM, 20.0);
        }
        self.set_view_start(start.clamp(-1000.0, passage.song_ms.max(600_000.0) * 10.0));
        self.set_playback_position(passage.position_ms);
        self.playback.return_position = self.playback.playback_start;
    }

    /// The song is there, or it will not come: a passage past its end moves to the end.
    pub(crate) fn switched_song_settled(&mut self) {
        let duration = self.duration_ms();
        if self.jobs.switched_song_ms.take().is_some() && self.position_ms() > duration {
            self.set_playback_position(duration);
        }
    }

    /// The length of the song that loads, known from the difficulty before.
    pub(crate) fn loading_song_ms(&self) -> f64 {
        self.jobs.switched_song_ms.filter(|_| self.jobs.song_loading).unwrap_or(0.0)
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}
