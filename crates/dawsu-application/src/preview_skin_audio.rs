//! Playback-only Map Preview skin hitsounds (Wave C, Item #11).
//!
//! Switching the Map Preview skin (`Argon (osu!lazer)`, `Classic (osu!lazer)`, or any custom
//! `dir:<folder>` osu! skin) loads that skin's 21 default hit/slider sounds asynchronously on a
//! background thread and overrides playback listening (`skin_only::listen_clip` and
//! `listen_clip_for_lane`) for default/skin lanes ONLY. Save, Export, Copy, Bounce, Sound Sets,
//! and Verification never consult this state and never write any files to the beatmap folder.

use crate::{Application, default_sounds, safe_child, skin_textures};
use dawsu_audio::{AudioClip, AudioCodec};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use std::collections::HashMap;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

/// Reject abnormally large files (> 16 MiB) in custom skin folders so one misnamed file cannot OOM.
const MAX_SKIN_SAMPLE_BYTES: u64 = 16 * 1024 * 1024;
const ARGON_PREFIX: &str = "osu.Game.Resources.Samples.Gameplay.Argon.";
const GAMEPLAY_PREFIX: &str = "osu.Game.Resources.Samples.Gameplay.";

/// One slot in the active Map Preview skin's playback-only audio override.
#[derive(Clone)]
pub(crate) enum PreviewSkinSlot {
    /// Decoded audio sample from the selected preview skin.
    Clip(Arc<AudioClip>),
    /// Intentional silent sample in a custom skin (0-byte or 0-frame WAV); stops Classic fallback.
    Silent,
}

type JobOutcome = (u64, HashMap<SampleIdentity, PreviewSkinSlot>);

/// Background loader and active override map for Map Preview skin playback audio.
#[derive(Default)]
pub(crate) struct PreviewSkinAudio {
    requested_id: Option<String>,
    generation: u64,
    job: Option<mpsc::Receiver<JobOutcome>>,
    clips: HashMap<SampleIdentity, PreviewSkinSlot>,
    #[cfg(test)]
    pub(crate) lazer_dll_override: Option<Option<PathBuf>>,
}

impl PreviewSkinAudio {
    pub(crate) fn is_active(&self) -> bool {
        self.job.is_some()
    }

    /// Returns:
    /// - `Some(Some(clip))` if the preview skin provides a sample for `id`,
    /// - `Some(None)` if the preview skin intentionally silences `id` (do NOT fall back),
    /// - `None` if the preview skin has no override for `id` (fall back to default clips).
    pub(crate) fn get(&self, id: &SampleIdentity) -> Option<Option<&Arc<AudioClip>>> {
        match self.clips.get(id)? {
            PreviewSkinSlot::Clip(clip) => Some(Some(clip)),
            PreviewSkinSlot::Silent => Some(None),
        }
    }
}

/// All 21 standard osu! skin sound identities paired with their lowercase stem (`<set>-<sound>`).
pub(crate) fn skin_sound_specs() -> Vec<(SampleIdentity, String)> {
    const SETS: [(SampleSet, &str); 3] = [(SampleSet::Normal, "normal"), (SampleSet::Soft, "soft"), (SampleSet::Drum, "drum")];
    const SOUNDS: [(Sound, &str); 7] = [
        (Sound::Hit(Hitsound::Normal), "hitnormal"),
        (Sound::Hit(Hitsound::Whistle), "hitwhistle"),
        (Sound::Hit(Hitsound::Finish), "hitfinish"),
        (Sound::Hit(Hitsound::Clap), "hitclap"),
        (Sound::Slider(SliderSound::Slide), "sliderslide"),
        (Sound::Slider(SliderSound::Tick), "slidertick"),
        (Sound::Slider(SliderSound::Whistle), "sliderwhistle"),
    ];
    let mut out = Vec::with_capacity(21);
    for (set, set_name) in SETS {
        for (sound, sound_name) in SOUNDS {
            out.push((SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) }, format!("{set_name}-{sound_name}")));
        }
    }
    out
}

fn is_wav_payload(payload: &[u8]) -> bool {
    payload.len() >= 12 && &payload[..4] == b"RIFF" && &payload[8..12] == b"WAVE"
}

fn load_argon_audio(dll_path: Option<&Path>) -> HashMap<SampleIdentity, PreviewSkinSlot> {
    let Some(path) = dll_path else {
        return HashMap::new();
    };
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    let specs = skin_sound_specs();
    // Argon ships 20 sounds under Samples.Gameplay.Argon.*; drum-sliderwhistle falls back to Samples.Gameplay.
    let owned_names: Vec<(String, String)> = specs
        .iter()
        .map(|(_, stem)| {
            let prefix = if stem == "drum-sliderwhistle" { GAMEPLAY_PREFIX } else { ARGON_PREFIX };
            (format!("{prefix}{stem}.wav"), stem.clone())
        })
        .collect();
    let wanted: Vec<(&str, &str)> = owned_names.iter().map(|(full, stem)| (full.as_str(), stem.as_str())).collect();
    let Some(mut raw) = skin_textures::extract_lazer_resources(&bytes, &wanted, is_wav_payload) else {
        return HashMap::new();
    };
    let mut out = HashMap::with_capacity(raw.len());
    for (id, stem) in specs {
        if let Some(wav_bytes) = raw.remove(&stem)
            && let Ok(clip) = dawsu_audio::decode_bytes(wav_bytes, Some("wav"))
        {
            out.insert(id, PreviewSkinSlot::Clip(clip));
        }
    }
    out
}

fn load_classic_audio() -> HashMap<SampleIdentity, PreviewSkinSlot> {
    let mut out = HashMap::with_capacity(21);
    for (id, stem) in skin_sound_specs() {
        let file_name = format!("{stem}.wav");
        if let Some(bytes) = default_sounds::sound_bytes(&file_name)
            && let Ok(clip) = dawsu_audio::decode_bytes(bytes.to_vec(), Some("wav"))
        {
            out.insert(id, PreviewSkinSlot::Clip(clip));
        }
    }
    out
}

fn load_dir_audio(dir: &Path) -> HashMap<SampleIdentity, PreviewSkinSlot> {
    if !dir.is_dir() {
        return HashMap::new();
    }
    // Single read_dir pass using entry.file_type() (never DirEntry::metadata on NTFS).
    let mut files_by_lower: HashMap<String, String> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            if let Some(name) = entry.file_name().to_str() {
                files_by_lower.entry(name.to_ascii_lowercase()).or_insert_with(|| name.to_string());
            }
        }
    }

    let mut out = HashMap::new();
    for (id, stem) in skin_sound_specs() {
        // Priority matches skin_only.rs: wav > ogg > mp3.
        let found = ["wav", "ogg", "mp3"].iter().find_map(|ext| files_by_lower.get(&format!("{stem}.{ext}")).map(|actual| (actual.as_str(), *ext)));
        let Some((actual_name, ext)) = found else {
            continue;
        };
        let Ok(path) = safe_child(dir, actual_name) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_SKIN_SAMPLE_BYTES {
            continue;
        }
        if meta.len() == 0 {
            out.insert(id, PreviewSkinSlot::Silent);
            continue;
        }
        if ext == "wav"
            && let Ok(probe) = dawsu_audio::probe_metadata(&path)
            && probe.codec == AudioCodec::Wav
            && probe.duration_ms == 0.0
        {
            out.insert(id, PreviewSkinSlot::Silent);
            continue;
        }
        if let Ok(clip) = dawsu_audio::decode(&path) {
            out.insert(id, PreviewSkinSlot::Clip(clip));
        }
    }
    out
}

pub(crate) fn load_skin_audio_map(skin_id: &str, dll_path: Option<&Path>) -> HashMap<SampleIdentity, PreviewSkinSlot> {
    let trimmed = skin_id.trim();
    if trimmed.is_empty() || trimmed == "argon" {
        return load_argon_audio(dll_path);
    }
    if trimmed == "classic" {
        return load_classic_audio();
    }
    if let Some(dir) = trimmed.strip_prefix("dir:") {
        return load_dir_audio(Path::new(dir));
    }
    HashMap::new()
}

impl Application {
    /// Starts an asynchronous playback-only audio load for the selected Map Preview skin
    /// (`"argon"`, `"classic"`, or `"dir:<folder>"`). Idempotent when unchanged; never modifies
    /// the beatmap, `self.samples`, or disk state.
    pub fn set_preview_skin_audio(&mut self, skin_id: String) {
        let normalized = {
            let t = skin_id.trim();
            if t.is_empty() { "argon".to_string() } else { t.to_string() }
        };
        if self.playback.preview_skin_audio.requested_id.as_deref() == Some(normalized.as_str()) {
            return;
        }
        self.playback.preview_skin_audio.requested_id = Some(normalized.clone());
        self.playback.preview_skin_audio.generation = self.playback.preview_skin_audio.generation.wrapping_add(1);
        let generation = self.playback.preview_skin_audio.generation;
        #[cfg(test)]
        let dll_override = self.playback.preview_skin_audio.lazer_dll_override.clone();
        let (tx, rx) = mpsc::channel();
        self.playback.preview_skin_audio.job = Some(rx);
        std::thread::spawn(move || {
            #[cfg(test)]
            let dll = dll_override.unwrap_or_else(skin_textures::find_lazer_resources);
            #[cfg(not(test))]
            let dll = skin_textures::find_lazer_resources();
            let clips = load_skin_audio_map(&normalized, dll.as_deref());
            let _ = tx.send((generation, clips));
        });
    }

    /// Polls any in-flight preview-skin audio worker and swaps playback clips when ready.
    pub(crate) fn poll_preview_skin_audio(&mut self) {
        let Some(rx) = self.playback.preview_skin_audio.job.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok((generation, clips)) => {
                self.playback.preview_skin_audio.job = None;
                if generation != self.playback.preview_skin_audio.generation {
                    return;
                }
                self.playback.preview_skin_audio.clips = clips;
                self.bump_view_revision();
                // Invariant MJ1: never clobber Export target preview playback while it owns audio.
                if !self.jobs.async_jobs.mapset_overview.playback.export_preview {
                    self.sync_audio();
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.playback.preview_skin_audio.job = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/preview_skin_audio.rs"]
mod tests;
