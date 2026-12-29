//! Optional listening and display only. Timing always reads the source clip.
use super::*;
use dawsu_audio::AudioClip;
use std::sync::Weak;

mod engine;
#[cfg(test)]
mod tests;

// Match dawsu-application's base_data_folder precedence without depending on the editor.
pub(super) fn editor_root(root: &std::path::Path, env: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    if env("DAWSU_TIMING_DATA").as_deref() == Some(root) {
        return None;
    }
    env("LOCALAPPDATA")
        .map(|p| p.join("dawsu-rs"))
        .or_else(|| env("XDG_DATA_HOME").map(|p| p.join("dawsu")))
        .or_else(|| env("HOME").map(|p| p.join(".local/share/dawsu")))
        .filter(|p| p.is_absolute())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum DrumStatus {
    #[default]
    Off,
    Running(f32),
    NeedsDownload,
    Ready,
    Failed(String),
}

#[derive(Default)]
pub(super) struct Drums {
    pub(super) editor: Option<PathBuf>,
    job: Option<Job<Option<Monitor>>>,
    source: Weak<Source>,
    status: DrumStatus,
}

pub(super) struct Monitor {
    clip: Arc<AudioClip>,
    waveform: WaveLevels,
    solo: bool,
}

impl Monitor {
    fn new(clip: Arc<AudioClip>) -> Self {
        let waveform = WaveLevels::from_samples(&clip.samples, clip.channels, clip.sample_rate);
        Self { clip, waveform, solo: false }
    }
}

impl Document {
    pub fn drum_solo(&self) -> bool {
        self.monitor.as_ref().is_some_and(|m| m.solo)
    }

    pub fn display_waveform(&self) -> &WaveLevels {
        self.monitor.as_ref().filter(|m| m.solo).map_or(&self.waveform, |m| &m.waveform)
    }

    /// Interleaved samples, channels and sample rate for the displayed waveform.
    pub fn display_samples(&self) -> (&[f32], usize, u32) {
        let clip = self.monitor.as_ref().filter(|m| m.solo).map_or(&self.source.clip, |m| &m.clip);
        (&clip.samples, clip.channels, clip.sample_rate)
    }
}

#[test]
fn display_borrows_the_solo_clip_but_keeps_demo_attack_colors() {
    let mut doc = Document::demo();
    let mix = doc.source.clip.clone();
    let stem = Arc::new(AudioClip { samples: vec![0.25; 1024], channels: 2, sample_rate: 16000 });
    doc.monitor = Some(Monitor::new(stem.clone()));
    assert!(std::ptr::eq(doc.display_samples().0, mix.samples.as_slice()));
    doc.monitor.as_mut().unwrap().solo = true;
    let (samples, channels, rate) = doc.display_samples();
    assert!(std::ptr::eq(samples, stem.samples.as_slice()));
    assert_eq!((channels, rate), (2, 16000));
    assert_eq!(doc.analysis.attacks.len(), doc.analysis.attack_colors.len());
    assert_eq!(doc.analysis.attack_colors[0], AttackColor { band: AttackBand::Low, intensity: 0.85 });
    assert_eq!(doc.analysis.attack_colors[1], AttackColor { band: AttackBand::Mid, intensity: 0.5 });
}

impl Session {
    pub fn drum_status(&self) -> DrumStatus {
        if self.song.as_ref().is_some_and(|d| d.monitor.is_some()) {
            return DrumStatus::Ready;
        }
        if let Some(job) = &self.drums.job
            && !job.cancelled()
        {
            return DrumStatus::Running(job.fraction());
        }
        self.drums.status.clone()
    }

    pub fn start_drums(&mut self, allow_download: bool) -> Result<(), String> {
        if self.opening() {
            return Err("Wait for the song to open.".into());
        }
        let doc = self.song.as_ref().filter(|d| !d.is_demo).ok_or("Open a song first.")?;
        if self.drums.job.is_some() {
            return Err("Wait for the previous separation to finish.".into());
        }
        if doc.monitor.is_some() {
            return Err("Drums are already available.".into());
        }
        let root = self.root.clone();
        let editor = self.drums.editor.clone();
        let clip = doc.source.clip.clone();
        self.drums.source = Arc::downgrade(&doc.source);
        self.drums.status = DrumStatus::Off;
        self.drums.job = Some(Job::start(move |signal| {
            let stem = engine::separate(&root, editor.as_deref(), &clip, allow_download, signal.stop(), &|p| signal.progress(p * 0.95))?;
            if signal.cancelled() {
                return Ok(None);
            }
            Ok(stem.map(Monitor::new))
        }));
        Ok(())
    }

    pub(super) fn poll_drums(&mut self) {
        let Some(result) = Job::take(&mut self.drums.job, false) else { return };
        self.drums.status = DrumStatus::Off;
        let Some(doc) = self.song.as_mut().filter(|d| std::ptr::eq(self.drums.source.as_ptr(), Arc::as_ptr(&d.source))) else { return };
        match result {
            Ok(Some(monitor)) => doc.monitor = Some(monitor),
            Ok(None) => self.drums.status = DrumStatus::NeedsDownload,
            Err(e) => self.drums.status = DrumStatus::Failed(e),
        }
    }

    pub fn cancel_drums(&mut self) {
        // Keep the worker until its channel drains, even when changing songs.
        if let Some(job) = &self.drums.job {
            job.cancel();
        }
        self.drums.status = DrumStatus::Off;
    }

    pub fn set_drum_solo(&mut self, on: bool) -> Result<(), String> {
        let Some(monitor) = self.song.as_mut().and_then(|d| d.monitor.as_mut()) else {
            return if on { Err("Separate the drums first.".into()) } else { Ok(()) };
        };
        if monitor.solo != on {
            self.player.set_monitor(on.then(|| monitor.clip.clone()));
            monitor.solo = on;
        }
        Ok(())
    }

    pub fn drop_drums(&mut self) {
        self.cancel_drums();
        if let Some(doc) = self.song.as_mut()
            && doc.monitor.take().is_some_and(|m| m.solo)
        {
            self.player.set_monitor(None);
        }
    }
}
