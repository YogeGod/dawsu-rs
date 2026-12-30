use crate::{
    draft::{self, Entry, Store},
    *,
};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
mod actions;
mod document;
#[cfg(test)]
mod draft_conflict_tests;
mod drums;
mod job;
mod meter;
mod retime;
mod save;
#[cfg(test)]
pub(crate) mod tests;
pub use document::Document;
pub use drums::DrumStatus;
use job::Job;

struct Loaded {
    source: Source,
    waveform: WaveLevels,
    // Same audio (including another map folder) reuses the current lease.
    store: Option<Arc<Store>>,
    preference: f64,
}

enum Incoming {
    Demo,
    Song(Box<Loaded>),
}

// pamuso takes the first path set in this process. Multiple test sessions can
// have different draft folders, but all parsers must prepare that same path.
static PAMUSO: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

struct UndoState {
    entry: Entry,
    cursor: Option<(f64, f64)>,
}

pub struct Session {
    pub song: Option<Document>,
    pub player: Player,
    pub message: String,
    pub shift_ms: f64,
    pub error: Option<String>,
    root: PathBuf,
    window: Option<Job<draft::WindowLease>>,
    lease: Option<draft::WindowLease>,
    queued: Option<PathBuf>,
    loading: Option<Job<Loaded>>,
    incoming: Option<Incoming>,
    analyzing: Option<Job<Analysis>>,
    retime: retime::Preview,
    meter_preview: Option<retime::Transport>,
    drums: drums::Drums,
    needs_analysis: bool,
    auto_apply: bool,
    store: Option<Arc<Store>>,
    dirty: bool,
    save_failure: Option<String>,
    shift_dirty: bool,
    preferred: Option<f64>,
    last_save: Option<Instant>,
    writing: Option<Job<save::Saved>>,
    export_job: Option<Job<PathBuf>>,
    undo: Vec<UndoState>,
    redo: Vec<UndoState>,
    baseline: Vec<Line>,
    draft_conflict: bool,
    revision: u64,
    range: Option<(f64, f64)>,
    taps: Vec<f64>,
    tap_clock: (u64, u64, bool, f64),
}

impl Session {
    pub fn new(data_dir: PathBuf) -> Self {
        let mut s = Self::with_player(data_dir, Player::new());
        s.drums.editor = drums::editor_root(&s.root, |key| std::env::var_os(key).map(PathBuf::from));
        let root = s.root.clone();
        s.window = Some(Job::start(move |_| draft::window(&root)));
        s
    }
    pub fn silent(data_dir: PathBuf) -> Self {
        Self::with_player(data_dir, Player::silent())
    }
    fn with_player(root: PathBuf, player: Player) -> Self {
        let folder = PAMUSO.get_or_init(|| root.join("pamuso"));
        dawsu_osu_format::set_temp_folder(folder.clone());
        Self {
            song: None,
            player,
            message: "Open a song or map, or try the example.".into(),
            shift_ms: DEFAULT_SHIFT_MS,
            error: None,
            root,
            window: None,
            lease: None,
            queued: None,
            loading: None,
            incoming: None,
            analyzing: None,
            retime: Default::default(),
            meter_preview: None,
            drums: Default::default(),
            needs_analysis: false,
            auto_apply: false,
            store: None,
            dirty: false,
            save_failure: None,
            shift_dirty: false,
            preferred: None,
            last_save: None,
            writing: None,
            export_job: None,
            undo: vec![],
            redo: vec![],
            baseline: vec![],
            draft_conflict: false,
            revision: 0,
            range: None,
            taps: vec![],
            tap_clock: (0, 0, false, 1.),
        }
    }

    pub fn open(&mut self, path: PathBuf) {
        self.stop_meter_preview();
        self.cancel_retime();
        self.cancel_open();
        self.queued = Some(path);
        self.error = None;
        self.message = "Opening…".into();
        self.start_load();
    }
    fn start_load(&mut self) {
        if self.loading.is_some() {
            return;
        }
        let Some(path) = self.queued.take() else { return };
        let root = self.root.clone();
        let current = self.song.as_ref().map(|d| d.source.audio_hash.clone());
        self.loading = Some(Job::start(move |signal| {
            std::fs::create_dir_all(PAMUSO.get().expect("initialized by Session")).map_err(|e| format!("Cannot prepare the map reader: {e}"))?;
            let source = source::load(&path, &|| signal.cancelled())?;
            signal.progress(0.55);
            let store = if current.as_ref() == Some(&source.audio_hash) { None } else { Some(Arc::new(Store::open(&root, &source.audio_hash)?)) };
            if signal.cancelled() {
                return Err(dawsu_timing::CANCELLED.into());
            }
            let clip = &source.clip;
            let waveform = WaveLevels::from_samples(&clip.samples, clip.channels, clip.sample_rate);
            signal.progress(0.95);
            let preference = draft::preference(&root)?;
            Ok(Loaded { source, waveform, store, preference })
        }));
    }
    fn cancel_open(&mut self) {
        self.incoming = None;
        self.queued = None;
        if let Some(job) = &self.loading {
            job.cancel()
        }
    }
    pub fn cancel(&mut self) {
        self.stop_meter_preview();
        self.cancel_retime();
        if self.opening() {
            self.cancel_open()
        } else {
            self.needs_analysis = false;
            if let Some(job) = &self.analyzing {
                job.cancel()
            }
        }
        self.message = "Cancelled. Your current timing is unchanged.".into();
    }
    pub fn demo(&mut self) {
        self.stop_meter_preview();
        self.cancel_retime();
        self.cancel_open();
        self.error = None;
        self.incoming = Some(Incoming::Demo);
        self.switch_when_saved();
    }

    fn opening(&self) -> bool {
        self.queued.is_some() || self.incoming.is_some() || self.loading.as_ref().is_some_and(|j| !j.cancelled())
    }
    pub fn progress(&self) -> Option<(String, f32)> {
        if self.incoming.is_some() {
            return Some(("Saving your work".into(), 0.98));
        }
        if self.opening() {
            return Some(("Opening song".into(), self.loading.as_ref().filter(|j| !j.cancelled()).map_or(0.01, Job::fraction)));
        }
        if self.needs_analysis {
            return Some(("Finding beats".into(), 0.));
        }
        self.analyzing.as_ref().filter(|j| !j.cancelled()).map(|j| ("Finding beats".into(), j.fraction()))
    }

    pub fn poll(&mut self) {
        self.player.poll();
        if self.previewing_meter() && !self.player.is_playing() {
            self.stop_meter_preview();
        }
        self.sync_tap_clock();
        if let Some(result) = Job::take(&mut self.window, false) {
            match result {
                Ok(lease) => self.lease = Some(lease),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(result) = Job::take(&mut self.loading, false) {
            match result {
                Ok(loaded) => self.incoming = Some(Incoming::Song(Box::new(loaded))),
                Err(e) => {
                    self.error = Some(e);
                    self.message = "Could not open that song.".into()
                }
            }
        }
        self.start_load();
        self.poll_writes();
        self.switch_when_saved();
        if let Some(result) = Job::take(&mut self.analyzing, false) {
            match result {
                Ok(found) => self.analyzed(found),
                Err(e) => self.error = Some(e),
            }
        }
        self.start_analysis();
        self.poll_retime();
        self.poll_drums();
    }

    fn switch_when_saved(&mut self) {
        if self.incoming.is_none() {
            return;
        }
        if let Some(reason) = self.save_failure.clone() {
            self.cancel_open();
            self.error = Some(reason);
            return;
        }
        self.start_save(true);
        if self.dirty || self.writing.is_some() {
            return;
        }
        let incoming = self.incoming.take().unwrap();
        let mut draft_conflict = false;
        let (mut doc, store, shift, baseline, message, auto) = match incoming {
            Incoming::Demo => (
                Document::demo(),
                None,
                self.preferred.unwrap_or(DEFAULT_SHIFT_MS),
                vec![],
                "Try moving a beat or checking the tempo change.".to_owned(),
                false,
            ),
            Incoming::Song(loaded) => {
                let Loaded { mut source, waveform, store, preference } = *loaded;
                let Some(store) = store.or_else(|| self.store.clone()) else {
                    self.error = Some("The song lock was lost. Open the song again.".into());
                    return;
                };
                // A converted copy can share the original's audio and folder. Prefer its
                // own draft even after taking the map has cleared the local pattern.
                let specific = source.map_path.as_ref().map(|path| {
                    let hash = Sha256::new().chain_update(b"difficulty\0").chain_update(path.as_os_str().as_encoded_bytes());
                    format!("{:x}", hash.finalize())
                });
                let own = specific.as_deref().and_then(|key| store.get(key));
                let (sheet, track, click_setup, shift, baseline, message, auto) = if let Some(entry) = own.or_else(|| store.get(&source.map_key)) {
                    // Older builds saved the untouched waiting sheet when only the shift changed.
                    let auto = source.map_lines.is_empty() && entry.baseline.is_empty() && entry.sheet == Sheet::new(vec![]);
                    draft_conflict = source.map_path.is_some()
                        && !source.map_lines.is_empty()
                        && entry.baseline != source.map_lines
                        && entry.sheet.lines != source::to_sound(&source.map_lines, entry.shift_ms);
                    // Resolve the save destination now, without writing on open.
                    if let Some(key) = specific
                        && (own.is_some() || (draft_conflict && (!entry.track.is_empty() || !entry.click_setup.is_default())))
                    {
                        source.map_key = key;
                    }
                    let msg = if auto {
                        "Finding the beat. You can already play or edit."
                    } else if draft_conflict && !entry.track.is_empty() {
                        "Map timing changed. Kept your draft and local pattern."
                    } else if draft_conflict {
                        "Map timing changed. Kept your draft. Choose Use map timing to take the new lines."
                    } else {
                        "Restored your timing."
                    };
                    (entry.sheet.clone(), entry.track.clone(), entry.click_setup, entry.shift_ms, entry.baseline.clone(), msg, auto)
                } else {
                    let shift = self.preferred.unwrap_or(preference);
                    let auto = source.map_lines.is_empty();
                    let sheet = Sheet::new(source::to_sound(&source.map_lines, shift));
                    if let Err(e) = sheet.validate() {
                        self.error = Some(e);
                        return;
                    }
                    (
                        sheet,
                        MeterTrack::default(),
                        // Only the click sounds carry over from bare audio with this exact hash.
                        store.get("song").map(|entry| entry.click_setup).unwrap_or_default(),
                        shift,
                        source.map_lines.clone(),
                        if auto { "Finding the beat. You can already play or edit." } else { "Using the map’s timing." },
                        auto,
                    )
                };
                (Document::build(source, waveform, sheet, track, click_setup, Analysis::default(), false), Some(store), shift, baseline, message.into(), auto)
            }
        };
        if let Some(job) = &self.analyzing {
            job.cancel()
        }
        self.cancel_drums();
        self.needs_analysis = !doc.is_demo;
        self.auto_apply = auto;
        self.revision += 1;
        doc.revision = self.revision;
        self.player.load(doc.source.clip.clone(), &doc.beats);
        doc.sync_clicks(&mut self.player);
        self.song = Some(doc);
        self.store = store;
        self.last_save = None;
        self.shift_dirty = false;
        self.shift_ms = shift;
        self.baseline = baseline;
        self.draft_conflict = draft_conflict;
        self.message = message;
        self.range = None;
        self.taps.clear();
        self.undo.clear();
        self.redo.clear();
    }
    fn start_analysis(&mut self) {
        if !self.needs_analysis || self.analyzing.is_some() {
            return;
        }
        self.needs_analysis = false;
        let clip = self.song.as_ref().unwrap().source.clip.clone();
        self.analyzing = Some(Job::start(move |signal| {
            dawsu_timing::analyze(&clip.samples, clip.channels, clip.sample_rate, &|| signal.cancelled(), &|p| signal.progress(p))
        }));
    }
    fn analyzed(&mut self, found: Analysis) {
        let Some(doc) = self.song.as_mut() else { return };
        doc.analysis = found;
        if !self.auto_apply {
            // Only the checks depend on this result. Preserve the active preview and loop.
            doc.checks = doc.sheet.checks(&doc.analysis, doc.duration_ms);
            self.revision += 1;
            doc.revision = self.revision;
            return;
        }
        let sheet = Sheet::new(doc.analysis.lines.clone());
        if let Err(e) = sheet.validate() {
            self.error = Some(e)
        } else {
            if !sheet.lines.is_empty() {
                // Shift, meter and sound edits can precede detection. Keep their individual
                // settings, but never restore the waiting sheet.
                for entry in self.undo.iter_mut().chain(&mut self.redo) {
                    entry.entry.sheet.clone_from(&sheet);
                }
                self.dirty =
                    self.store.as_ref().is_some_and(|store| !self.undo.is_empty() || !self.redo.is_empty() || store.get(&doc.source.map_key).is_some());
                self.auto_apply = false;
            }
            doc.sheet = sheet;
            self.message =
                if doc.sheet.lines.is_empty() { "No clear beat. Tap the tempo or set beat 1." } else { "Listen to the click and check the count." }.into();
        }
        self.rebuild(true);
    }
    fn rebuild(&mut self, grid_or_analysis_changed: bool) {
        self.stop_meter_preview();
        let Some(doc) = self.song.as_mut() else { return };
        self.revision += 1;
        doc.revision = self.revision;
        if grid_or_analysis_changed {
            doc.rebuild();
        } else {
            doc.recount();
        }
        doc.sync_clicks(&mut self.player);
        if self.range.is_some() {
            self.loop_bar(true)
        }
    }
}
