//! Thin `Application` session/job wiring for optional local CPU drum stem separation (`dawsu-stems`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum StemSeparationJobState {
    #[default]
    Idle,
    #[serde(rename_all = "camelCase")]
    DownloadingRuntime {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    DownloadingModel {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Separating {
        chunk: usize,
        total_chunks: usize,
    },
    #[serde(rename_all = "camelCase")]
    Done {
        stem_path: String,
    },
    Cancelled,
    #[serde(rename_all = "camelCase")]
    Failed {
        message: String,
    },
}

/// Whether this build includes local AI drum stem separation (`dawsu-stems`).
pub const STEM_SEPARATION_SUPPORTED: bool = cfg!(feature = "stem-separation");

impl StemSeparationJobState {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::DownloadingRuntime { .. } | Self::DownloadingModel { .. } | Self::Separating { .. })
    }

    /// Fractional progress in `0.0..=1.0` for running states with a known total, else `None`.
    pub fn progress_fraction(&self) -> Option<f32> {
        match *self {
            Self::DownloadingRuntime { downloaded_bytes, total_bytes } | Self::DownloadingModel { downloaded_bytes, total_bytes } => {
                let total = total_bytes.filter(|&t| t > 0)?;
                Some((downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0))
            }
            Self::Separating { chunk, total_chunks } if total_chunks > 0 => Some(((chunk.saturating_sub(1)) as f32 / total_chunks as f32).clamp(0.0, 0.99)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StemSeparationStartOptions {
    #[serde(default)]
    pub force_rerun: bool,
    #[serde(default)]
    pub custom_model_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StemSeparationStatus {
    pub job: StemSeparationJobState,
    pub model_ready: bool,
    pub runtime_ready: bool,
    pub model_size_bytes: Option<u64>,
    pub cached_stem_path: Option<String>,
    pub song_loaded: bool,
    pub song_name: Option<String>,
    pub active_stem_loaded: bool,
    pub active_stem_monitoring: bool,
    /// Pinned sizes of the runtime and model parts not on disk yet: what "Separate drums" downloads.
    pub download_bytes_needed: u64,
    /// Whether the current job was started for the song that is open now.
    pub job_matches_open_song: bool,
}

#[cfg(feature = "stem-separation")]
mod enabled {
    use super::{StemSeparationJobState, StemSeparationStartOptions, StemSeparationStatus};
    use crate::Application;
    use dawsu_audio::AudioClip;
    pub use dawsu_stems::{
        CHUNK_SAMPLES, DEFAULT_MODEL_FILENAME, DEFAULT_MODEL_SHA256, DEFAULT_MODEL_SIZE, DEFAULT_MODEL_URL, HOP_SAMPLES, ORT_PACKAGE_SHA256, ORT_PACKAGE_SIZE,
        ORT_PACKAGE_URL, ORT_RELEASE_VERSION, TARGET_SAMPLE_RATE, chunk_starts, default_model_path, file_matches_sha256, file_sha256_hex,
        find_onnxruntime_library, models_dir, onnxruntime_lib_filename, resample_stereo_linear, separate_stereo_chunks, stem_cache_path, stems_dir,
        write_stereo_wav_atomic,
    };
    use dawsu_stems::{download_file_atomic, ensure_onnxruntime_library, run_htdemucs_onnx};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// Extracts planar stereo `(left, right)` from an interleaved `AudioClip` and resamples to 44,100 Hz.
    pub fn audio_clip_to_stereo_44100(clip: &AudioClip) -> (Vec<f32>, Vec<f32>) {
        dawsu_stems::interleaved_to_stereo_44100(&clip.samples, clip.channels, clip.sample_rate)
    }

    #[derive(Debug)]
    struct SharedJob {
        state: Mutex<StemSeparationJobState>,
        cancel: Arc<AtomicBool>,
        generation: u64,
        song_path: Option<PathBuf>,
        /// Pure in-memory `(mapset_dir, AudioFilename)` key for zero-I/O 60 Hz UI progress checks.
        song_key: Option<(PathBuf, String)>,
    }

    #[derive(Debug, Clone)]
    struct CachedSongHash {
        path: PathBuf,
        len: u64,
        modified: Option<std::time::SystemTime>,
        sha256: String,
    }

    #[derive(Debug, Default)]
    pub(crate) struct StemSeparationManager {
        active: Option<Arc<SharedJob>>,
        generation: u64,
        applied_generation: u64,
        cached_song_hash: Mutex<Option<CachedSongHash>>,
    }

    impl StemSeparationManager {
        fn song_sha256_hex(&self, song_path: &Path) -> Result<String, String> {
            let meta = fs::metadata(song_path).map_err(|e| format!("Could not read song metadata for stem cache key: {e}"))?;
            let len = meta.len();
            let modified = meta.modified().ok();
            if let Some(mtime) = modified {
                let guard = self.cached_song_hash.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = guard.as_ref()
                    && entry.path == song_path
                    && entry.len == len
                    && entry.modified == Some(mtime)
                {
                    return Ok(entry.sha256.clone());
                }
            }
            let sha256 = file_sha256_hex(song_path)?;
            if let Some(mtime) = modified {
                let mut guard = self.cached_song_hash.lock().unwrap_or_else(|e| e.into_inner());
                *guard = Some(CachedSongHash { path: song_path.to_path_buf(), len, modified: Some(mtime), sha256: sha256.clone() });
            }
            Ok(sha256)
        }

        fn current_state(&self) -> StemSeparationJobState {
            match &self.active {
                Some(job) => job.state.lock().map(|g| g.clone()).unwrap_or(StemSeparationJobState::Idle),
                None => StemSeparationJobState::Idle,
            }
        }

        pub(crate) fn is_running(&self) -> bool {
            self.current_state().is_running()
        }

        pub fn cancel(&mut self) {
            if let Some(job) = &self.active {
                job.cancel.store(true, Ordering::SeqCst);
                if let Ok(mut guard) = job.state.lock()
                    && guard.is_running()
                {
                    *guard = StemSeparationJobState::Cancelled;
                }
            }
        }

        /// Cheap check for `poll()`: a job has finished and nobody has applied it yet.
        fn has_unapplied_done(&self) -> bool {
            self.active.as_ref().is_some_and(|job| {
                job.generation != self.applied_generation && job.state.lock().is_ok_and(|state| matches!(*state, StemSeparationJobState::Done { .. }))
            })
        }

        fn take_unapplied_done(&mut self, current_song: Option<&Path>) -> Option<PathBuf> {
            let job = self.active.as_ref()?;
            if job.generation == self.applied_generation {
                return None;
            }
            let state = job.state.lock().ok()?.clone();
            if let StemSeparationJobState::Done { stem_path } = state {
                // Settled either way: a stem for another song stays in the cache ("Load cached
                // drums" there) and is not looked at again every poll.
                self.applied_generation = job.generation;
                let same_song = job.song_path.is_some() && job.song_path.as_deref() == current_song;
                same_song.then(|| PathBuf::from(stem_path))
            } else {
                None
            }
        }
    }

    fn set_job_state(job: &SharedJob, state: StemSeparationJobState) {
        if let Ok(mut guard) = job.state.lock() {
            *guard = state;
        }
    }

    impl Application {
        /// Pure in-memory key for the open difficulty's song (`(mapset_dir, AudioFilename)`).
        /// Performs zero filesystem I/O so it is safe to call from 60 Hz UI draw loops.
        fn open_song_key(&self) -> Option<(PathBuf, String)> {
            let document = self.doc_session.document.as_ref()?;
            let folder = document.path.parent()?.to_path_buf();
            let name = document.file.general("AudioFilename")?;
            Some((folder, name))
        }

        fn open_song_path(&self) -> Option<PathBuf> {
            let document = self.doc_session.document.as_ref()?;
            let folder = document.path.parent()?;
            let name = document.file.general("AudioFilename")?;
            crate::safe_child(folder, &name).ok()
        }

        /// Zero-disk-I/O read-only snapshot of an actively running stem separation job for the
        /// currently open song. Returns `None` when idle, done, cancelled, failed, or running for
        /// a different song. Safe to call every frame from the 60 Hz UI thread.
        pub fn stem_separation_job_progress(&self) -> Option<(StemSeparationJobState, Option<f32>)> {
            let job = self.plugins.stem_separation.active.as_ref()?;
            let current_key = self.open_song_key()?;
            if job.song_key.as_ref() != Some(&current_key) {
                return None;
            }
            let state = job.state.lock().ok()?.clone();
            if !state.is_running() {
                return None;
            }
            let fraction = state.progress_fraction();
            Some((state, fraction))
        }

        fn cached_stem_for_open_song(&self) -> Option<PathBuf> {
            let song_path = self.open_song_path()?;
            let hash = self.plugins.stem_separation.song_sha256_hex(&song_path).ok()?;
            let cached = stem_cache_path(&self.shell.data_root, &hash);
            if cached.is_file() { Some(cached) } else { None }
        }

        fn build_stem_separation_status(&self) -> StemSeparationStatus {
            let model_path = default_model_path(&self.shell.data_root);
            let model_meta = fs::metadata(&model_path).ok();
            // Size only: the full SHA-256 check runs before the model is used, not on every poll.
            let model_ready = model_meta.as_ref().is_some_and(|m| m.is_file() && m.len() == DEFAULT_MODEL_SIZE);
            let model_size_bytes = model_meta.filter(|m| m.is_file()).map(|m| m.len());
            let runtime_ready = find_onnxruntime_library(&self.shell.data_root, false).is_some();
            let song_path = self.open_song_path();
            let song_name = song_path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
            let cached_stem_path = self.cached_stem_for_open_song().map(|p| p.to_string_lossy().into_owned());
            let download_bytes_needed = if runtime_ready { 0 } else { ORT_PACKAGE_SIZE } + if model_ready { 0 } else { DEFAULT_MODEL_SIZE };
            let job_matches_open_song = self
                .plugins
                .stem_separation
                .active
                .as_ref()
                .and_then(|job| job.song_path.as_deref())
                .is_some_and(|job_song| song_path.as_deref() == Some(job_song));

            StemSeparationStatus {
                job: self.plugins.stem_separation.current_state(),
                model_ready,
                runtime_ready,
                model_size_bytes,
                cached_stem_path,
                song_loaded: self.playback.song.is_some(),
                song_name,
                // A stem still decoding counts: the dialog offers "Separate again", not "Load cached drums".
                active_stem_loaded: self.has_drum_stem() || self.playback.drum_stem_loading,
                active_stem_monitoring: self.is_monitoring_stem(),
                download_bytes_needed,
                job_matches_open_song,
            }
        }

        /// Called from `poll()`: the first time a finished job is seen for the open song, its stem
        /// loads into the Song ↔ Stem monitor (`T`), whether or not the dialog is still asking.
        pub(crate) fn poll_stem_separation(&mut self) {
            if !self.plugins.stem_separation.has_unapplied_done() {
                return;
            }
            let current_song = self.open_song_path();
            if let Some(stem_path) = self.plugins.stem_separation.take_unapplied_done(current_song.as_deref()) {
                self.load_drum_stem(stem_path);
            }
        }

        /// Returns the current stem separation status, applying a finished job first.
        pub fn stem_separation_status(&mut self) -> StemSeparationStatus {
            self.poll_stem_separation();
            self.build_stem_separation_status()
        }

        /// Starts background on-demand drum stem separation for the currently open song.
        pub fn stem_separation_start(&mut self, options: StemSeparationStartOptions) -> Result<StemSeparationStatus, String> {
            if self.plugins.stem_separation.is_running() {
                return Ok(self.build_stem_separation_status());
            }
            let song_path = self.open_song_path().ok_or_else(|| "Open a map with a song first.".to_string())?;
            let song_clip = self.playback.song.clone().ok_or_else(|| "Wait for the song audio to finish loading first.".to_string())?;

            let song_hash = self.plugins.stem_separation.song_sha256_hex(&song_path)?;
            let out_stem_path = stem_cache_path(&self.shell.data_root, &song_hash);

            let song_key = self.open_song_key();
            if !options.force_rerun && out_stem_path.is_file() {
                self.plugins.stem_separation.generation += 1;
                let generation = self.plugins.stem_separation.generation;
                self.plugins.stem_separation.applied_generation = generation;
                self.plugins.stem_separation.active = Some(Arc::new(SharedJob {
                    state: Mutex::new(StemSeparationJobState::Done { stem_path: out_stem_path.to_string_lossy().into_owned() }),
                    cancel: Arc::new(AtomicBool::new(false)),
                    generation,
                    song_path: Some(song_path),
                    song_key,
                }));
                self.load_drum_stem(out_stem_path);
                return Ok(self.build_stem_separation_status());
            }

            let custom_model = options.custom_model_path.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from);
            if let Some(ref custom) = custom_model
                && !custom.is_file()
            {
                return Err(format!("Model file not found: {}", custom.display()));
            }

            self.plugins.stem_separation.generation += 1;
            let generation = self.plugins.stem_separation.generation;
            let cancel = Arc::new(AtomicBool::new(false));
            let job = Arc::new(SharedJob {
                // No total yet: the dialog shows a moving bar, not 0%, while the runtime is looked up.
                state: Mutex::new(StemSeparationJobState::DownloadingRuntime { downloaded_bytes: 0, total_bytes: None }),
                cancel: cancel.clone(),
                generation,
                song_path: Some(song_path),
                song_key,
            });
            self.plugins.stem_separation.active = Some(job.clone());

            let data_root = self.shell.data_root.clone();
            std::thread::Builder::new()
                .name("dawsu-stem-separation".into())
                .spawn(move || {
                    let run_result = (|| -> Result<PathBuf, String> {
                        // 1. Ensure ONNX Runtime dynamic library is present.
                        let runtime_lib = ensure_onnxruntime_library(&data_root, &cancel, |downloaded_bytes, total_bytes| {
                            set_job_state(&job, StemSeparationJobState::DownloadingRuntime { downloaded_bytes, total_bytes });
                        })?;
                        if cancel.load(Ordering::SeqCst) {
                            return Err("Cancelled".into());
                        }

                        // 2. Ensure HT-Demucs ONNX model is present.
                        let model_path = match custom_model {
                            Some(p) => p,
                            None => {
                                let default_path = default_model_path(&data_root);
                                // A cached model is used only when it is the pinned file; an older
                                // unchecked or damaged download is fetched again.
                                if !file_matches_sha256(&default_path, DEFAULT_MODEL_SHA256) {
                                    set_job_state(&job, StemSeparationJobState::DownloadingModel { downloaded_bytes: 0, total_bytes: None });
                                    download_file_atomic(
                                        DEFAULT_MODEL_URL,
                                        &default_path,
                                        (DEFAULT_MODEL_SHA256, DEFAULT_MODEL_SIZE),
                                        &cancel,
                                        |downloaded_bytes, total_bytes| {
                                            set_job_state(&job, StemSeparationJobState::DownloadingModel { downloaded_bytes, total_bytes });
                                        },
                                    )?;
                                }
                                default_path
                            }
                        };
                        if cancel.load(Ordering::SeqCst) {
                            return Err("Cancelled".into());
                        }

                        // 3. Resample to 44,100 Hz stereo and run chunked ONNX inference.
                        let (left, right) = audio_clip_to_stereo_44100(&song_clip);
                        let total_chunks = chunk_starts(left.len(), CHUNK_SAMPLES, HOP_SAMPLES).len();
                        set_job_state(&job, StemSeparationJobState::Separating { chunk: 0, total_chunks });

                        let (drums_l, drums_r) = run_htdemucs_onnx(&runtime_lib, &model_path, &left, &right, &cancel, |chunk, total| {
                            set_job_state(&job, StemSeparationJobState::Separating { chunk, total_chunks: total });
                        })?;
                        if cancel.load(Ordering::SeqCst) {
                            return Err("Cancelled".into());
                        }

                        // 4. Atomically write the separated drums WAV to app-data cache.
                        write_stereo_wav_atomic(&out_stem_path, &drums_l, &drums_r, TARGET_SAMPLE_RATE)?;
                        Ok(out_stem_path)
                    })();

                    match run_result {
                        Ok(path) => set_job_state(&job, StemSeparationJobState::Done { stem_path: path.to_string_lossy().into_owned() }),
                        Err(_) if cancel.load(Ordering::SeqCst) => {
                            set_job_state(&job, StemSeparationJobState::Cancelled);
                        }
                        Err(message) => {
                            set_job_state(&job, StemSeparationJobState::Failed { message });
                        }
                    }
                })
                .map_err(|e| format!("Could not start stem separation thread: {e}"))?;

            Ok(self.build_stem_separation_status())
        }

        /// Cancels any active stem separation or model download job.
        pub fn stem_separation_cancel(&mut self) -> StemSeparationStatus {
            self.plugins.stem_separation.cancel();
            self.build_stem_separation_status()
        }

        /// Deletes the downloaded 166 MB HT-Demucs model file from `<app_data>/models/` to free disk space.
        pub fn stem_separation_delete_cache(&mut self) -> Result<StemSeparationStatus, String> {
            if self.plugins.stem_separation.is_running() {
                return Err("Cancel the running separation before removing the downloaded model.".into());
            }
            let model_path = default_model_path(&self.shell.data_root);
            if model_path.is_file() {
                fs::remove_file(&model_path).map_err(|e| format!("Could not remove downloaded model: {e}"))?;
            }
            Ok(self.build_stem_separation_status())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use dawsu_test_support::Scratch;
        use std::fs::File;

        #[test]
        fn status_and_cancel_state_transitions() {
            let mut mgr = StemSeparationManager::default();
            assert_eq!(mgr.current_state(), StemSeparationJobState::Idle);
            assert!(!mgr.is_running());

            let cancel = Arc::new(AtomicBool::new(false));
            let job = Arc::new(SharedJob {
                state: Mutex::new(StemSeparationJobState::Separating { chunk: 2, total_chunks: 10 }),
                cancel: cancel.clone(),
                generation: 1,
                song_path: None,
                song_key: None,
            });
            mgr.generation = 1;
            mgr.active = Some(job);
            assert!(mgr.is_running());

            mgr.cancel();
            assert!(cancel.load(Ordering::SeqCst));
            assert_eq!(mgr.current_state(), StemSeparationJobState::Cancelled);
            assert!(!mgr.is_running());

            // Mid-chunk cancellation stops separate_stereo_chunks cleanly
            let err = separate_stereo_chunks(&vec![0.0; 3000], &vec![0.0; 3000], 1000, 750, &cancel, |l, r, _, _| Ok((l.to_vec(), r.to_vec()))).unwrap_err();
            assert_eq!(err, "Cancelled");
        }

        #[test]
        fn song_sha256_cache_reuses_unchanged_file_and_invalidates_on_change() {
            let scratch = dawsu_test_support::Scratch::new("stem-song-hash-cache");
            let song = scratch.path("audio.mp3");
            fs::write(&song, b"first-version-of-song").unwrap();

            let mgr = StemSeparationManager::default();
            let h1 = mgr.song_sha256_hex(&song).unwrap();
            let h2 = mgr.song_sha256_hex(&song).unwrap();
            assert_eq!(h1, h2);
            assert_eq!(h1, file_sha256_hex(&song).unwrap());

            // Different size invalidates the cached hash immediately.
            fs::write(&song, b"second-longer-version-of-song-bytes").unwrap();
            let h3 = mgr.song_sha256_hex(&song).unwrap();
            assert_ne!(h1, h3);
            assert_eq!(h3, file_sha256_hex(&song).unwrap());
        }

        const READY: &str = "Drum stem ready. Press T to flip between Song and Drums.";

        fn tone(frames: usize, freq_hz: f32) -> Vec<f32> {
            (0..frames).map(|i| (2.0 * std::f32::consts::PI * freq_hz * i as f32 / 44_100.0).sin() * 0.5).collect()
        }

        /// A headless editor with `map.osu` and its decoded `song.wav` open, app data under the scratch.
        fn open_map_with_song(scratch: &Scratch) -> Application {
            let map = scratch.path("map.osu");
            fs::write(
                &map,
                b"osu file format v14\n[General]\nMode:0\nAudioFilename: song.wav\n[TimingPoints]\n0,500,4,1,1,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
            )
            .unwrap();
            let song = tone(44_100, 2000.0);
            write_stereo_wav_atomic(&scratch.path("song.wav"), &song, &song, TARGET_SAMPLE_RATE).unwrap();
            let data_root = scratch.path("data");
            let mut app = Application::headless();
            app.doc_session.project_root = Some(data_root.join("projects"));
            app.shell.data_root = data_root;
            app.request_open(map);
            wait_for(&mut app, |app| app.jobs.busy || app.jobs.song_loading);
            assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
            app
        }

        fn wait_for(app: &mut Application, still_waiting: impl Fn(&Application) -> bool) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while still_waiting(app) {
                app.poll();
                assert!(std::time::Instant::now() < deadline, "job timed out");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        /// What the separation thread leaves behind: a `Done` job nobody has applied yet.
        fn finish_job(app: &mut Application, song_path: Option<PathBuf>, stem_path: &Path) {
            app.plugins.stem_separation.generation += 1;
            let song_key = song_path.as_deref().and_then(|p| Some((p.parent()?.to_path_buf(), p.file_name()?.to_string_lossy().into_owned())));
            app.plugins.stem_separation.active = Some(Arc::new(SharedJob {
                state: Mutex::new(StemSeparationJobState::Done { stem_path: stem_path.to_string_lossy().into_owned() }),
                cancel: Arc::new(AtomicBool::new(false)),
                generation: app.plugins.stem_separation.generation,
                song_path,
                song_key,
            }));
        }

        #[test]
        fn stem_separation_job_progress_tracks_running_states_and_ignores_terminal_or_other_songs() {
            let scratch = Scratch::new("stem-job-progress");
            let mut app = open_map_with_song(&scratch);
            assert!(app.stem_separation_job_progress().is_none(), "idle returns None");

            let key = app.open_song_key();
            assert!(key.is_some());

            let set_state = |app: &mut Application, song_key: Option<(PathBuf, String)>, state: StemSeparationJobState| {
                app.plugins.stem_separation.generation += 1;
                app.plugins.stem_separation.active = Some(Arc::new(SharedJob {
                    state: Mutex::new(state),
                    cancel: Arc::new(AtomicBool::new(false)),
                    generation: app.plugins.stem_separation.generation,
                    song_path: None,
                    song_key,
                }));
            };

            set_state(&mut app, key.clone(), StemSeparationJobState::DownloadingModel { downloaded_bytes: 50, total_bytes: Some(200) });
            let (st, pct) = app.stem_separation_job_progress().expect("downloading progress");
            assert!(st.is_running());
            assert!((pct.unwrap() - 0.25).abs() < 1e-4);

            set_state(&mut app, key.clone(), StemSeparationJobState::Separating { chunk: 3, total_chunks: 4 });
            let (_, pct) = app.stem_separation_job_progress().expect("separating progress");
            assert!((pct.unwrap() - 0.5).abs() < 1e-4);

            set_state(&mut app, key.clone(), StemSeparationJobState::DownloadingRuntime { downloaded_bytes: 0, total_bytes: None });
            let (_, pct) = app.stem_separation_job_progress().expect("indeterminate download");
            assert!(pct.is_none());

            // Terminal states revert cleanly to None.
            for terminal in [
                StemSeparationJobState::Cancelled,
                StemSeparationJobState::Failed { message: "boom".into() },
                StemSeparationJobState::Done { stem_path: "drums.wav".into() },
            ] {
                set_state(&mut app, key.clone(), terminal);
                assert!(app.stem_separation_job_progress().is_none());
            }

            // Running job for a different song does not leak into the open map.
            set_state(&mut app, Some((scratch.path("other"), "other.wav".into())), StemSeparationJobState::Separating { chunk: 2, total_chunks: 4 });
            assert!(app.stem_separation_job_progress().is_none());
        }

        #[test]
        fn stem_separation_poll_loads_a_finished_job_for_the_open_song_without_a_status_call() {
            let scratch = Scratch::new("stem-poll-done");
            let mut app = open_map_with_song(&scratch);
            let drums = tone(88_200, 90.0);
            let stem = scratch.path("data").join("stems").join("abc-drums.wav");
            write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
            assert!(!app.build_stem_separation_status().job_matches_open_song, "no job yet");

            let song = app.open_song_path();
            assert!(song.is_some());
            finish_job(&mut app, song, &stem);
            assert!(app.build_stem_separation_status().job_matches_open_song);
            let revision = app.editor_view.view_revision;
            app.poll();
            assert!(app.editor_view.view_revision > revision);
            assert!(app.build_stem_separation_status().active_stem_loaded, "a loading stem counts as loaded");
            // A tiny WAV can finish decoding inside the same poll; otherwise it is still loading.
            if app.playback.drum_stem_loading {
                assert_eq!(app.shell.status, "Loading drum stem…");
            } else {
                assert!(app.has_drum_stem());
            }
            wait_for(&mut app, |app| app.playback.drum_stem_loading);
            assert!(app.has_drum_stem());
            assert_eq!(app.drum_stem_path(), Some(stem.as_path()));
            assert_eq!(app.shell.status, READY);

            // The job is applied once: the next poll does not load it again.
            let generation = app.playback.drum_stem_generation;
            app.poll();
            assert_eq!(app.playback.drum_stem_generation, generation);
            assert_eq!(app.shell.status, READY);
        }

        #[test]
        fn stem_separation_poll_leaves_a_job_for_another_song_alone() {
            let scratch = Scratch::new("stem-poll-other-song");
            let mut app = open_map_with_song(&scratch);
            let drums = tone(4_410, 90.0);
            let stem = scratch.path("other-drums.wav");
            write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
            finish_job(&mut app, Some(scratch.path("other.wav")), &stem);
            assert!(!app.build_stem_separation_status().job_matches_open_song);
            app.poll();
            assert!(!app.playback.drum_stem_loading);
            assert!(!app.has_drum_stem());
            assert_ne!(app.shell.status, "Loading drum stem…");
            // Settled once, so later polls do not resolve the song path again every tick.
            assert!(!app.plugins.stem_separation.has_unapplied_done());
        }

        #[test]
        fn stem_separation_status_counts_a_stem_still_decoding_as_loaded() {
            let scratch = Scratch::new("stem-status-loading");
            let mut app = open_map_with_song(&scratch);
            let drums = tone(4_410, 90.0);
            let stem = scratch.path("drums.wav");
            write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
            app.load_drum_stem(stem);
            // The decode result lands only on the next poll, so this is the "Load cached drums" answer.
            assert!(!app.has_drum_stem());
            assert!(app.build_stem_separation_status().active_stem_loaded);
        }

        #[test]
        fn stem_separation_poll_loads_nothing_when_the_open_map_has_no_song() {
            let scratch = Scratch::new("stem-poll-no-song");
            let mut app = open_map_with_song(&scratch);
            app.doc_session.document.as_mut().unwrap().path = scratch.path("elsewhere").join("map.osu");
            assert!(app.open_song_path().is_none());
            let drums = tone(4_410, 90.0);
            let stem = scratch.path("drums.wav");
            write_stereo_wav_atomic(&stem, &drums, &drums, TARGET_SAMPLE_RATE).unwrap();
            finish_job(&mut app, Some(scratch.path("song.wav")), &stem);
            app.poll();
            assert!(!app.playback.drum_stem_loading);
            assert!(!app.has_drum_stem());
        }

        #[test]
        fn stem_separation_downloading_runtime_serialises_its_progress() {
            let state = StemSeparationJobState::DownloadingRuntime { downloaded_bytes: 5, total_bytes: Some(ORT_PACKAGE_SIZE) };
            assert_eq!(
                serde_json::to_value(&state).unwrap(),
                serde_json::json!({ "state": "downloadingRuntime", "downloadedBytes": 5, "totalBytes": 121_402_697 }),
            );
            assert!(state.is_running());
        }

        #[test]
        fn stem_separation_status_counts_the_bytes_still_to_download() {
            if std::env::var_os("ORT_DYLIB_PATH").is_some() || dawsu_stems::onnxruntime_package_entry().is_err() {
                return; // An explicit user library, or no pinned build for this platform.
            }
            let scratch = Scratch::new("stem-download-bytes");
            let mut app = Application::headless();
            app.shell.data_root = scratch.path("app_data");
            assert_eq!(app.build_stem_separation_status().download_bytes_needed, 287_015_333);

            fs::create_dir_all(models_dir(&app.shell.data_root)).unwrap();
            let (_, _, runtime_size) = dawsu_stems::onnxruntime_package_entry().unwrap();
            File::create(models_dir(&app.shell.data_root).join(onnxruntime_lib_filename())).unwrap().set_len(runtime_size).unwrap();
            assert_eq!(app.build_stem_separation_status().download_bytes_needed, 165_612_636);

            File::create(default_model_path(&app.shell.data_root)).unwrap().set_len(DEFAULT_MODEL_SIZE).unwrap();
            assert_eq!(app.build_stem_separation_status().download_bytes_needed, 0);
        }
    }
}

#[cfg(feature = "stem-separation")]
pub(crate) use enabled::StemSeparationManager;
#[cfg(feature = "stem-separation")]
pub use enabled::*;

#[cfg(not(feature = "stem-separation"))]
mod disabled {
    use super::{StemSeparationJobState, StemSeparationStartOptions, StemSeparationStatus};
    use crate::Application;

    const STEM_SEPARATION_DISABLED_MESSAGE: &str = "Drum stem separation is not included in this build.";

    #[derive(Debug, Default)]
    pub(crate) struct StemSeparationManager {}

    impl StemSeparationManager {
        fn current_state(&self) -> StemSeparationJobState {
            StemSeparationJobState::Failed { message: STEM_SEPARATION_DISABLED_MESSAGE.into() }
        }

        pub(crate) fn is_running(&self) -> bool {
            false
        }
    }

    impl Application {
        /// Nothing to apply: this build never separates drums.
        pub(crate) fn poll_stem_separation(&mut self) {}

        /// Zero-I/O read-only stem separation progress: always `None` when disabled.
        pub fn stem_separation_job_progress(&self) -> Option<(StemSeparationJobState, Option<f32>)> {
            None
        }

        /// Returns stem separation status when built without the `stem-separation` feature.
        pub fn stem_separation_status(&mut self) -> StemSeparationStatus {
            StemSeparationStatus {
                job: self.plugins.stem_separation.current_state(),
                model_ready: false,
                runtime_ready: false,
                model_size_bytes: None,
                cached_stem_path: None,
                song_loaded: self.playback.song.is_some(),
                song_name: None,
                // A stem still decoding counts: the dialog offers "Separate again", not "Load cached drums".
                active_stem_loaded: self.has_drum_stem() || self.playback.drum_stem_loading,
                active_stem_monitoring: self.is_monitoring_stem(),
                download_bytes_needed: 0,
                job_matches_open_song: false,
            }
        }

        /// Returns a plain-English error because stem separation is disabled in this build.
        pub fn stem_separation_start(&mut self, _options: StemSeparationStartOptions) -> Result<StemSeparationStatus, String> {
            Err(STEM_SEPARATION_DISABLED_MESSAGE.into())
        }

        /// Returns the disabled stem separation status.
        pub fn stem_separation_cancel(&mut self) -> StemSeparationStatus {
            self.stem_separation_status()
        }

        /// Returns a plain-English error because stem separation is disabled in this build.
        pub fn stem_separation_delete_cache(&mut self) -> Result<StemSeparationStatus, String> {
            Err(STEM_SEPARATION_DISABLED_MESSAGE.into())
        }
    }
}

#[cfg(not(feature = "stem-separation"))]
pub(crate) use disabled::StemSeparationManager;
