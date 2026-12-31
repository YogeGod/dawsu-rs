//! Offline sample mixdown, WAV/OGG encoding, and role-based layer rendering.

use crate::rc_master::{self, MixNotes};
use dawsu_audio::{AudioClip, Mixer, ScheduledSound};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound, digest::sha256_hex};
use dawsu_hitsounding::{
    Hitsounds, Lane, LaneSource,
    compile::{RoleFile, RoleMerge},
    index_packing::STANDARD_SILENT_WAV,
    rules::{folder_has_bare_hitsound, lane_name, slot_name},
};
use dawsu_osu_format::FolderIndex;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MIX_SAMPLE_RATE: u32 = 48_000;
pub const MIX_CHANNELS: usize = 2;
pub const MIX_PREFIX: &str = "dawsu-mix-";

/// Audio format for hitsound mix files written during Export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MixFormat {
    #[default]
    Wav16,
    Wav32f,
    OggVorbis,
}

impl MixFormat {
    /// File extension without leading dot (`"wav"` or `"ogg"`).
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Wav16 | Self::Wav32f => "wav",
            Self::OggVorbis => "ogg",
        }
    }
}

/// One rendered file: its bytes, its extension (`.wav` for the 44-byte blank in any format), and
/// what mastering did to it (`rc_master`).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderedMix {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    /// The bytes 2.4.0 wrote (`rc_master::Finished::with_margin`), when they differ.
    pub with_margin: Option<Vec<u8>>,
    pub notes: MixNotes,
}

/// One file Save writes: its set, role, extension and bytes.
pub type RoleOutput = (SampleSet, Hitsound, String, Vec<u8>);

pub type RenderedRoleWaves = Vec<(SampleSet, Hitsound, RenderedMix)>;

/// One Generate role to render: its set, role, sounds, and whether it is one default sound, which
/// is encoded as it is and never mastered.
pub type RoleCues = (SampleSet, Hitsound, Vec<ScheduledSound>, bool);

/// Decodes staged audio bytes for preview without opening the output path on disk.
pub fn decode_staged_clip(path: &Path, bytes: &[u8]) -> AudioClip {
    let ext = path.extension().and_then(|e| e.to_str()).or_else(|| bytes.starts_with(b"OggS").then_some("ogg"));
    dawsu_audio::decode_bytes(bytes.to_vec(), ext).map(|clip| (*clip).clone()).unwrap_or(AudioClip {
        samples: Vec::new(),
        channels: MIX_CHANNELS,
        sample_rate: MIX_SAMPLE_RATE,
    })
}

pub fn is_synthetic_silent_normal(identity: &SampleIdentity, silent_normal_index: Option<u32>) -> bool {
    silent_normal_index.is_some_and(|silent_idx| {
        matches!(
            identity,
            SampleIdentity::Standard {
                set: SampleSet::Normal,
                sound: Sound::Hit(Hitsound::Normal),
                index,
            } if index.get() == silent_idx
        )
    })
}

pub fn load_clip(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    identity: &SampleIdentity,
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    silent_normal_index: Option<u32>,
    cancel: &dyn Fn() -> bool,
) -> Result<Arc<AudioClip>, String> {
    if !clips.contains_key(identity) {
        if is_synthetic_silent_normal(identity, silent_normal_index) {
            let silent = Arc::new(AudioClip { samples: vec![0.0; MIX_CHANNELS], channels: MIX_CHANNELS, sample_rate: MIX_SAMPLE_RATE });
            clips.insert(identity.clone(), silent);
            return Ok(clips[identity].clone());
        }
        let skin_fallback = silent_normal_index.and_then(|silent_idx| match identity {
            SampleIdentity::Standard { set, sound, index } if index.get() == silent_idx => {
                Some(SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) })
            }
            _ => None,
        });
        let lane = source
            .lane(identity)
            .or_else(|| target.and_then(|target| target.lane(identity)))
            .or_else(|| skin_fallback.as_ref().and_then(|fallback| source.lane(fallback).or_else(|| target.and_then(|target| target.lane(fallback)))))
            .ok_or("Sample mix lane is missing")?;
        let path = resolve_lane_path(lane).map_err(|error| format!("Could not mix {}: {error}", lane_name(identity)))?;
        let clip = rc_master::decode_or_blank(&path, cancel).map_err(|error| format!("Could not mix {}: {error}", lane_name(identity)))?;
        clips.insert(identity.clone(), clip);
    }
    Ok(clips[identity].clone())
}

/// Whether `identity` plays a default osu! sound (a skin lane).
fn plays_default(source: &Hitsounds, target: Option<&Hitsounds>, identity: &SampleIdentity) -> bool {
    source.lane(identity).or_else(|| target.and_then(|target| target.lane(identity))).is_some_and(|lane| matches!(lane.source, LaneSource::Skin))
}

/// One file of `layers`, each at its volume over 100, mastered (`rc_master::master`). One default
/// sound alone is encoded as it is: default sounds are never mastered.
#[allow(clippy::too_many_arguments)]
pub fn render_layers(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    layers: &[(SampleIdentity, i32)],
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    format: MixFormat,
    silent_normal_index: Option<u32>,
    cancel: &dyn Fn() -> bool,
) -> Result<RenderedMix, String> {
    let cues = layer_cues(source, target, layers, resolve_lane_path, clips, silent_normal_index, cancel)?;
    match layers {
        [(identity, _)] if plays_default(source, target, identity) => render_plain(cues, format, cancel),
        _ => rc_master::master(cues, format, cancel),
    }
}

/// `render_layers`' sound as dawsu! mixed it before mastering: clamped, not trimmed or padded, not
/// yet encoded. A write keeps an unchanged hit's earlier file when it is on disk (owner Q11).
#[allow(clippy::too_many_arguments)]
pub fn mix_layers_unmastered(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    layers: &[(SampleIdentity, i32)],
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    silent_normal_index: Option<u32>,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    mix(layer_cues(source, target, layers, resolve_lane_path, clips, silent_normal_index, cancel)?, cancel)
}

fn layer_cues(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    layers: &[(SampleIdentity, i32)],
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    silent_normal_index: Option<u32>,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<ScheduledSound>, String> {
    let mut cues = Vec::with_capacity(layers.len());
    for (identity, volume) in layers {
        cues.push(ScheduledSound {
            at_ms: 0.0,
            end_ms: None,
            clip: load_clip(source, target, identity, resolve_lane_path, clips, silent_normal_index, cancel)?,
            gain: *volume as f32 / 100.0,
            strip_id: 0,
            shape: Default::default(),
        });
    }
    Ok(cues)
}

/// One encoded sample per role, each sound at its cue's gain, each file mastered on its own. A role
/// with no sound is the 44-byte blank: a missing numbered hitnormal would fall back to the skin's
/// plain one (lazer 131fe72: LegacyBeatmapSkin.cs:22, LegacySkin.cs:621-624, SkinManager.cs:314).
pub fn render_roles(roles: Vec<RoleCues>, format: MixFormat, cancel: &dyn Fn() -> bool) -> Result<RenderedRoleWaves, String> {
    let mut waves = Vec::with_capacity(roles.len());
    for (bank, role, cues, default_sound) in roles {
        let rendered = if cues.is_empty() {
            RenderedMix { bytes: STANDARD_SILENT_WAV.to_vec(), extension: "wav", with_margin: None, notes: MixNotes::default() }
        } else if default_sound {
            render_plain(cues, format, cancel)?
        } else {
            rc_master::master(cues, format, cancel)?
        };
        waves.push((bank, role, rendered));
    }
    Ok(waves)
}

/// `render_roles`' sounds as dawsu! mixed them before mastering, not yet encoded: clamped, and an
/// empty role one silent frame instead of the blank (owner Q11).
pub fn mix_roles_unmastered(roles: Vec<RoleCues>, cancel: &dyn Fn() -> bool) -> Result<Vec<(SampleSet, Hitsound, Vec<f32>)>, String> {
    let silent = || ScheduledSound {
        at_ms: 0.0,
        end_ms: None,
        gain: 1.0,
        clip: Arc::new(AudioClip { samples: vec![0.0; MIX_CHANNELS], channels: MIX_CHANNELS, sample_rate: MIX_SAMPLE_RATE }),
        strip_id: 0,
        shape: Default::default(),
    };
    roles.into_iter().map(|(bank, role, cues, _)| Ok((bank, role, mix(if cues.is_empty() { vec![silent()] } else { cues }, cancel)?))).collect()
}

/// Result of rendering one per-role merge: the object volume, kept role files with their original
/// `RoleMerge::files` index (and, in the same order, what mastering did to each), and any
/// `(set, role)` slots omitted because osu! plays the matching player skin sound automatically.
pub struct RenderedRoleMerge {
    pub volume: i32,
    pub files: Vec<(usize, RoleOutput)>,
    /// Each file's bytes as 2.4.0 wrote them, when they differ (`RenderedMix::with_margin`).
    pub with_margin: Vec<Option<Vec<u8>>>,
    pub notes: Vec<MixNotes>,
    pub skin_slots: BTreeSet<(SampleSet, Hitsound)>,
}

/// What one role file of a merge becomes.
enum RoleKind {
    /// Left out: the player's skin plays the slot.
    Skin,
    /// The one source file, copied as it is.
    Copy,
    /// One default sound at another volume, encoded as it is.
    Default,
    /// A mix, rendered at the sounds' volumes over the hit's, not yet turned down.
    Mix(Vec<f32>),
}

/// Computes the object's volume and rendered role files for one per-role merge (owner Q3,
/// 2026-12-10). The hit plays at its loudest sound's volume `L`; each file holds its sounds at
/// their volume over `L`. A file with one sound at `L` reuses that source file as-is. A mix that
/// would pass -0.3 dBTP is turned down by `s`: when the hit has its own hitnormal and plays no
/// separate skin sound, all files (a one-sound copy too) are turned down together and the hit's volume rises to
/// `min(100, round(L / s))`; otherwise (a skin sound, which would rise with the volume) the volume
/// stays `L` and each mix is turned down only as far as it needs. Every mix is then trimmed, padded
/// or the blank (`rc_master::finish`). When `skip_same_slot_skin` is true, single-layer
/// default-skin roles matching `(file.set, file.role)` at full object volume (with no bare
/// `<sound>.*` file in `folder`) are omitted and recorded in `skin_slots`.
#[allow(clippy::too_many_arguments)]
pub fn render_role_merge(
    source: &Hitsounds,
    target: &Hitsounds,
    merge: &RoleMerge,
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    skip_same_slot_skin: bool,
    folder: &FolderIndex,
    cancel: &dyn Fn() -> bool,
) -> Result<RenderedRoleMerge, String> {
    let loudest = merge.volume;
    let cues = |file: &RoleFile, volume: f32, clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>| {
        file.layers
            .iter()
            .map(|(identity, v)| {
                Ok(ScheduledSound {
                    at_ms: 0.0,
                    end_ms: None,
                    clip: load_clip(source, Some(target), identity, resolve_lane_path, clips, None, cancel)?,
                    gain: *v as f32 / volume,
                    strip_id: 0,
                    shape: Default::default(),
                })
            })
            .collect::<Result<Vec<_>, String>>()
    };
    let mut kinds = Vec::with_capacity(merge.files.len());
    for file in &merge.files {
        kinds.push(if skip_same_slot_skin && is_redundant_skin_slot(source, target, file, loudest, folder) {
            RoleKind::Skin
        } else {
            match file.layers.as_slice() {
                [(_, v)] if *v == loudest => RoleKind::Copy,
                [(identity, _)] if plays_default(source, Some(target), identity) => RoleKind::Default,
                _ => RoleKind::Mix(rc_master::mix_unclamped(cues(file, loudest as f32, clips)?, cancel)?),
            }
        });
    }
    let ceiling = rc_master::ceiling(MixFormat::Wav16);
    let headrooms = |kinds: &[RoleKind]| -> Vec<f32> {
        kinds.iter().map(|kind| if let RoleKind::Mix(pcm) = kind { rc_master::headroom(pcm, ceiling) } else { 1.0 }).collect()
    };
    let mut scales = headrooms(&kinds);
    // A skin sound baked into a mix is already turned down with it. Only a
    // separate default sound would get louder when the object's volume rises.
    let separate_default = merge.files.iter().any(|file| matches!(file.layers.as_slice(), [(identity, _)] if plays_default(source, Some(target), identity)));
    let make_up = scales.iter().any(|&s| s < 1.0) && merge.has_hitnormal() && !separate_default;
    if make_up {
        // The raised volume would play a copied sound louder than drawn: it is turned down too.
        for (file, kind) in merge.files.iter().zip(kinds.iter_mut()) {
            if matches!(kind, RoleKind::Copy) {
                *kind = RoleKind::Mix(rc_master::mix_unclamped(cues(file, loudest as f32, clips)?, cancel)?);
            }
        }
        scales = headrooms(&kinds);
    }
    let together = scales.iter().copied().fold(1.0_f32, f32::min);
    // A `.osu` sound volume over 100 (osu! reads it as written) is never lowered and cannot rise.
    let volume = if make_up { ((loudest as f32 / together).round() as i32).clamp(loudest, loudest.max(100)) } else { loudest };
    let mut rendered =
        RenderedRoleMerge { volume, files: Vec::with_capacity(merge.files.len()), with_margin: Vec::new(), notes: Vec::new(), skin_slots: BTreeSet::new() };
    for (orig_idx, (file, kind)) in merge.files.iter().zip(kinds).enumerate() {
        let mut with_margin = None;
        let (output, notes) = match kind {
            RoleKind::Skin => {
                rendered.skin_slots.insert((file.set, file.role));
                continue;
            }
            RoleKind::Copy => {
                let [(identity, _)] = file.layers.as_slice() else { unreachable!("a copy has one sound") };
                let lane = source.lane(identity).or_else(|| target.lane(identity)).ok_or("Sample mix lane is missing")?;
                let path = resolve_lane_path(lane).map_err(|error| format!("Could not mix {}: {error}", lane_name(identity)))?;
                let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_else(|| "wav".into());
                let bytes = fs::read(&path).map_err(|error| format!("Reading {}: {error}", lane_name(identity)))?;
                ((file.set, file.role, extension, bytes), MixNotes::default())
            }
            RoleKind::Default => ((file.set, file.role, "wav".to_string(), render(cues(file, volume as f32, clips)?, cancel)?), MixNotes::default()),
            RoleKind::Mix(pcm) => {
                let scale = if make_up { together } else { scales[orig_idx] };
                let mut finished = rc_master::finish(pcm, scale);
                // The sound plays at `volume × scale` of the drawn `L`.
                finished.notes.quieter_db = if finished.silent { 0.0 } else { rc_master::quieter_db(volume as f32 * scale / loudest as f32) };
                let (extension, bytes) = rc_master::encode(&finished, MixFormat::Wav16)?;
                with_margin = rc_master::encode_with_margin(&finished, MixFormat::Wav16)?;
                ((file.set, file.role, extension.to_string(), bytes), finished.notes)
            }
        };
        rendered.files.push((orig_idx, output));
        rendered.with_margin.push(with_margin);
        rendered.notes.push(notes);
    }
    Ok(rendered)
}

/// The per-role merge as dawsu! rendered it before mastering (raise the volume when a mix would
/// clip, no trim, no blank). Save keeps an unchanged hit's earlier files when these bytes are
/// already on disk (owner Q11, 2026-12-10), so re-saving never re-makes them.
#[allow(clippy::too_many_arguments)]
pub fn render_role_merge_unmastered(
    source: &Hitsounds,
    target: &Hitsounds,
    merge: &RoleMerge,
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>,
    skip_same_slot_skin: bool,
    folder: &FolderIndex,
    cancel: &dyn Fn() -> bool,
) -> Result<RenderedRoleMerge, String> {
    let loudest = merge.volume;
    let cues = |file: &RoleFile, volume: f32, clips: &mut HashMap<SampleIdentity, Arc<AudioClip>>| {
        file.layers
            .iter()
            .map(|(identity, v)| {
                Ok(ScheduledSound {
                    at_ms: 0.0,
                    end_ms: None,
                    clip: load_clip(source, Some(target), identity, resolve_lane_path, clips, None, cancel)?,
                    gain: *v as f32 / volume,
                    strip_id: 0,
                    shape: Default::default(),
                })
            })
            .collect::<Result<Vec<_>, String>>()
    };
    // Peaks are measured at a gain that cannot reach full scale, since the mixer clamps.
    let mut peak = 0.0_f32;
    for file in merge.files.iter().filter(|file| file.layers.len() > 1) {
        let down = (loudest * file.layers.len() as i32) as f32;
        let samples = mix(cues(file, down, clips)?, cancel)?;
        let file_peak = samples.iter().fold(0.0_f32, |p, s| p.max(s.abs())) * file.layers.len() as f32;
        peak = peak.max(file_peak);
    }
    let volume = if peak > 1.0 { ((loudest as f32 * peak - 1e-3).ceil() as i32).clamp(loudest, loudest.max(100)) } else { loudest };
    let mut files = Vec::with_capacity(merge.files.len());
    let mut skin_slots = BTreeSet::new();
    for (orig_idx, file) in merge.files.iter().enumerate() {
        if skip_same_slot_skin && is_redundant_skin_slot(source, target, file, volume, folder) {
            skin_slots.insert((file.set, file.role));
            continue;
        }
        let output = match file.layers.as_slice() {
            [(identity, v)] if *v == volume => {
                let lane = source.lane(identity).or_else(|| target.lane(identity)).ok_or("Sample mix lane is missing")?;
                let path = resolve_lane_path(lane).map_err(|error| format!("Could not mix {}: {error}", lane_name(identity)))?;
                let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_else(|| "wav".into());
                let bytes = fs::read(&path).map_err(|error| format!("Reading {}: {error}", lane_name(identity)))?;
                (file.set, file.role, extension, bytes)
            }
            _ => (file.set, file.role, "wav".to_string(), render(cues(file, volume as f32, clips)?, cancel)?),
        };
        files.push((orig_idx, output));
    }
    let notes = vec![MixNotes::default(); files.len()];
    let with_margin = vec![None; files.len()];
    Ok(RenderedRoleMerge { volume, files, with_margin, notes, skin_slots })
}

fn is_redundant_skin_slot(source: &Hitsounds, target: &Hitsounds, file: &RoleFile, volume: i32, folder: &FolderIndex) -> bool {
    let [(identity, v)] = file.layers.as_slice() else {
        return false;
    };
    if *v != volume || folder_has_bare_hitsound(folder, file.role) {
        return false;
    }
    let Some(lane) = source.lane(identity).or_else(|| target.lane(identity)) else {
        return false;
    };
    matches!(lane.source, LaneSource::Skin)
        && matches!(lane.plays_as(), SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } if set == file.set && role == file.role)
}

/// Renders a single slider-tick sample: the source file as it is (`passthrough`) unless
/// `bypass_passthrough` (the Auto-fix samples box), else one mastered file.
#[allow(clippy::too_many_arguments)]
pub fn render_tick_sample(
    source: &Hitsounds,
    layers: &[(SampleIdentity, i32)],
    resolve_lane_path: &dyn Fn(&Lane) -> Result<PathBuf, String>,
    passthrough: &dyn Fn() -> Option<(String, Vec<u8>)>,
    format: MixFormat,
    bypass_passthrough: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<(String, Vec<u8>), String> {
    if !bypass_passthrough && let Some((ext, bytes)) = passthrough() {
        return Ok((ext, bytes));
    }
    let mut clips = HashMap::new();
    let rendered = render_layers(source, None, layers, resolve_lane_path, &mut clips, format, None, cancel)?;
    Ok((rendered.extension.to_string(), rendered.bytes))
}

/// A digest of one Generate role set, each file named with its own extension (the blank is `.wav`).
pub fn role_waves_digest(waves: &[(SampleSet, Hitsound, Vec<u8>)], format: MixFormat) -> String {
    let mut data = Vec::new();
    for (bank, role, bytes) in waves {
        data.extend_from_slice(slot_name(*bank, *role).as_bytes());
        data.push(b'.');
        data.extend_from_slice(rc_master::extension_of(bytes, format).as_bytes());
        data.push(b':');
        data.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        data.extend_from_slice(bytes);
    }
    sha256_hex(&data)
}

/// The cues mixed and encoded as 16-bit WAV, clamped, unmastered.
pub fn render(cues: Vec<ScheduledSound>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    encode_format(&mix(cues, cancel)?, MixFormat::Wav16)
}

/// The cues mixed and encoded in `format`, clamped, unmastered.
pub fn render_format(cues: Vec<ScheduledSound>, format: MixFormat, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    encode_format(&mix(cues, cancel)?, format)
}

/// A default sound alone, encoded as it is (never mastered).
pub fn render_plain(cues: Vec<ScheduledSound>, format: MixFormat, cancel: &dyn Fn() -> bool) -> Result<RenderedMix, String> {
    Ok(RenderedMix { bytes: render_format(cues, format, cancel)?, extension: format.extension(), with_margin: None, notes: MixNotes::default() })
}

/// The cues mixed at the mix sample rate, interleaved, each value within full scale.
pub fn mix(cues: Vec<ScheduledSound>, cancel: &dyn Fn() -> bool) -> Result<Vec<f32>, String> {
    let at_frame = |ms: f64| (ms * f64::from(MIX_SAMPLE_RATE) / 1000.0).ceil() as u64;
    let mut frames = 0;
    for cue in &cues {
        if cue.clip.channels == 0 || cue.clip.sample_rate == 0 {
            return Err("Sample clip has invalid audio format (zero channels or sample rate).".into());
        }
        let start = at_frame(cue.at_ms);
        let end = if let Some(end_ms) = cue.end_ms {
            if !end_ms.is_finite() || end_ms <= cue.at_ms {
                return Err("Sample loop must have a finite duration".into());
            }
            at_frame(end_ms)
        } else {
            let source_frames = cue.source_frames() as u64;
            let resampled = (source_frames * u64::from(MIX_SAMPLE_RATE)).div_ceil(u64::from(cue.clip.sample_rate));
            start.saturating_add(resampled)
        };
        frames = frames.max(end);
    }
    let frames = usize::try_from(frames).map_err(|_| "Sample mix is too long")?;
    // The WAV size limit is checked before mixing, so nothing too long is rendered.
    frames
        .checked_mul(MIX_CHANNELS * 2)
        .and_then(|size| u32::try_from(size).ok())
        .filter(|size| *size <= u32::MAX - 36)
        .ok_or("Sample mix is too long for a WAV file")?;
    let mut out = Vec::new();
    out.try_reserve_exact(frames * MIX_CHANNELS).map_err(|error| error.to_string())?;
    let mut mixer = Mixer::new(MIX_SAMPLE_RATE);
    mixer.limiter_enabled = false;
    mixer.cues = cues;
    mixer.playing = true;
    let mut block = [0.0; 1024 * MIX_CHANNELS];
    for start in (0..frames).step_by(1024) {
        if cancel() {
            return Err("Save cancelled during sample mixing".into());
        }
        let samples = &mut block[..(frames - start).min(1024) * MIX_CHANNELS];
        mixer.render(samples, MIX_CHANNELS);
        out.extend_from_slice(samples);
    }
    Ok(out)
}

pub fn encode_format(samples: &[f32], format: MixFormat) -> Result<Vec<u8>, String> {
    match format {
        MixFormat::Wav16 => encode_wav16(samples),
        MixFormat::Wav32f => encode_wav32f(samples),
        MixFormat::OggVorbis => crate::encode_mix_ogg(samples, MIX_SAMPLE_RATE),
    }
}

fn wav_data_size(sample_count: usize, bytes_per_sample: usize) -> Result<u32, String> {
    sample_count
        .checked_mul(bytes_per_sample)
        .and_then(|size| u32::try_from(size).ok())
        .filter(|size| *size <= u32::MAX - 36)
        .ok_or_else(|| "Sample mix is too long for a WAV file".into())
}

/// A 16-bit PCM WAV of interleaved samples at the mix sample rate.
pub fn encode_wav16(samples: &[f32]) -> Result<Vec<u8>, String> {
    let data_size = wav_data_size(samples.len(), 2)?;
    let mut wav = Vec::new();
    wav.try_reserve_exact(44 + data_size as usize).map_err(|error| error.to_string())?;
    wav.extend(b"RIFF");
    wav.extend((36 + data_size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend((MIX_CHANNELS as u16).to_le_bytes());
    wav.extend(MIX_SAMPLE_RATE.to_le_bytes());
    wav.extend((MIX_SAMPLE_RATE * MIX_CHANNELS as u32 * 2).to_le_bytes());
    wav.extend((MIX_CHANNELS as u16 * 2).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data_size.to_le_bytes());
    for &value in samples {
        let safe = if value.is_finite() { value } else { 0.0 };
        wav.extend(((safe * 32768.0).round() as i16).to_le_bytes());
    }
    Ok(wav)
}

/// An IEEE 754 32-bit float WAV of interleaved samples at the mix sample rate.
pub fn encode_wav32f(samples: &[f32]) -> Result<Vec<u8>, String> {
    encode_sample_wav32f(samples, MIX_SAMPLE_RATE, MIX_CHANNELS)
}

/// Lossless PCM for a one-shot at its original sample rate and channel count.
pub fn encode_sample_wav32f(samples: &[f32], rate: u32, channels: usize) -> Result<Vec<u8>, String> {
    if !(1..=2).contains(&channels) || rate == 0 || !samples.len().is_multiple_of(channels) {
        return Err("Invalid WAV format.".into());
    }
    let byte_rate = rate.checked_mul(channels as u32 * 4).ok_or("WAV rate too high.")?;
    let data_size = wav_data_size(samples.len(), 4)?;
    let mut wav = Vec::new();
    wav.try_reserve_exact(44 + data_size as usize).map_err(|error| error.to_string())?;
    wav.extend(b"RIFF");
    wav.extend((36 + data_size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(3u16.to_le_bytes()); // IEEE float
    wav.extend((channels as u16).to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend(byte_rate.to_le_bytes());
    wav.extend((channels as u16 * 4).to_le_bytes());
    wav.extend(32u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data_size.to_le_bytes());
    for &value in samples {
        let safe = if value.is_finite() { value } else { 0.0 };
        wav.extend(safe.to_le_bytes());
    }
    Ok(wav)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-export/unit/mixdown.rs"]
mod tests;
