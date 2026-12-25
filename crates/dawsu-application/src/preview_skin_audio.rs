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
mod tests {
    use super::*;
    use crate::app_playback::cue_schedule::build_cues;
    use dawsu_test_support::Scratch;

    fn pcm_wav(frames: usize, freq_hz: f32) -> Vec<u8> {
        let samples: Vec<f32> = (0..frames).map(|i| (i as f32 * freq_hz * 0.001).sin() * 0.4).collect();
        crate::sample_checks::encode_pcm16_wav(&samples, 44_100, 1).unwrap()
    }

    fn settle_preview_audio(app: &mut Application) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.playback.preview_skin_audio.is_active() {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "preview skin audio job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn settle_busy(app: &mut Application) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "busy job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn classic_loads_all_21_sounds_in_memory_without_lazer_dll() {
        let map = load_skin_audio_map("classic", None);
        assert_eq!(map.len(), 21);
        for (id, _) in skin_sound_specs() {
            assert!(matches!(map.get(&id), Some(PreviewSkinSlot::Clip(_))), "missing {id:?}");
        }
    }

    #[test]
    fn argon_gracefully_returns_empty_when_lazer_dll_missing_and_extracts_all_21_when_present() {
        assert!(load_skin_audio_map("argon", None).is_empty(), "missing DLL must fall back cleanly");
        if let Some(dll) = skin_textures::find_lazer_resources() {
            let map = load_skin_audio_map("argon", Some(&dll));
            assert_eq!(map.len(), 21, "live lazer DLL must yield all 21 Argon gameplay samples");
            for (id, _) in skin_sound_specs() {
                assert!(matches!(map.get(&id), Some(PreviewSkinSlot::Clip(_))), "missing Argon {id:?}");
            }
        }
    }

    #[test]
    fn custom_skin_dir_respects_silent_wavs_priority_and_size_cap() {
        let scratch = Scratch::new("preview-skin-dir-audio");
        let dir = scratch.path("skin");
        std::fs::create_dir_all(&dir).unwrap();

        // 1) Normal hitnormal present as both WAV (120 frames) and OGG (invalid) -> WAV wins.
        std::fs::write(dir.join("Normal-HitNormal.WAV"), pcm_wav(120, 440.0)).unwrap();
        std::fs::write(dir.join("normal-hitnormal.ogg"), b"not-an-ogg").unwrap();
        // 2) Intentional 44-byte 0-frame silent sliderslide -> Silent (must NOT fall back to Classic!).
        std::fs::write(dir.join("normal-sliderslide.wav"), pcm_wav(0, 0.0)).unwrap();
        // 3) 0-byte silent slidertick -> Silent.
        std::fs::write(dir.join("normal-slidertick.wav"), b"").unwrap();
        // 4) Oversized (>16 MiB) drum-hitclap -> rejected cleanly (omitted).
        let huge = std::fs::File::create(dir.join("drum-hitclap.wav")).unwrap();
        huge.set_len(MAX_SKIN_SAMPLE_BYTES + 1).unwrap();

        let map = load_skin_audio_map(&format!("dir:{}", dir.display()), None);
        let std_id = |set, sound| SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) };

        match map.get(&std_id(SampleSet::Normal, Sound::Hit(Hitsound::Normal))) {
            Some(PreviewSkinSlot::Clip(clip)) => assert_eq!(clip.samples.len() / clip.channels, 120),
            _ => panic!("expected 120-frame WAV clip for normal-hitnormal"),
        }
        assert!(matches!(map.get(&std_id(SampleSet::Normal, Sound::Slider(SliderSound::Slide))), Some(PreviewSkinSlot::Silent)));
        assert!(matches!(map.get(&std_id(SampleSet::Normal, Sound::Slider(SliderSound::Tick))), Some(PreviewSkinSlot::Silent)));
        assert!(!map.contains_key(&std_id(SampleSet::Drum, Sound::Hit(Hitsound::Clap))), "oversized file must be skipped");
        assert!(!map.contains_key(&std_id(SampleSet::Soft, Sound::Hit(Hitsound::Clap))), "absent sound omitted for fallback");
    }

    #[test]
    fn playback_and_lane_audition_use_preview_skin_while_mapset_files_and_save_stay_untouched() {
        const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,2,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
        let scratch = Scratch::new("preview-skin-playback-only");
        let map_dir = scratch.path("map");
        let defaults = scratch.path("defaults");
        let skin_dir = scratch.path("custom-skin");
        std::fs::create_dir_all(&map_dir).unwrap();
        std::fs::create_dir_all(&defaults).unwrap();
        std::fs::create_dir_all(&skin_dir).unwrap();

        // Mapset custom clap2 (100 frames); defaults normal-hitnormal (500 frames) & normal-sliderslide (600 frames).
        std::fs::write(map_dir.join("normal-hitclap2.wav"), pcm_wav(100, 300.0)).unwrap();
        std::fs::write(defaults.join("normal-hitnormal.wav"), pcm_wav(500, 200.0)).unwrap();
        std::fs::write(defaults.join("normal-sliderslide.wav"), pcm_wav(600, 250.0)).unwrap();
        // Custom preview skin: normal-hitnormal (222 frames) + silent normal-sliderslide (44-byte 0-frame).
        std::fs::write(skin_dir.join("normal-hitnormal.wav"), pcm_wav(222, 500.0)).unwrap();
        std::fs::write(skin_dir.join("normal-sliderslide.wav"), pcm_wav(0, 0.0)).unwrap();
        let map_path = map_dir.join("Map.osu");
        std::fs::write(&map_path, MAP).unwrap();

        let mut app = Application::headless();
        app.playback.preview_skin_audio.lazer_dll_override = Some(None);
        app.shell.preferences.default_samples = defaults;
        app.request_open(map_path.clone());
        settle_busy(&mut app);

        let hitnormal_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
        let clap2_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) };
        let slide_id = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Slider(SliderSound::Slide), index: CustomIndex::new(0) };

        let frames = |c: Option<&Arc<AudioClip>>| c.map(|clip| clip.samples.len() / clip.channels);
        assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(500));
        assert_eq!(frames(app.listen_clip_for_lane(&clap2_lane)), Some(100));

        // Switch preview skin -> active background job (not busy!).
        let before_samples: Vec<_> = app.playback.samples.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        app.set_preview_skin_audio(format!("dir:{}", skin_dir.display()));
        assert!(!app.is_busy(), "preview skin audio must not block user via is_busy()");
        settle_preview_audio(&mut app);

        // Timeline playback + lane audition BOTH use custom skin (222 frames) for default hitnormal,
        // keep mapset custom file (100 frames) untouched, and honor Silent sliderslide without fallback!
        let hits = app.document().unwrap().composer.hitsounds();
        let (cues, _) = build_cues(&app, hits, &[], |id| app.playback_clip(hits, id));
        let mut played: Vec<usize> = cues.iter().map(|s| s.clip.samples.len() / s.clip.channels).collect();
        played.sort_unstable();
        assert_eq!(played, [100, 222], "timeline plays mapset clap (100) + preview skin hitnormal (222)");
        assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(222), "lane audition uses preview skin");
        assert_eq!(frames(app.listen_clip_for_lane(&clap2_lane)), Some(100), "mapset file untouched when skin_only is off");
        assert_eq!(frames(app.listen_clip(hits, &app.playback.samples, &slide_id)), None, "44-byte silent skin WAV must stay silent");

        // clip_for_lane (used by Save/Export/Sound Grouping), self.samples, dirty flag, and disk files are 100% untouched.
        assert_eq!(frames(app.clip_for_lane(&hitnormal_lane)), Some(500), "clip_for_lane must never read preview skin");
        assert!(!app.is_dirty(), "switching preview skin must never dirty beatmap");
        assert_eq!(app.playback.samples.len(), before_samples.len());
        for (k, v) in before_samples {
            assert!(Arc::ptr_eq(&app.playback.samples[&k], &v));
        }
        assert_eq!(std::fs::read(&map_path).unwrap(), MAP);

        // Stale generation replies are discarded cleanly.
        let stale_gen = app.playback.preview_skin_audio.generation;
        let (tx, rx) = mpsc::channel();
        app.playback.preview_skin_audio.generation = stale_gen + 1;
        app.playback.preview_skin_audio.job = Some(rx);
        assert!(app.has_active_background_jobs(), "in-flight preview skin audio registers in has_active_background_jobs()");
        assert!(!app.is_busy(), "in-flight preview skin audio never marks is_busy()");
        tx.send((stale_gen, HashMap::new())).unwrap();
        app.poll_preview_skin_audio();
        assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(222), "stale generation must not wipe current skin clips");

        // While export_preview owns audio (invariant MJ1), completing a skin load updates clips
        // without clobbering Export preview via sync_audio().
        app.jobs.async_jobs.mapset_overview.playback.export_preview = true;
        let cur_gen = app.playback.preview_skin_audio.generation;
        let (tx2, rx2) = mpsc::channel();
        app.playback.preview_skin_audio.job = Some(rx2);
        let rev_before = app.editor_view.view_revision;
        tx2.send((cur_gen, HashMap::new())).unwrap();
        app.poll_preview_skin_audio();
        assert_ne!(app.editor_view.view_revision, rev_before);
        assert!(app.jobs.async_jobs.mapset_overview.playback.export_preview);
        assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(500));
    }
}
