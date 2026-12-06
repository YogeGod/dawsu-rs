//! Keysound sample rendering, moved out of `keysound_session.rs`: the MIDI events for one
//! sample, and the SoundFont, VST3 and built-in synth renders of the sample manifest.

use super::{KEYSOUND_RENDER_RATE, load_cached_soundfont, render_soundfont_chord};
use crate::Application;
use crate::bounce_plan::BounceCancelToken;
use dawsu_audio::AudioClip;
use dawsu_audio_instruments::{MidiEvent, SampleInstrument};
use dawsu_keysounding::generate::SampleManifestEntry;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) fn synth_chord_clip(pitches: &[u8], velocity: u8, duration_ms: f64) -> Arc<AudioClip> {
    let notes: &[u8] = if pitches.is_empty() { &[60] } else { pitches };
    let sample_rate = KEYSOUND_RENDER_RATE;
    let dur_ms = duration_ms.clamp(40.0, 10_000.0);
    let frames = ((dur_ms / 1000.0) * f64::from(sample_rate)) as usize;
    let dur_sec = (dur_ms / 1000.0).max(0.04);
    let decay_rate = (3.5 / dur_sec).clamp(0.8, 10.0);
    let amp = (f64::from(velocity.clamp(1, 127)) / 127.0) * (0.28 / (notes.len() as f64).sqrt());
    let freqs: Vec<f64> = notes
        .iter()
        .map(|&p| 440.0 * 2.0_f64.powf((f64::from(p.min(127)) - 69.0) / 12.0))
        .collect();
    let mut samples = Vec::with_capacity(frames * 2);
    let release_frames = ((0.015 * f64::from(sample_rate)) as usize).min(frames / 4).max(1);
    for i in 0..frames {
        let t = i as f64 / f64::from(sample_rate);
        let attack = (t / 0.005).min(1.0);
        let decay = (-t * decay_rate).exp();
        let release = if frames.saturating_sub(i) < release_frames {
            frames.saturating_sub(i) as f64 / release_frames as f64
        } else {
            1.0
        };
        let env = attack * decay * release;
        let mut sum = 0.0f64;
        for &freq in &freqs {
            let phase = 2.0 * std::f64::consts::PI * freq * t;
            sum += phase.sin() * 0.75 + (phase * 2.0).sin() * 0.25;
        }
        let v = (sum * amp * env).clamp(-1.0, 1.0) as f32;
        samples.push(v);
        samples.push(v);
    }
    Arc::new(AudioClip {
        samples,
        channels: 2,
        sample_rate,
    })
}

pub(crate) enum PreparedKeysoundTrack {
    SoundFont {
        path: PathBuf,
        cached: Option<Arc<SampleInstrument>>,
        preset_index: usize,
    },
    Vst3 {
        host_exe: PathBuf,
        shm_name: String,
        plugin_path: PathBuf,
        plugin_uid: Option<String>,
        saved_state: Option<String>,
        channel: u8,
    },
    Synth,
}

pub(crate) struct PreparedKeysoundRenderJob {
    pub(crate) manifest: Vec<SampleManifestEntry>,
    pub(crate) track_targets: BTreeMap<u64, (Vec<usize>, PreparedKeysoundTrack)>,
}

pub(crate) fn prepare_keysound_render_job(
    app: &mut Application,
    manifest: &[SampleManifestEntry],
) -> Result<PreparedKeysoundRenderJob, String> {
    let mut by_track: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (idx, entry) in manifest.iter().enumerate() {
        by_track.entry(entry.track_id).or_default().push(idx);
    }
    let mut track_targets = BTreeMap::new();
    for (tid, indices) in by_track {
        let live_id = app.keysound_history.track_instances.get(&tid).cloned();
        let track_meta = app
            .keysounds
            .document
            .tracks
            .iter()
            .find(|t| t.id == tid)
            .map(|t| {
                (
                    t.channel,
                    t.instrument.soundfont_path.clone(),
                    t.instrument.vst3_plugin_uid.clone(),
                    t.instrument.vst3_state_b64.clone(),
                    t.instrument.program.unwrap_or(0) as usize,
                )
            });

        let target = if let Some(sf_path_str) = track_meta.as_ref().and_then(|m| m.1.as_deref())
            && SampleInstrument::is_soundfont_path(Path::new(sf_path_str))
            && Path::new(sf_path_str).is_file()
        {
            let path = PathBuf::from(sf_path_str);
            let cached = app.keysound_history.soundfont_cache.get(&path).cloned();
            let preset_index = track_meta.as_ref().map_or(0, |m| m.4);
            PreparedKeysoundTrack::SoundFont {
                path,
                cached,
                preset_index,
            }
        } else {
            let vst3_info = live_id
                .as_deref()
                .and_then(|id| app.vst3.instance_info(id))
                .or_else(|| {
                    track_meta.as_ref().and_then(|(_, path, uid, _, _)| {
                        let raw = path.as_deref()?;
                        if raw.to_ascii_lowercase().ends_with(".vst3") || Path::new(raw).exists() {
                            Some((PathBuf::from(raw), uid.clone()))
                        } else {
                            None
                        }
                    })
                });
            if let Some((plugin_path, plugin_uid)) = vst3_info
                && let Ok(host_exe) = app.vst3.host_executable()
            {
                let channel = track_meta.as_ref().map_or(0, |m| m.0);
                let live_state = live_id
                    .as_deref()
                    .and_then(|id| app.vst3.get_plugin_state(id).ok())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        track_meta
                            .as_ref()
                            .and_then(|m| m.3.as_deref())
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                    });
                PreparedKeysoundTrack::Vst3 {
                    host_exe,
                    shm_name: app.vst3.next_shm_name(),
                    plugin_path,
                    plugin_uid,
                    saved_state: live_state,
                    channel,
                }
            } else {
                PreparedKeysoundTrack::Synth
            }
        };
        track_targets.insert(tid, (indices, target));
    }
    Ok(PreparedKeysoundRenderJob {
        manifest: manifest.to_vec(),
        track_targets,
    })
}

pub(crate) type RenderedManifestClips = (Vec<Vec<f32>>, Vec<(PathBuf, Arc<SampleInstrument>)>);

pub(crate) fn render_manifest_clips_standalone(
    job: &PreparedKeysoundRenderJob,
    cancel: &BounceCancelToken,
) -> Result<RenderedManifestClips, String> {
    let mut clips: Vec<Option<Vec<f32>>> = vec![None; job.manifest.len()];
    let mut newly_loaded_sf = Vec::new();
    for (indices, target) in job.track_targets.values() {
        if cancel.is_cancelled() {
            return Err("Render cancelled.".into());
        }
        match target {
            PreparedKeysoundTrack::SoundFont {
                path,
                cached,
                preset_index,
            } => {
                let instrument = match cached {
                    Some(inst) => inst.clone(),
                    None => {
                        let loaded = Arc::new(SampleInstrument::load(path)?);
                        newly_loaded_sf.push((path.clone(), loaded.clone()));
                        loaded
                    }
                };
                for &idx in indices {
                    if cancel.is_cancelled() {
                        return Err("Render cancelled.".into());
                    }
                    let entry = &job.manifest[idx];
                    let samples = render_soundfont_chord(
                        &instrument,
                        *preset_index,
                        &entry.chord_pitches,
                        entry.velocity,
                        entry.duration_ms,
                        KEYSOUND_RENDER_RATE,
                    )?;
                    clips[idx] = Some(if samples.is_empty() {
                        synth_chord_clip(&entry.chord_pitches, entry.velocity, entry.duration_ms)
                            .samples
                            .clone()
                    } else {
                        samples
                    });
                }
            }
            PreparedKeysoundTrack::Vst3 {
                host_exe,
                shm_name,
                plugin_path,
                plugin_uid,
                saved_state,
                channel,
            } => {
                let batches: Vec<Vec<MidiEvent>> = indices
                    .iter()
                    .map(|&idx| {
                        let entry = &job.manifest[idx];
                        chord_midi_events(
                            *channel,
                            &entry.chord_pitches,
                            entry.velocity,
                            entry.duration_ms,
                            KEYSOUND_RENDER_RATE,
                        )
                    })
                    .collect();
                let tmp_dir = std::env::temp_dir().join(format!(
                    "dawsu-ks-vst3-{}-{}",
                    std::process::id(),
                    shm_name
                ));
                let rendered = crate::vst3::render_midi_batches_standalone(
                    host_exe.clone(),
                    shm_name.clone(),
                    tmp_dir,
                    plugin_path.clone(),
                    plugin_uid.clone(),
                    saved_state.clone(),
                    &batches,
                    KEYSOUND_RENDER_RATE,
                    Some(cancel),
                )
                .map_err(|e| e.to_string())?;
                for (&idx, buf) in indices.iter().zip(rendered) {
                    clips[idx] = Some(buf);
                }
            }
            PreparedKeysoundTrack::Synth => {
                for &idx in indices {
                    if cancel.is_cancelled() {
                        return Err("Render cancelled.".into());
                    }
                    let entry = &job.manifest[idx];
                    clips[idx] = Some(
                        synth_chord_clip(&entry.chord_pitches, entry.velocity, entry.duration_ms)
                            .samples
                            .clone(),
                    );
                }
            }
        }
    }
    Ok((
        clips.into_iter().map(|c| c.unwrap_or_default()).collect(),
        newly_loaded_sf,
    ))
}
pub(crate) fn synth_note_clip(pitch: u8, velocity: u8, duration_ms: f64) -> Arc<AudioClip> {
    synth_chord_clip(&[pitch], velocity, duration_ms)
}

pub(super) fn chord_midi_events(
    channel: u8,
    pitches: &[u8],
    velocity: u8,
    duration_ms: f64,
    sample_rate: u32,
) -> Vec<MidiEvent> {
    let notes: &[u8] = if pitches.is_empty() { &[60] } else { pitches };
    let ch = channel & 0x0F;
    let vel = velocity.clamp(1, 127);
    let off_frame = ((duration_ms.clamp(20.0, 10_000.0) / 1000.0) * f64::from(sample_rate.max(1)))
        .round()
        .max(1.0) as u64;
    let mut events = Vec::with_capacity(notes.len() * 2);
    for &p in notes {
        events.push(MidiEvent {
            frame: 0,
            status: 0x90 | ch,
            data1: p.min(127),
            data2: vel,
        });
    }
    for &p in notes {
        events.push(MidiEvent {
            frame: off_frame,
            status: 0x80 | ch,
            data1: p.min(127),
            data2: 0,
        });
    }
    events
}

/// Renders every manifest entry through its track's assigned VST3 instrument when available,
/// falling back to the built-in synth only for unassigned tracks or when the sidecar is unavailable.
pub(super) fn render_manifest_clips(
    app: &mut Application,
    manifest: &[SampleManifestEntry],
    cancel: &BounceCancelToken,
) -> Result<Vec<Vec<f32>>, String> {
    let mut clips: Vec<Option<Vec<f32>>> = vec![None; manifest.len()];
    let mut by_track: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (idx, entry) in manifest.iter().enumerate() {
        by_track.entry(entry.track_id).or_default().push(idx);
    }

    for (tid, indices) in by_track {
        if cancel.is_cancelled() {
            return Err("Render cancelled.".into());
        }
        let live_id = app.keysound_history.track_instances.get(&tid).cloned();
        let track_meta = app
            .keysounds
            .document
            .tracks
            .iter()
            .find(|t| t.id == tid)
            .map(|t| {
                (
                    t.channel,
                    t.instrument.soundfont_path.clone(),
                    t.instrument.vst3_plugin_uid.clone(),
                    t.instrument.vst3_state_b64.clone(),
                    t.instrument.program.unwrap_or(0) as usize,
                )
            });

        // Pure-Rust SoundFont / SFZ rendering works on all platforms without a VST3 sidecar.
        if let Some(sf_path_str) = track_meta.as_ref().and_then(|m| m.1.as_deref())
            && SampleInstrument::is_soundfont_path(Path::new(sf_path_str))
            && Path::new(sf_path_str).is_file()
        {
            let preset_index = track_meta.as_ref().map_or(0, |m| m.4);
            let instrument = load_cached_soundfont(app, Path::new(sf_path_str))?;
            for idx in indices {
                if cancel.is_cancelled() {
                    return Err("Render cancelled.".into());
                }
                let entry = &manifest[idx];
                let samples = render_soundfont_chord(
                    &instrument,
                    preset_index,
                    &entry.chord_pitches,
                    entry.velocity,
                    entry.duration_ms,
                    KEYSOUND_RENDER_RATE,
                )?;
                clips[idx] = Some(if samples.is_empty() {
                    synth_chord_clip(&entry.chord_pitches, entry.velocity, entry.duration_ms)
                        .samples
                        .clone()
                } else {
                    samples
                });
            }
            continue;
        }

        let vst3_info = live_id
            .as_deref()
            .and_then(|id| app.vst3.instance_info(id))
            .or_else(|| {
                track_meta.as_ref().and_then(|(_, path, uid, _, _)| {
                    let raw = path.as_deref()?;
                    if raw.to_ascii_lowercase().ends_with(".vst3") || Path::new(raw).exists() {
                        Some((PathBuf::from(raw), uid.clone()))
                    } else {
                        None
                    }
                })
            });

        let channel = track_meta.as_ref().map_or(0, |m| m.0);
        let saved_state = track_meta.as_ref().and_then(|m| m.3.as_deref());

        if let Some((plugin_path, plugin_uid)) = vst3_info
            && app.vst3.is_sidecar_available()
        {
            let batches: Vec<Vec<MidiEvent>> = indices
                .iter()
                .map(|&idx| {
                    let entry = &manifest[idx];
                    chord_midi_events(
                        channel,
                        &entry.chord_pitches,
                        entry.velocity,
                        entry.duration_ms,
                        KEYSOUND_RENDER_RATE,
                    )
                })
                .collect();
            let rendered = app
                .vst3
                .render_midi_batches_via_vst3(
                    crate::vst3::Vst3RenderTarget {
                        live_instance_id: live_id.as_deref(),
                        plugin_path: &plugin_path,
                        plugin_uid,
                        saved_state_b64: saved_state,
                    },
                    &batches,
                    KEYSOUND_RENDER_RATE,
                    Some(cancel),
                )
                .map_err(|e| e.to_string())?;
            for (&idx, buf) in indices.iter().zip(rendered) {
                clips[idx] = Some(buf);
            }
            continue;
        }

        for idx in indices {
            if cancel.is_cancelled() {
                return Err("Render cancelled.".into());
            }
            let entry = &manifest[idx];
            clips[idx] = Some(
                synth_chord_clip(&entry.chord_pitches, entry.velocity, entry.duration_ms)
                    .samples
                    .clone(),
            );
        }
    }

    Ok(clips.into_iter().map(|c| c.unwrap_or_default()).collect())
}

