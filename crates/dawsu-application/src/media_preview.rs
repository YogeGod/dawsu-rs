//! Non-blocking background preview decode, waveform outline generation, and `ListenOwner`
//! arbitration for the Media/Pool Previewer.

use crate::Application;
use crate::desktop_services::{PREVIEW_BARS, SampleOutline};
use crate::sample_watch;
use dawsu_audio::{AudioClip, AudioCodec, AudioFileMetadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

/// Files above 50 MB decode at most 60 seconds (`48 kHz`) for preview so multi-minute stems
/// cannot spike RAM while arrow-scrolling with Auto-play enabled.
const LARGE_PREVIEW_CAP_BYTES: u64 = 50 * 1024 * 1024;
const MAX_LARGE_PREVIEW_FRAMES: usize = 48_000 * 60;

/// Arbitrates exclusive ownership of `AudioEngine::listen` across features so Drum Detection and
/// Media Preview never clobber each other's playback or UI indicators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ListenOwner {
    #[default]
    None,
    DrumDetect,
    MediaPreview,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaPreviewSnapshot {
    pub key: String,
    pub label: String,
    pub outline: Option<SampleOutline>,
    pub metadata: Option<AudioFileMetadata>,
    pub loading: bool,
    pub playing: bool,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub error: Option<String>,
}

enum PreviewDecodeOutcome {
    Ready {
        generation: u64,
        path: PathBuf,
        stamp: Option<(u64, std::time::SystemTime)>,
        clip: Arc<AudioClip>,
        outline: SampleOutline,
        metadata: AudioFileMetadata,
    },
    Silent {
        generation: u64,
        outline: SampleOutline,
        metadata: AudioFileMetadata,
    },
    Error {
        generation: u64,
        message: String,
    },
    Cancelled,
}

struct PreviewJob {
    auto_play: bool,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<PreviewDecodeOutcome>,
}

impl Drop for PreviewJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct CachedPreviewClip {
    path: PathBuf,
    stamp: (u64, std::time::SystemTime),
    clip: Arc<AudioClip>,
    metadata: AudioFileMetadata,
}

#[derive(Default)]
pub(crate) struct MediaPreviewState {
    generation: u64,
    active_key: Option<String>,
    label: String,
    outline: Option<SampleOutline>,
    metadata: Option<AudioFileMetadata>,
    cached_file_clip: Option<CachedPreviewClip>,
    active_clip: Option<Arc<AudioClip>>,
    error: Option<String>,
    job: Option<PreviewJob>,
    headless_playback: Option<(Instant, f64)>,
}

impl MediaPreviewState {
    pub(crate) fn cancel_pending_job(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.job = None;
    }

    pub(crate) fn has_active_work(&self, owner: ListenOwner) -> bool {
        self.job.is_some()
            || (owner == ListenOwner::MediaPreview && self.headless_playback.is_some())
    }
}

impl Application {
    /// Requests preview outline (and optional playback) for an already-loaded mapset lane.
    pub fn request_media_preview_lane(
        &mut self,
        key: String,
        label: String,
        lane_row: usize,
        metadata: Option<AudioFileMetadata>,
        auto_play: bool,
    ) {
        self.media_preview.cancel_pending_job();
        self.media_preview.active_key = Some(key);
        self.media_preview.label = label;
        self.media_preview.error = None;

        let clip = self
            .document()
            .and_then(|d| d.composer.lanes.get(lane_row))
            .and_then(|lane| self.clip_for_lane(lane))
            .cloned();

        let Some(clip) = clip else {
            self.media_preview.outline = None;
            self.media_preview.metadata = metadata;
            self.media_preview.active_clip = None;
            self.stop_media_preview();
            self.bump_view_revision();
            return;
        };

        let ms = clip.duration_ms();
        let peaks = clip.peaks(PREVIEW_BARS);
        self.media_preview.outline = Some(SampleOutline { ms, peaks });
        self.media_preview.metadata = Some(metadata.unwrap_or(AudioFileMetadata {
            duration_ms: ms,
            sample_rate: clip.sample_rate,
            channels: u16::try_from(clip.channels).unwrap_or(u16::MAX),
            bit_depth: None,
            codec: AudioCodec::Wav,
        }));
        self.media_preview.active_clip = Some(clip.clone());

        if auto_play && ms > 0.0 {
            self.start_media_preview_clip(clip);
        } else {
            self.stop_media_preview();
        }
        self.bump_view_revision();
    }

    /// Requests non-blocking background preview decode (and optional playback) for an audio file.
    pub fn request_media_preview_file(
        &mut self,
        key: String,
        label: String,
        path: PathBuf,
        metadata: Option<AudioFileMetadata>,
        auto_play: bool,
    ) {
        self.media_preview.cancel_pending_job();
        let gen_id = self.media_preview.generation;
        self.media_preview.active_key = Some(key);
        self.media_preview.label = label;
        self.media_preview.metadata = metadata;
        self.media_preview.error = None;

        // Reuse the single cached clip if the file is unchanged on disk.
        let stamp = sample_watch::file_stamp(&path);
        if let (Some(live_stamp), Some(cached)) = (stamp, &self.media_preview.cached_file_clip)
            && cached.path == path
            && cached.stamp == live_stamp
        {
            let clip = Arc::clone(&cached.clip);
            let resolved_meta = metadata.unwrap_or(cached.metadata);
            let ms = resolved_meta.duration_ms.max(clip.duration_ms());
            let peaks = clip.peaks(PREVIEW_BARS);
            self.media_preview.outline = Some(SampleOutline { ms, peaks });
            self.media_preview.metadata = Some(resolved_meta);
            self.media_preview.active_clip = Some(Arc::clone(&clip));
            if auto_play && clip.duration_ms() > 0.0 {
                self.start_media_preview_clip(clip);
            } else {
                self.stop_media_preview();
            }
            self.bump_view_revision();
            return;
        }

        self.stop_media_preview();
        self.media_preview.outline = None;
        self.media_preview.active_clip = None;

        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        let spawn_result = std::thread::Builder::new()
            .name("dawsu-media-preview".into())
            .spawn(move || {
                let outcome = decode_preview_background(&path, gen_id, &worker_cancel);
                let _ = tx.send(outcome);
            });
        match spawn_result {
            Ok(_) => {
                self.media_preview.job = Some(PreviewJob {
                    auto_play,
                    cancel,
                    rx,
                });
            }
            Err(err) => {
                self.media_preview.error = Some(format!("Preview worker unavailable: {err}"));
            }
        }
        self.bump_view_revision();
    }

    /// Starts playback of the currently loaded preview clip, or stops it if already playing.
    pub fn toggle_media_preview_playback(&mut self) {
        if self.media_preview_playback().is_some() {
            self.stop_media_preview();
            return;
        }
        if let Some(clip) = self.media_preview.active_clip.clone()
            && clip.duration_ms() > 0.0
        {
            self.start_media_preview_clip(clip);
        }
    }

    /// Starts (or restarts) playback of the currently loaded preview clip.
    pub fn play_media_preview(&mut self) {
        if let Some(clip) = self.media_preview.active_clip.clone()
            && clip.duration_ms() > 0.0
        {
            self.start_media_preview_clip(clip);
        }
    }

    fn start_media_preview_clip(&mut self, clip: Arc<AudioClip>) {
        // Claim Listen ownership and cancel any pending drum-detect listen build.
        self.drum.listen_build = None;
        self.listen_owner = ListenOwner::MediaPreview;
        let dur_ms = clip.duration_ms().max(0.0);
        if let Some(audio) = &self.audio {
            self.media_preview.headless_playback = None;
            audio.listen(Some(clip));
        } else {
            self.media_preview.headless_playback = Some((Instant::now(), dur_ms));
        }
        self.bump_view_revision();
    }

    /// Stops Media Preview playback if Media Preview owns the active Listen slot.
    /// Never stops an unrelated Drum Detection listen session.
    pub fn stop_media_preview(&mut self) {
        self.media_preview.headless_playback = None;
        if self.listen_owner == ListenOwner::MediaPreview {
            self.listen_owner = ListenOwner::None;
            if let Some(audio) = &self.audio {
                audio.listen(None);
            }
            self.bump_view_revision();
        }
    }

    /// Cancels any in-flight preview decode and stops active Media Preview playback.
    pub fn cancel_media_preview(&mut self) {
        self.media_preview.cancel_pending_job();
        self.stop_media_preview();
    }

    /// Polls in-flight preview decode and reconciles finished preview playback.
    pub(crate) fn poll_media_preview(&mut self) {
        let received = match self.media_preview.job.as_ref() {
            Some(job) => match job.rx.try_recv() {
                Ok(outcome) => {
                    let auto_play = job.auto_play;
                    self.media_preview.job = None;
                    Some((outcome, auto_play))
                }
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.media_preview.job = None;
                    None
                }
            },
            None => None,
        };

        if let Some((outcome, auto_play)) = received {
            let current_gen = self.media_preview.generation;
            match outcome {
                PreviewDecodeOutcome::Ready {
                    generation,
                    path,
                    stamp,
                    clip,
                    outline,
                    metadata,
                } if generation == current_gen => {
                    self.media_preview.outline = Some(outline);
                    self.media_preview.metadata = Some(metadata);
                    self.media_preview.error = None;
                    self.media_preview.active_clip = Some(Arc::clone(&clip));
                    if let Some(stamp) = stamp {
                        self.media_preview.cached_file_clip = Some(CachedPreviewClip {
                            path,
                            stamp,
                            clip: Arc::clone(&clip),
                            metadata,
                        });
                    }
                    if auto_play && clip.duration_ms() > 0.0 {
                        self.start_media_preview_clip(clip);
                    }
                    self.bump_view_revision();
                }
                PreviewDecodeOutcome::Silent {
                    generation,
                    outline,
                    metadata,
                } if generation == current_gen => {
                    self.media_preview.outline = Some(outline);
                    self.media_preview.metadata = Some(metadata);
                    self.media_preview.active_clip = None;
                    self.media_preview.error = None;
                    self.bump_view_revision();
                }
                PreviewDecodeOutcome::Error {
                    generation,
                    message,
                } if generation == current_gen => {
                    self.media_preview.outline = None;
                    self.media_preview.active_clip = None;
                    self.media_preview.error = Some(message);
                    self.bump_view_revision();
                }
                _ => {}
            }
        }

        if self.listen_owner == ListenOwner::MediaPreview && self.media_preview_playback().is_none()
        {
            self.listen_owner = ListenOwner::None;
            self.media_preview.headless_playback = None;
            self.bump_view_revision();
        }
    }

    /// Returns `(position_ms, duration_ms)` while Media Preview is actively playing.
    pub fn media_preview_playback(&self) -> Option<(f64, f64)> {
        if self.listen_owner != ListenOwner::MediaPreview {
            return None;
        }
        if let Some(audio) = &self.audio {
            return audio.listen_progress();
        }
        let (started, dur_ms) = self.media_preview.headless_playback?;
        if dur_ms <= 0.0 {
            return None;
        }
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        (elapsed_ms < dur_ms).then_some((elapsed_ms, dur_ms))
    }

    /// Current snapshot of the Media Previewer for UI rendering.
    pub fn media_preview_snapshot(&self) -> Option<MediaPreviewSnapshot> {
        let key = self.media_preview.active_key.clone()?;
        let playback = self.media_preview_playback();
        let (playing, position_ms, duration_ms) = match playback {
            Some((pos, dur)) => (true, pos, dur),
            None => {
                let dur = self
                    .media_preview
                    .outline
                    .as_ref()
                    .map(|o| o.ms)
                    .or_else(|| self.media_preview.metadata.map(|m| m.duration_ms))
                    .unwrap_or(0.0);
                (false, 0.0, dur)
            }
        };
        Some(MediaPreviewSnapshot {
            key,
            label: self.media_preview.label.clone(),
            outline: self.media_preview.outline.clone(),
            metadata: self.media_preview.metadata,
            loading: self.media_preview.job.is_some(),
            playing,
            position_ms,
            duration_ms,
            error: self.media_preview.error.clone(),
        })
    }

    pub(crate) fn media_preview_has_active_work(&self) -> bool {
        self.media_preview.has_active_work(self.listen_owner)
            || (self.listen_owner == ListenOwner::MediaPreview
                && self
                    .audio
                    .as_ref()
                    .is_some_and(dawsu_audio::AudioEngine::is_listening))
    }

    pub(crate) fn can_stop_drum_listen(&self) -> bool {
        self.listen_owner == ListenOwner::DrumDetect
    }

    pub(crate) fn update_drum_listen_owner(&mut self, starting: bool) {
        if starting {
            self.listen_owner = ListenOwner::DrumDetect;
            self.media_preview.cancel_pending_job();
            self.media_preview.headless_playback = None;
        } else if self.listen_owner == ListenOwner::DrumDetect {
            self.listen_owner = ListenOwner::None;
        }
    }

    pub(crate) fn is_drum_listen_active(&self) -> bool {
        self.listen_owner == ListenOwner::DrumDetect
            && self
                .audio
                .as_ref()
                .is_some_and(dawsu_audio::AudioEngine::is_listening)
    }
}

fn decode_preview_background(
    path: &Path,
    generation: u64,
    cancel: &AtomicBool,
) -> PreviewDecodeOutcome {
    let stopped = || cancel.load(Ordering::Relaxed);
    if stopped() {
        return PreviewDecodeOutcome::Cancelled;
    }
    let meta = dawsu_audio::probe_metadata(path).ok();
    // 44-byte 0-frame silent WAVs are valid osu! samples that Symphonia rejects with "no samples".
    if let Some(m) = meta
        && m.codec == AudioCodec::Wav
        && m.duration_ms == 0.0
    {
        return PreviewDecodeOutcome::Silent {
            generation,
            outline: SampleOutline {
                ms: 0.0,
                peaks: vec![0.0; PREVIEW_BARS],
            },
            metadata: m,
        };
    }

    let stamp = sample_watch::file_stamp(path);
    let file_size = stamp.map_or(0, |(size, _)| size);
    let decoded = if file_size > LARGE_PREVIEW_CAP_BYTES {
        dawsu_audio::decode_prefix_with_cancel(path, MAX_LARGE_PREVIEW_FRAMES, &stopped)
    } else {
        dawsu_audio::decode_with_cancel(path, &stopped)
    };
    if stopped() {
        return PreviewDecodeOutcome::Cancelled;
    }
    match decoded {
        Ok(clip) => {
            let peaks = clip.peaks(PREVIEW_BARS);
            let ms = meta.map_or_else(|| clip.duration_ms(), |m| m.duration_ms.max(clip.duration_ms()));
            let metadata = meta.unwrap_or(AudioFileMetadata {
                duration_ms: ms,
                sample_rate: clip.sample_rate,
                channels: u16::try_from(clip.channels).unwrap_or(u16::MAX),
                bit_depth: None,
                codec: AudioCodec::from_path(path).unwrap_or(AudioCodec::Wav),
            });
            PreviewDecodeOutcome::Ready {
                generation,
                path: path.to_path_buf(),
                stamp,
                clip,
                outline: SampleOutline { ms, peaks },
                metadata,
            }
        }
        Err(message) => PreviewDecodeOutcome::Error {
            generation,
            message,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait_for_preview(app: &mut Application, expected_key: &str) -> MediaPreviewSnapshot {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            app.poll();
            if let Some(snap) = app.media_preview_snapshot()
                && snap.key == expected_key
                && !snap.loading
            {
                return snap;
            }
            assert!(Instant::now() < deadline, "timed out waiting for preview {expected_key}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn silent_44_byte_wav_previews_cleanly_without_error() {
        let scratch = dawsu_test_support::Scratch::new("preview-silent-wav");
        let wav = scratch.path("silent.wav");
        let bytes = crate::sample_checks::encode_pcm16_wav(&[], 44_100, 1).unwrap();
        assert_eq!(bytes.len(), 44);
        std::fs::write(&wav, bytes).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_media_preview_file("silent.wav".into(), "silent.wav".into(), wav, None, true);
        let snap = wait_for_preview(&mut app, "silent.wav");
        assert!(snap.error.is_none(), "unexpected error: {:?}", snap.error);
        let outline = snap.outline.expect("silent wav outline");
        assert_eq!(outline.ms, 0.0);
        assert_eq!(outline.peaks.len(), PREVIEW_BARS);
        assert!(!snap.playing);
    }

    #[test]
    fn preview_auto_plays_stops_and_never_collides_with_drum_detect_listen_owner() {
        let scratch = dawsu_test_support::Scratch::new("preview-owner");
        let wav = scratch.path("snare.wav");
        let samples: Vec<f32> = (0..22_050).map(|i| (i as f32 * 0.05).sin() * 0.6).collect();
        let bytes = crate::sample_checks::encode_pcm16_wav(&samples, 44_100, 1).unwrap();
        std::fs::write(&wav, bytes).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_media_preview_file("snare.wav".into(), "snare.wav".into(), wav, None, true);
        let snap = wait_for_preview(&mut app, "snare.wav");
        assert!(snap.error.is_none());
        assert!(snap.playing, "expected headless preview to be playing");
        assert!(app.media_preview_playback().is_some());
        assert!(
            !app.is_listening(),
            "Media Preview must not flip Drum Detect is_listening()"
        );

        // stop_drum_listen while MediaPreview owns listen must NOT stop MediaPreview.
        app.stop_drum_listen();
        assert!(
            app.media_preview_playback().is_some(),
            "stop_drum_listen must not kill MediaPreview"
        );

        // Explicit stop clears MediaPreview cleanly.
        app.stop_media_preview();
        assert!(app.media_preview_playback().is_none());

        // Starting again then close_document cancels/stops playback.
        app.play_media_preview();
        assert!(app.media_preview_playback().is_some());
        app.close_document();
        assert!(app.media_preview_playback().is_none());
    }

    #[test]
    fn newer_preview_request_discards_stale_in_flight_decode() {
        let scratch = dawsu_test_support::Scratch::new("preview-stale");
        let a = scratch.path("a.wav");
        let b = scratch.path("b.wav");
        let bytes_a = crate::sample_checks::encode_pcm16_wav(&vec![0.3; 8_820], 44_100, 1).unwrap();
        let bytes_b = crate::sample_checks::encode_pcm16_wav(&vec![0.8; 4_410], 44_100, 1).unwrap();
        std::fs::write(&a, bytes_a).unwrap();
        std::fs::write(&b, bytes_b).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_media_preview_file("a.wav".into(), "a.wav".into(), a, None, false);
        app.request_media_preview_file("b.wav".into(), "b.wav".into(), b, None, false);
        let snap = wait_for_preview(&mut app, "b.wav");
        assert_eq!(snap.key, "b.wav");
        assert!((snap.duration_ms - 100.0).abs() < 2.0, "got {}", snap.duration_ms);
    }
}
