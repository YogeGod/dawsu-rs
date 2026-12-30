//! Keysounds solo and mute rules, playback cues and batch note edits.

use crate::Application;
use dawsu_audio::{AudioClip, STRIP_HITSOUNDS, ScheduledSound};
use dawsu_audio_instruments::SampleInstrument;
use dawsu_keysounding::{KeysoundDocument, KeysoundNote};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// Returns whether any keysound track is currently soloed while Keysounds playback is active.
pub(crate) fn has_keysound_solo(app: &Application) -> bool {
    app.keysound.keysounds_playback && app.keysound.keysounds.document.tracks.iter().any(|t| t.solo)
}

pub(crate) fn song_muted_by_solo(app: &Application) -> bool {
    (!app.playback.solo.is_empty() || app.playback.hitsounds_solo || has_keysound_solo(app)) && !app.playback.song_solo
}

/// Returns whether transport playback should zero the shared hitsound/keysound bus gain
/// (only when Song is soloed with no hitsound, lane, or keysound solo active).
pub(crate) fn hitsound_bus_muted_by_solo(app: &Application) -> bool {
    app.playback.song_solo && !app.playback.hitsounds_solo && app.playback.solo.is_empty() && !has_keysound_solo(app)
}

/// Returns `(include_hitsounds, include_keysounds)` for transport cue scheduling under active solos.
pub(crate) fn transport_cue_visibility(app: &Application) -> (bool, bool) {
    let ks_solo = has_keysound_solo(app);
    let any_hs_solo = app.playback.hitsounds_solo || !app.playback.solo.is_empty();
    let include_hitsounds = any_hs_solo || (!app.playback.song_solo && !ks_solo);
    let include_keysounds = app.keysound.keysounds_playback && (ks_solo || (!app.playback.song_solo && !any_hs_solo));
    (include_hitsounds, include_keysounds)
}

pub(crate) fn is_track_audible(doc: &KeysoundDocument, track_id: u64) -> bool {
    let Some(track) = doc.tracks.iter().find(|t| t.id == track_id) else {
        return false;
    };
    if track.muted {
        return false;
    }
    let any_solo = doc.tracks.iter().any(|t| t.solo);
    !any_solo || track.solo
}

/// Synchronizes live audition voices, pending preview channels, and transport playback after a
/// keysound document mutation (especially Mute/Solo toggles, undo/redo, and track deletion).
pub(crate) fn on_document_changed(app: &mut Application, stop_voices: bool) {
    if stop_voices {
        app.jobs.async_jobs.keysounds_preview_rx = None;
        app.live_keysound_all_notes_off();
        if let Some(audio) = app.playback.audio.as_ref() {
            audio.stop_auditions();
        }
    }
    app.sync_keysound_vst_schedules();
    if stop_voices || app.keysound.keysounds_playback {
        app.sync_audio();
    }
}

/// True when two paths name the same file, ignoring upper/lower case as the Windows and macOS
/// file systems do, so a `[Keysounds]` name that differs from the open difficulty only in case
/// still counts as the open difficulty.
pub(crate) fn same_file_name(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// How loud a note plays, 0 to 1. An SF2 or SFZ file answers the velocity with a curve, the built-in
/// synth and plug-ins answer it evenly.
pub(crate) fn note_loudness(velocity: u8, soundfont: bool) -> f32 {
    let even = f32::from(velocity.clamp(1, 127)) / 127.0;
    if soundfont { even.powf(1.5) } else { even.max(0.05) }
}

/// Longest live cue, as the bounce's clamp (`keysound_session/render.rs`), so a long pedal
/// hold rings as long in playback as in the bounce.
const CUE_MAX_MS: f64 = 10_000.0;

/// Cue lengths past 2 s: long pedal holds share these few clips per pitch, so a pedal-heavy
/// import does not synthesize (and hold in memory) a multi-second clip for every note. Past
/// about 4 s the synth's decay is fixed and the tail is below 3 %, so the rounding is quiet.
const LONG_CUE_MS: [u32; 5] = [2000, 3000, 4500, 6500, 10_000];

/// The cue length a clip is synthesized for: 25 ms steps up to 2 s (never below 50 ms), then
/// the longest of `LONG_CUE_MS` that does not pass the sounding end (never longer than the sound).
fn cue_bucket_ms(dur_ms: f64) -> u32 {
    if dur_ms <= 2000.0 {
        return ((dur_ms / 25.0).round() as u32).max(2) * 25;
    }
    LONG_CUE_MS.into_iter().filter(|&len| f64::from(len) <= dur_ms).max().unwrap_or(2000)
}

/// Clips not used by the latest cue build are dropped, oldest first, past this many bytes.
const CUE_CLIP_CACHE_BYTES: usize = 64 * 1024 * 1024;

/// Which offline synthesizer produces a cached playback cue clip.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ClipSource {
    SampleGroup { path: PathBuf, preset: usize, notes: Vec<(u8, u8, u32, u32)> },
    Played { frames: u32, pizzicato: bool },
    Synth,
    SoundFont { path: PathBuf, preset_index: usize },
}

/// A cue clip key: `(source, pitch, cue length ms)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ClipKey {
    source: ClipSource,
    pitch: u8,
    len_ms: u32,
}

/// One background synthesis run: the keys it was given and where its clips arrive.
#[derive(Debug)]
struct SynthBatch {
    keys: Vec<ClipKey>,
    rx: mpsc::Receiver<(ClipKey, Arc<AudioClip>)>,
}

/// Synth and SoundFont/SFZ clips for live Keysounds cues keyed by `(source, pitch, cue length ms)`,
/// kept between `sync_audio` calls so an edit only synthesizes the clips it newly needs.
/// Clips the latest build uses are always kept; unused ones are dropped past `cap_bytes`.
/// A build never synthesizes: missing clips go to a background worker, and the cues that need
/// them are left out until `Application::poll_keysound_cue_clips` drains them and resyncs.
#[derive(Debug)]
pub(crate) struct CueClipCache {
    clips: HashMap<ClipKey, (Arc<AudioClip>, u64)>,
    bytes: usize,
    build: u64,
    cap_bytes: usize,
    /// Clips received from the worker (counted on arrival, so a test can wait and then count).
    synthesized: u64,
    /// Keys a worker is synthesizing, with the build that asked for them.
    pending: HashMap<ClipKey, u64>,
    /// Keys the current build misses that no worker has yet.
    misses: Vec<ClipKey>,
    batches: Vec<SynthBatch>,
    /// Clips arrived that no cue build has used yet: playback needs a resync.
    unsynced: bool,
}

impl Default for CueClipCache {
    fn default() -> Self {
        Self {
            clips: HashMap::new(),
            bytes: 0,
            build: 0,
            cap_bytes: CUE_CLIP_CACHE_BYTES,
            synthesized: 0,
            pending: HashMap::new(),
            misses: Vec::new(),
            batches: Vec::new(),
            unsynced: false,
        }
    }
}

impl CueClipCache {
    fn clip_bytes(clip: &AudioClip) -> usize {
        clip.samples.len() * std::mem::size_of::<f32>()
    }

    /// Drops every clip, for when no cue build will use them (Keysounds playback off). Running
    /// workers are cut off, so a late clip cannot fill the cache again.
    fn clear(&mut self) {
        self.clips.clear();
        self.bytes = 0;
        self.pending.clear();
        self.misses.clear();
        self.batches.clear();
        self.unsynced = false;
    }

    /// Whether there are clips of the SF2 or SFZ file at `path`.
    pub(crate) fn plays(&self, path: &std::path::Path) -> bool {
        let mut keys = self.clips.keys().chain(self.pending.keys());
        keys.any(|key| matches!(&key.source, ClipSource::SoundFont { path: own, .. }|ClipSource::SampleGroup{path:own,..} if own == path))
    }

    /// Drops every clip, and the next poll asks for them again.
    pub(crate) fn make_again(&mut self) {
        self.clear();
        self.unsynced = true;
    }

    /// Starts a cue build: takes in finished clips first (this build uses every clip that has
    /// arrived, so no resync is owed for them); clips not fetched before `finish_build` count as
    /// unused.
    fn start_build(&mut self) {
        self.drain();
        self.unsynced = false;
        self.build += 1;
    }

    /// The clip for a key, or `None` when it is not synthesized yet (then a worker gets it at
    /// `finish_build`). Never synthesizes on the calling thread.
    fn get(&mut self, source: ClipSource, pitch: u8, len_ms: u32) -> Option<Arc<AudioClip>> {
        let build = self.build;
        let key = ClipKey { source, pitch, len_ms };
        if let Some((clip, used)) = self.clips.get_mut(&key) {
            *used = build;
            return Some(clip.clone());
        }
        if let std::collections::hash_map::Entry::Vacant(slot) = self.pending.entry(key.clone()) {
            slot.insert(build);
            self.misses.push(key);
        }
        None
    }

    /// Sends this build's misses to a background worker, then drops unused clips, least
    /// recently used first, until the cache fits `cap_bytes`.
    fn finish_build(&mut self, preloaded_sf: HashMap<PathBuf, Arc<SampleInstrument>>) {
        self.spawn_worker(preloaded_sf);
        if self.bytes <= self.cap_bytes {
            return;
        }
        let mut unused: Vec<(ClipKey, u64)> =
            self.clips.iter().filter(|(_, (_, used))| *used < self.build).map(|(key, (_, used))| (key.clone(), *used)).collect();
        unused.sort_by_key(|&(_, used)| used);
        for (key, _) in unused {
            if self.bytes <= self.cap_bytes {
                break;
            }
            if let Some((clip, _)) = self.clips.remove(&key) {
                self.bytes -= Self::clip_bytes(&clip);
            }
        }
    }

    fn spawn_worker(&mut self, mut preloaded_sf: HashMap<PathBuf, Arc<SampleInstrument>>) {
        if self.misses.is_empty() {
            return;
        }
        let keys = std::mem::take(&mut self.misses);
        let (tx, rx) = mpsc::channel();
        let work = keys.clone();
        let spawned = std::thread::Builder::new().name("keysound-cue-synth".into()).spawn(move || {
            let mut decoded = crate::keysound_session::DecodedSamples::default();
            for key in work {
                let clip = match &key.source {
                    ClipSource::SampleGroup { path, preset, notes } => {
                        let inst = preloaded_sf.get(path).cloned().or_else(|| SampleInstrument::load(path).ok().map(Arc::new));
                        let voices = notes
                            .iter()
                            .map(|&(pitch, velocity, offset, duration)| dawsu_keysounding::performance::Voice {
                                pitch,
                                velocity,
                                offset_ms: f64::from(offset) / 48.,
                                duration_ms: f64::from(duration) / 48.,
                                pizzicato: false,
                            })
                            .collect::<Vec<_>>();
                        let Some(samples) = inst.and_then(|i| crate::keysound_session::performance::sample_voices(&i, *preset, &voices, &mut decoded).ok())
                        else {
                            continue;
                        };
                        Arc::new(AudioClip { samples, channels: 2, sample_rate: 48000 })
                    }
                    ClipSource::Played { frames, pizzicato } => crate::keysound_session::performance::live_clip(key.pitch, *frames, *pizzicato),
                    ClipSource::Synth => crate::keysound_session::synth_note_clip(key.pitch, 127, f64::from(key.len_ms)),
                    ClipSource::SoundFont { path, preset_index } => {
                        let inst = preloaded_sf.get(path).cloned().or_else(|| {
                            SampleInstrument::load(path).ok().map(|loaded| {
                                let arc = Arc::new(loaded);
                                preloaded_sf.insert(path.clone(), Arc::clone(&arc));
                                arc
                            })
                        });
                        inst.and_then(|i| {
                            crate::keysound_session::render_soundfont_chord(&i, *preset_index, &[key.pitch], 127, f64::from(key.len_ms), 48_000, &mut decoded)
                                .ok()
                        })
                        .filter(|samples| !samples.is_empty())
                        .map(|samples| Arc::new(AudioClip { samples, channels: 2, sample_rate: 48_000 }))
                        .unwrap_or_else(|| crate::keysound_session::synth_note_clip(key.pitch, 127, f64::from(key.len_ms)))
                    }
                };
                if tx.send((key, clip)).is_err() {
                    return; // the cache was cleared: nobody wants the rest
                }
            }
        });
        if spawned.is_ok() {
            self.batches.push(SynthBatch { keys, rx });
        } else {
            // No worker: forget the keys so a later build asks again.
            for key in &keys {
                self.pending.remove(key);
            }
        }
    }

    /// Takes in every clip the workers have finished. A worker that is done (or panicked) is
    /// dropped and its keys that never arrived stop counting as pending, so a later build asks
    /// for them again.
    fn drain(&mut self) {
        let mut i = 0;
        while i < self.batches.len() {
            let finished = loop {
                match self.batches[i].rx.try_recv() {
                    Ok((key, clip)) => {
                        let Some(asked_by) = self.pending.remove(&key) else { continue };
                        self.synthesized += 1;
                        self.bytes += Self::clip_bytes(&clip);
                        if let Some((old, _)) = self.clips.insert(key, (clip, asked_by)) {
                            self.bytes -= Self::clip_bytes(&old);
                        }
                        self.unsynced = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break false,
                    Err(mpsc::TryRecvError::Disconnected) => break true,
                }
            };
            if finished {
                let batch = self.batches.swap_remove(i);
                for key in &batch.keys {
                    self.pending.remove(key);
                }
            } else {
                i += 1;
            }
        }
    }

    fn busy(&self) -> bool {
        !self.batches.is_empty()
    }
}

/// Builds scheduled transport playback cues for all audible, non-muted keysound notes when
/// Keysounds playback is active. The clips are at full velocity and come from [`CueClipCache`], which
/// says what happens to a note whose clip is not ready. Note velocity is applied
/// once via `ScheduledSound::gain`, as one-shots (`end_ms: None`, never looped).
pub(crate) fn scheduled_keysound_cues(app: &Application) -> Vec<ScheduledSound> {
    if !app.keysound.keysounds_playback {
        return Vec::new();
    }
    let mut cache = app.keysound.keysound_cue_clips.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.start_build();
    let mut cues = Vec::new();
    let mut preloaded_sf: HashMap<PathBuf, Arc<SampleInstrument>> = HashMap::new();
    let document = &app.keysound.keysounds.document;
    let assignments = document.assignments.iter().flat_map(|a| a.voices.iter().map(move |&v| ((a.track_id, v), a))).collect::<HashMap<_, _>>();
    let valid = crate::keysound_session::reference::file(app).is_ok_and(|map| document.validate_performance(map).is_ok());
    for track in &app.keysound.keysounds.document.tracks {
        if !is_track_audible(&app.keysound.keysounds.document, track.id) || app.keysound.keysound_vst.has_live_track(track.id) {
            continue;
        }
        let source = track
            .instrument
            .soundfont_path
            .as_deref()
            .filter(|p| SampleInstrument::is_soundfont_path(Path::new(p)) && Path::new(p).is_file())
            .map(|p| {
                let path = PathBuf::from(p);
                if let Some(inst) = app.keysound.keysound_history.soundfont_cache.get(&path) {
                    preloaded_sf.insert(path.clone(), Arc::clone(inst));
                }
                ClipSource::SoundFont { path, preset_index: track.instrument.program.unwrap_or(0) as usize }
            })
            .unwrap_or(ClipSource::Synth);
        // A note released under the sustain pedal rings until pedal up, as in the bounce.
        let sounding_ends = track.sounding_ends_ms();
        let by_voice = track.notes.iter().enumerate().filter_map(|(i, n)| n.voice_id.map(|v| (v, (i, n)))).collect::<HashMap<_, _>>();
        for (note_index, note) in track.notes.iter().enumerate() {
            if note.muted || !note.start_ms.is_finite() || !note.end_ms.is_finite() {
                continue;
            }
            let doc = &app.keysound.keysounds.document;
            let assignment = note.voice_id.and_then(|v| assignments.get(&(track.id, v)).copied());
            if assignment.is_some() && !valid {
                continue;
            }
            if let Some(a) = assignment
                && track.instrument.soundfont_path.is_some()
            {
                if a.voices.first().copied() != note.voice_id {
                    continue;
                }
                let ClipSource::SoundFont { path, preset_index } = &source else { continue };
                let notes = a
                    .voices
                    .iter()
                    .filter_map(|id| by_voice.get(id).copied())
                    .map(|(i, n)| {
                        let offset = if a.keep_timing { n.start_ms - a.anchor_ms } else { 0. };
                        (
                            n.pitch,
                            n.velocity,
                            crate::keysound_session::performance::frames(offset),
                            crate::keysound_session::performance::frames(sounding_ends[i] - n.start_ms),
                        )
                    })
                    .collect();
                let source = ClipSource::SampleGroup { path: path.clone(), preset: *preset_index, notes };
                if let Some(clip) = cache.get(source, note.pitch, 0) {
                    cues.push(ScheduledSound { at_ms: a.target.time_ms, end_ms: None, clip, gain: 0.8, strip_id: STRIP_HITSOUNDS, shape: Default::default() });
                }
                continue;
            }
            let start_ms = assignment.map_or(note.start_ms, |a| a.target.time_ms + if a.keep_timing { note.start_ms - a.anchor_ms } else { 0. }).max(0.0);
            let end_ms = sounding_ends.get(note_index).copied().unwrap_or(note.end_ms);
            let played = dawsu_keysounding::performance::supported(track) && (assignment.is_some() || doc.styles.iter().any(|s| s.track_id == track.id));
            let source = if played {
                ClipSource::Played {
                    frames: crate::keysound_session::performance::frames(end_ms - note.start_ms),
                    pizzicato: doc.pizzicato(track.id, note.start_ms),
                }
            } else {
                source.clone()
            };
            let dur_ms = (end_ms - note.start_ms).clamp(40.0, CUE_MAX_MS);
            let dur_bucket = cue_bucket_ms(dur_ms);
            let Some(clip) = cache.get(source.clone(), note.pitch, dur_bucket) else { continue };
            let gain =
                if played { f32::from(note.velocity) / 127. } else { note_loudness(note.velocity, matches!(source, ClipSource::SoundFont { .. })) } * 0.8;
            cues.push(ScheduledSound { at_ms: start_ms, end_ms: None, clip, gain, strip_id: STRIP_HITSOUNDS, shape: Default::default() });
        }
    }
    cache.finish_build(preloaded_sf);
    cues
}

/// Test helper: runs a cue build, waits until its background clips are in, then returns, so
/// the next build has every clip.
#[cfg(test)]
pub(crate) fn settle_cue_clips(app: &Application) {
    let _ = scheduled_keysound_cues(app);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        {
            let mut cache = app.keysound.keysound_cue_clips.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.drain();
            if !cache.busy() {
                return;
            }
        }
        assert!(std::time::Instant::now() < deadline, "keysound cue clips never arrived");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

impl Application {
    /// Enables or disables live Keysounds transport playback (synced with the native Keysounds
    /// mode toggle). Resyncs scheduled audio immediately and stops lingering preview voices on exit.
    pub fn set_keysounds_playback(&mut self, enabled: bool) {
        if self.keysound.keysounds_playback == enabled {
            return;
        }
        // The view changes also when the take could not be placed: this runs in every frame.
        self.commit_take_so_far();
        self.keysound.keysounds_playback = enabled;
        if enabled {
            self.clear_overview_solo(None); // m11: Keysounds mode ends an overview solo
        } else {
            self.jobs.async_jobs.keysounds_preview_rx = None;
            self.live_keysound_all_notes_off();
            if let Some(audio) = self.playback.audio.as_ref() {
                audio.stop_auditions();
            }
            // No cue build runs while playback is off, so its clips would only hold memory.
            self.keysound.keysound_cue_clips.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            self.place_waiting_taps();
        }
        self.sync_audio();
        self.bump_view_revision();
    }

    /// Called from `poll`: takes in live Keysounds cue clips the background worker finished and,
    /// once every requested clip is in, resyncs playback so the cues left out meanwhile sound.
    /// Returns whether it resynced.
    pub(crate) fn poll_keysound_cue_clips(&mut self) -> bool {
        let done = {
            let mut cache = self.keysound.keysound_cue_clips.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !cache.busy() && !cache.unsynced {
                return false;
            }
            cache.drain();
            let done = !cache.busy() && cache.unsynced;
            if done {
                cache.unsynced = false;
            }
            done
        };
        if done && self.keysound.keysounds_playback {
            self.sync_audio();
            return true;
        }
        false
    }

    /// The keysound track's 'Use sustain pedal' switch, or `None` when the track is gone.
    pub fn keysound_sustain_pedal(&self, track_id: u64) -> Option<bool> {
        self.keysound.keysounds.document.tracks.iter().find(|t| t.id == track_id).map(|t| t.use_sustain_pedal)
    }

    /// Turns a keysound track's 'Use sustain pedal' switch on or off in one undo step. Off: each
    /// note stops at its own end in playback and bounce. Sound only: no note or hit moves.
    pub fn set_keysound_sustain_pedal(&mut self, track_id: u64, on: bool) -> Result<(), String> {
        match self.keysound_sustain_pedal(track_id) {
            None => return Err("Keysound track not found".into()),
            Some(current) if current == on => return Ok(()),
            Some(_) => {}
        }
        let before = self.keysound.keysounds.document.clone();
        if let Some(track) = self.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == track_id) {
            track.use_sustain_pedal = on;
        }
        self.keysound.keysound_history.record(before);
        on_document_changed(self, false);
        self.bump_view_revision();
        Ok(())
    }
}

/// Appends a batch of notes to `track_id` in one undo step (`add_notes`), used by Keysounds
/// Paste (`Ctrl+V`) and Duplicate (`Ctrl+D`).
pub(crate) fn add_notes(app: &mut Application, track_id: Option<u64>, payload: &Value) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    let items = payload.get("notes").and_then(|v| v.as_array()).ok_or("Missing notes")?;
    let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
    for item in items {
        let start_ms = item.get("startMs").and_then(|v| v.as_f64()).filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
        let end_ms = item.get("endMs").and_then(|v| v.as_f64()).filter(|v| v.is_finite()).unwrap_or(start_ms + 200.0).max(start_ms + 20.0);
        let pitch = item.get("pitch").and_then(|v| v.as_u64()).unwrap_or(60).min(127) as u8;
        let velocity = item.get("velocity").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 127) as u8;
        let mut note = KeysoundNote::new(start_ms, end_ms, pitch, velocity);
        note.color = item.get("color").and_then(|v| v.as_str()).and_then(dawsu_hitsounding::colors::normalize_hex_color);
        track.notes.push(note);
    }
    track.sort_notes();
    Ok(())
}

/// Moves a batch of notes on `track_id` in one undo step (`move_notes`), preserving each note's
/// original duration while updating its `startMs` and `pitch`.
pub(crate) fn move_notes(app: &mut Application, track_id: Option<u64>, payload: &Value) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    let items = payload.get("moves").and_then(|v| v.as_array()).ok_or("Missing moves")?;
    let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
    let mut parsed: Vec<(usize, Option<f64>, Option<u8>)> = Vec::with_capacity(items.len());
    for item in items {
        let index = item.get("noteIndex").and_then(|v| v.as_u64()).ok_or("Missing noteIndex")? as usize;
        if index >= track.notes.len() {
            return Err("Note index out of range".into());
        }
        let start_ms = item.get("startMs").and_then(|v| v.as_f64()).filter(|v| v.is_finite()).map(|v| v.max(0.0));
        let pitch = item.get("pitch").and_then(|v| v.as_u64()).map(|v| v.min(127) as u8);
        parsed.push((index, start_ms, pitch));
    }
    for (index, start_ms, pitch) in parsed {
        let note = &mut track.notes[index];
        let dur = note.duration_ms().max(20.0);
        if let Some(start) = start_ms {
            note.start_ms = start;
            note.end_ms = start + dur;
        }
        if let Some(p) = pitch {
            note.pitch = p;
        }
    }
    track.sort_notes();
    Ok(())
}

/// Clears any VST3 or SoundFont/SFZ instrument attached to `track_id`, returning the track to
/// the built-in synth. Detaches the live VST3 slot before unloading the plugin process.
pub(crate) fn clear_instrument(app: &mut Application, track_id: Option<u64>) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    if !app.keysound.keysounds.document.tracks.iter().any(|t| t.id == id) {
        return Err("Keysound track not found".into());
    }
    app.detach_keysound_vst_track(id);
    if let Some(prev_inst) = app.keysound.keysound_history.track_instances.remove(&id) {
        let _ = app.plugins.vst3.unload_plugin(&prev_inst);
    }
    if let Some(track) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id) {
        track.instrument.name = "Built-in synth".to_string();
        track.instrument.soundfont_path = None;
        track.instrument.program = None;
        track.instrument.vst3_plugin_uid = None;
        track.instrument.vst3_state_b64 = None;
    }
    app.shell.status = "Track switched to built-in synth.".to_string();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use serde_json::json;

    /// An app with one Keysounds track, "Piano", and its id. `playback` turns Keysounds playback on first.
    fn piano(name: &str, playback: bool) -> (Scratch, Application, u64) {
        let scratch = Scratch::new(name);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        if playback {
            app.set_keysounds_playback(true);
        }
        let r = app.keysounds_action(&json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = r["activeTrackId"].as_u64().unwrap();
        (scratch, app, tid)
    }

    #[test]
    fn keysound_playback_cues_and_pending_previews_honor_mute_and_solo() {
        let scratch = Scratch::new("keysound-ops-solo-mute-playback");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.set_keysounds_playback(true);

        let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let t1 = r1["activeTrackId"].as_u64().unwrap();
        let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Bass" })).unwrap();
        let t2 = r2["activeTrackId"].as_u64().unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": t1, "startMs": 500.0, "endMs": 800.0, "pitch": 60, "velocity": 100
        }))
        .unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": t2, "startMs": 1000.0, "endMs": 1300.0, "pitch": 48, "velocity": 100
        }))
        .unwrap();

        // Both tracks audible -> 2 scheduled playback cues.
        settle_cue_clips(&app);
        assert_eq!(scheduled_keysound_cues(&app).len(), 2);

        // Mute Track 1 -> cancels pending preview & drops Track 1 from scheduled cues.
        let (tx, rx) = std::sync::mpsc::channel();
        app.jobs.async_jobs.keysounds_preview_rx = Some(rx);
        let _ = tx.send((Some(t1), crate::keysound_session::synth_note_clip(60, 100, 120.0), 0.8));
        app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert!(app.jobs.async_jobs.keysounds_preview_rx.is_none(), "toggle_mute must drop stale preview channel");
        let cues_muted = scheduled_keysound_cues(&app);
        assert_eq!(cues_muted.len(), 1);
        assert!((cues_muted[0].at_ms - 1000.0).abs() < 1e-6);

        // Unmute Track 1, then Solo Track 1 -> only Track 1 plays; Track 2 is excluded.
        app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
        let cues_solo = scheduled_keysound_cues(&app);
        assert_eq!(cues_solo.len(), 1);
        assert!((cues_solo[0].at_ms - 500.0).abs() < 1e-6);

        // Undo solo -> both tracks audible again.
        app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
        assert_eq!(scheduled_keysound_cues(&app).len(), 2);

        // Turning Keysounds playback off removes keysound cues from transport playback.
        app.set_keysounds_playback(false);
        assert!(scheduled_keysound_cues(&app).is_empty());
    }

    #[test]
    fn scheduled_keysound_cues_play_one_shot_and_scale_velocity_linearly() {
        let (_scratch, mut app, tid) = piano("keysound-ops-one-shot-linear-vel", true);
        // Duration 112 ms rounds to 100 ms bucket: end_ms must be None so Mixer never loops the clip.
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 212.0, "pitch": 60, "velocity": 64
        }))
        .unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 300.0, "endMs": 412.0, "pitch": 60, "velocity": 127
        }))
        .unwrap();

        settle_cue_clips(&app);
        let cues = scheduled_keysound_cues(&app);
        assert_eq!(cues.len(), 2);
        assert!(cues.iter().all(|c| c.end_ms.is_none()), "keysound cues must be one-shots, not looped slides");
        assert!(Arc::ptr_eq(&cues[0].clip, &cues[1].clip), "same (pitch, dur_bucket) must reuse cached clip");
        let peak_soft = cues[0].clip.samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())) * cues[0].gain;
        let peak_loud = cues[1].clip.samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())) * cues[1].gain;
        let ratio = peak_soft / peak_loud;
        assert!((ratio - (64.0 / 127.0)).abs() < 0.02, "velocity scaling must be linear (expected ~{:.3}, got {ratio:.3})", 64.0 / 127.0);
    }

    #[test]
    fn move_notes_moves_chord_in_single_undo_step_and_preserves_durations() {
        let (_scratch, mut app, tid) = piano("keysound-ops-move-notes-undo", false);
        for (start, dur, pitch) in [(1000.0, 200.0, 60u8), (1000.0, 350.0, 64), (1000.0, 500.0, 67)] {
            app.keysounds_action(&json!({
                "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + dur, "pitch": pitch, "velocity": 100
            }))
            .unwrap();
        }
        app.keysounds_action(&json!({
            "kind": "move_notes",
            "trackId": tid,
            "moves": [
                { "noteIndex": 0, "startMs": 1500.0, "pitch": 62 },
                { "noteIndex": 1, "startMs": 1500.0, "pitch": 66 },
                { "noteIndex": 2, "startMs": 1500.0, "pitch": 69 },
            ]
        }))
        .unwrap();
        let moved: Vec<(f64, f64, u8)> = app.keysound.keysounds.document.tracks[0].notes.iter().map(|n| (n.start_ms, n.duration_ms(), n.pitch)).collect();
        assert_eq!(moved, vec![(1500.0, 200.0, 62), (1500.0, 350.0, 66), (1500.0, 500.0, 69)]);

        // One undo step restores all 3 notes simultaneously.
        app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
        let restored: Vec<(f64, f64, u8)> = app.keysound.keysounds.document.tracks[0].notes.iter().map(|n| (n.start_ms, n.duration_ms(), n.pitch)).collect();
        assert_eq!(restored, vec![(1000.0, 200.0, 60), (1000.0, 350.0, 64), (1000.0, 500.0, 67)]);
    }

    #[test]
    fn a_note_shortened_under_the_sustain_pedal_plays_until_pedal_up_or_the_clamp() {
        let (_scratch, mut app, tid) = piano("keysound-ops-sustain-pedal-cue-length", true);
        // Shortened inside a pedal hold: rings until pedal up at 800 ms (700 ms cue).
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 200.0, "pitch": 60, "velocity": 100
        }))
        .unwrap();
        // Released under a pedal hold longer than 2 s: rings until pedal up at 5500 ms (4500 ms cue).
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1100.0, "pitch": 62, "velocity": 100
        }))
        .unwrap();
        // Released under a pedal hold longer than 10 s: the bounce's 10 s clamp applies.
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 9500.0, "endMs": 9600.0, "pitch": 64, "velocity": 100
        }))
        .unwrap();
        let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
        track.sustain_spans = vec![
            dawsu_keysounding::SustainSpan { start_ms: 150.0, end_ms: 800.0 },
            dawsu_keysounding::SustainSpan { start_ms: 900.0, end_ms: 5500.0 },
            dawsu_keysounding::SustainSpan { start_ms: 9400.0, end_ms: 30000.0 },
        ];

        settle_cue_clips(&app);
        let mut cues = scheduled_keysound_cues(&app);
        cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        assert_eq!(cues.len(), 3);
        let held = crate::keysound_session::synth_note_clip(60, 127, 700.0);
        assert_eq!(cues[0].clip.samples.len(), held.samples.len(), "cue must ring until pedal up (700 ms)");
        let long = crate::keysound_session::synth_note_clip(62, 127, 4500.0);
        assert_eq!(cues[1].clip.samples.len(), long.samples.len(), "a hold past 2 s rings until pedal up (4500 ms)");
        let clamped = crate::keysound_session::synth_note_clip(64, 127, 10_000.0);
        assert_eq!(cues[2].clip.samples.len(), clamped.samples.len(), "holds past 10 s keep the bounce's clamp");
    }

    #[test]
    fn cue_lengths_step_by_25_ms_up_to_2_s_then_share_a_few_long_lengths() {
        assert_eq!(cue_bucket_ms(40.0), 50);
        assert_eq!(cue_bucket_ms(712.0), 700);
        assert_eq!(cue_bucket_ms(2000.0), 2000);
        assert_eq!(cue_bucket_ms(2240.0), 2000);
        // Past 2 s: the longest step that does not ring past the sounding end.
        assert_eq!(cue_bucket_ms(2999.0), 2000);
        assert_eq!(cue_bucket_ms(4100.0), 3000);
        assert_eq!(cue_bucket_ms(8130.0), 6500);
        assert_eq!(cue_bucket_ms(9990.0), 6500);
        assert_eq!(cue_bucket_ms(CUE_MAX_MS), 10_000);
    }

    #[test]
    fn live_cue_clips_are_kept_between_builds_and_unused_ones_are_dropped_past_the_cap() {
        let (_scratch, mut app, tid) = piano("keysound-ops-cue-clip-cache", true);
        for (start, pitch) in [(0.0, 60), (500.0, 62), (1000.0, 60)] {
            app.keysounds_action(&json!({
                "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 300.0, "pitch": pitch, "velocity": 100
            }))
            .unwrap();
        }
        let synthesized = |app: &Application| app.keysound.keysound_cue_clips.lock().unwrap().synthesized;
        let before = synthesized(&app);
        settle_cue_clips(&app);
        let first = scheduled_keysound_cues(&app);
        assert_eq!(synthesized(&app) - before, 2, "one clip per (pitch, length)");
        let second = scheduled_keysound_cues(&app);
        assert_eq!(synthesized(&app) - before, 2, "a second build synthesizes nothing");
        assert!(Arc::ptr_eq(&first[0].clip, &second[0].clip));

        // A tiny cap: clips the latest build no longer uses are dropped; the used ones stay.
        app.keysound.keysound_cue_clips.lock().unwrap().cap_bytes = 1;
        let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
        track.notes.retain(|n| n.pitch == 62);
        let only = scheduled_keysound_cues(&app);
        {
            let cache = app.keysound.keysound_cue_clips.lock().unwrap();
            assert_eq!(cache.clips.len(), 1, "the unused pitch-60 clip is dropped");
            assert_eq!(cache.bytes, only[0].clip.samples.len() * std::mem::size_of::<f32>());
        }

        // Playback off frees every clip: no build will use them until it is on again.
        app.set_keysounds_playback(false);
        let cache = app.keysound.keysound_cue_clips.lock().unwrap();
        assert!(cache.clips.is_empty() && cache.bytes == 0);
    }

    #[test]
    fn a_cue_build_with_missing_clips_returns_at_once_and_resyncs_when_the_worker_is_done() {
        let (_scratch, mut app, tid) = piano("keysound-ops-cue-synth-worker", true);
        for (start, pitch) in [(0.0, 60), (500.0, 64)] {
            app.keysounds_action(&json!({
                "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 300.0, "pitch": pitch, "velocity": 100
            }))
            .unwrap();
        }
        let wait_for_resync = |app: &mut Application| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !app.poll_keysound_cue_clips() {
                assert!(std::time::Instant::now() < deadline, "the worker never finished");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };

        // Every clip missing: the build leaves the notes out and synthesizes nothing itself.
        let before = app.keysound.keysound_cue_clips.lock().unwrap().synthesized;
        assert!(scheduled_keysound_cues(&app).is_empty(), "no cue waits for a clip");
        {
            let cache = app.keysound.keysound_cue_clips.lock().unwrap();
            assert!(cache.clips.is_empty(), "nothing was synthesized on the calling thread");
            assert_eq!(cache.pending.len(), 2, "both clips went to the worker");
            assert!(cache.busy());
        }
        // Poll takes the clips in and resyncs once; the next build has every cue.
        wait_for_resync(&mut app);
        assert_eq!(app.keysound.keysound_cue_clips.lock().unwrap().synthesized - before, 2);
        assert!(!app.poll_keysound_cue_clips(), "one resync per finished batch");
        assert_eq!(scheduled_keysound_cues(&app).len(), 2);
        assert_eq!(app.keysound.keysound_cue_clips.lock().unwrap().synthesized - before, 2, "kept clips are not made again");

        // Playback off while a worker runs: its late clips never fill the freed cache.
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1300.0, "pitch": 67, "velocity": 100
        }))
        .unwrap();
        let _ = scheduled_keysound_cues(&app);
        // A second build while the worker may still run asks for no clip twice.
        let _ = scheduled_keysound_cues(&app);
        assert!(app.keysound.keysound_cue_clips.lock().unwrap().batches.len() <= 1);
        app.set_keysounds_playback(false);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!app.poll_keysound_cue_clips());
        let cache = app.keysound.keysound_cue_clips.lock().unwrap();
        assert!(cache.clips.is_empty() && cache.bytes == 0 && cache.pending.is_empty() && !cache.busy());
    }

    /// The roll reads the active track's pedal holds from the answer by these key names
    /// (`roll.rs` `sustain_spans_of`): a rename on this side must fail here, not go blank there.
    #[test]
    fn the_answer_names_the_active_tracks_sustain_spans_as_the_roll_reads_them() {
        let (_scratch, mut app, tid) = piano("keysound-ops-sustain-spans-answer", false);
        let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
        track.sustain_spans = vec![dawsu_keysounding::SustainSpan { start_ms: 150.0, end_ms: 800.0 }];
        let view = app.keysounds_action(&json!({ "kind": "view" })).unwrap();
        assert_eq!(view["activeTrackId"].as_u64(), Some(tid));
        let track = view["tracks"].as_array().unwrap().iter().find(|t| t["id"].as_u64() == Some(tid)).unwrap();
        let span = &track["sustainSpans"][0];
        assert_eq!((span["start_ms"].as_f64(), span["end_ms"].as_f64()), (Some(150.0), Some(800.0)));
    }

    #[test]
    fn switching_the_sustain_pedal_off_plays_each_note_to_its_own_end_and_undoes() {
        let (scratch, mut app, tid) = piano("keysound-ops-sustain-pedal-switch", true);
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 200.0, "pitch": 60, "velocity": 100
        }))
        .unwrap();
        let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
        track.sustain_spans = vec![dawsu_keysounding::SustainSpan { start_ms: 150.0, end_ms: 800.0 }];
        let cue_len = |app: &Application| {
            settle_cue_clips(app);
            scheduled_keysound_cues(app)[0].clip.samples.len()
        };
        let held = crate::keysound_session::synth_note_clip(60, 127, 700.0).samples.len();
        let own = crate::keysound_session::synth_note_clip(60, 127, 100.0).samples.len();
        assert_eq!(app.keysound_sustain_pedal(tid), Some(true));
        assert_eq!(cue_len(&app), held);

        let revision = app.editor_view.view_revision;
        app.keysound.keysound_history.mark_saved(scratch.path("saved.dawsuks"), Vec::new());
        let saved = app.keysounds_action(&json!({ "kind": "view" })).unwrap();
        assert_eq!(saved["dirty"], json!(false));
        app.set_keysound_sustain_pedal(tid, false).unwrap();
        assert_eq!(app.keysound_sustain_pedal(tid), Some(false));
        assert!(app.editor_view.view_revision > revision, "the switch is a UI-visible change");
        let view = app.keysounds_action(&json!({ "kind": "view" })).unwrap();
        assert_eq!(view["canUndo"], json!(true), "Edit > Undo turns on");
        assert_eq!(view["dirty"], json!(true), "the unsaved dot turns on");
        assert_eq!(cue_len(&app), own, "with the pedal off the note stops at its own end");
        let notes = &app.keysound.keysounds.document.tracks[0].notes;
        assert_eq!((notes[0].start_ms, notes[0].end_ms), (100.0, 200.0), "sound only: no note moves");

        app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
        assert_eq!(app.keysound_sustain_pedal(tid), Some(true), "the switch is one undo step");
        assert_eq!(cue_len(&app), held);
        assert!(app.set_keysound_sustain_pedal(tid + 99, false).is_err());
        assert_eq!(app.keysound_sustain_pedal(tid + 99), None);
    }

    #[test]
    fn soloing_keysound_track_mutes_song_and_hitsounds_until_unsoloed() {
        let scratch = Scratch::new("keysound-ops-solo-mutes-song-and-hitsounds");
        let map_dir = scratch.path("mapset");
        std::fs::create_dir_all(&map_dir).unwrap();
        let map_path = map_dir.join("Artist - Song (Mapper) [Hard].osu");
        let osu = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Hard\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n",
            "[HitObjects]\r\n256,192,2000,1,8,0:0:0:0:\r\n",
        );
        std::fs::write(&map_path, osu.as_bytes()).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(map_path));
        while app.document().is_none() || app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        // Insert dummy hitsound clips for every lane in the beatmap and a constant song clip so
        // `scheduled_sounds(doc)` and `Mixer::render` exercise real cues and song audio.
        let hs_clip = Arc::new(AudioClip { samples: vec![0.4; 480], channels: 1, sample_rate: 48_000 });
        let lanes: Vec<_> = app.document().unwrap().composer.hitsounds().lanes().iter().map(|l| (l.identity.clone(), l.plays_as())).collect();
        assert!(lanes.len() >= 2, "expected hitnormal + clap lanes");
        for (_, played) in &lanes {
            app.playback.samples.insert(played.clone(), hs_clip.clone());
        }
        let clap_lane = lanes
            .iter()
            .find(|(id, _)| {
                matches!(id, dawsu_foundation::SampleIdentity::Standard { sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap), .. })
            })
            .expect("clap lane")
            .0
            .clone();
        app.playback.song = Some(Arc::new(AudioClip { samples: vec![0.25; 48_000 * 3], channels: 1, sample_rate: 48_000 }));
        app.shell.preferences.song_gain = 1.0;
        app.shell.preferences.hitsound_gain = 1.0;

        let count_at = |app: &Application, target_ms: f64| {
            app.scheduled_sounds(app.document().unwrap()).into_iter().filter(|c| (c.at_ms - target_ms).abs() < 1e-6).count()
        };
        let render_at = |app: &Application, pos_ms: f64| {
            let mut mixer = dawsu_audio::Mixer::new(48_000);
            mixer.song = app.active_song_clip();
            mixer.song_gain = app.playback_song_gain();
            mixer.hitsound_gain = app.playback_hitsound_gain();
            mixer.cues = app.scheduled_sounds(app.document().unwrap());
            mixer.seek(pos_ms);
            mixer.playing = true;
            let mut buf = [0.0f32; 256];
            mixer.render(&mut buf, 1);
            buf.into_iter().fold(0.0f32, |m, s| m.max(s.abs()))
        };
        let arm_sync_sentinel = |app: &mut Application| {
            app.playback.cached_listen_version = u64::MAX;
        };
        let assert_synced = |app: &Application, context: &str| {
            let expected = app.document().unwrap().composer.listen_version;
            assert_eq!(app.playback.cached_listen_version, expected, "expected sync_audio() on {context}");
        };

        // Baseline: song gain > 0, hitsound gain > 0, and hitsound cues at 2000 ms are scheduled.
        assert!(app.playback_song_gain() > 0.0);
        assert!(app.playback_hitsound_gain() > 0.0);
        assert_eq!(count_at(&app, 2000.0), 2);

        // Enable Keysounds playback and add two tracks with notes at 500 ms and 1200 ms.
        arm_sync_sentinel(&mut app);
        let rev_before = app.editor_view.view_revision;
        app.set_keysounds_playback(true);
        assert_synced(&app, "set_keysounds_playback(true)");
        assert!(app.editor_view.view_revision > rev_before);

        let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let t1 = r1["activeTrackId"].as_u64().unwrap();
        let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Bass" })).unwrap();
        let t2 = r2["activeTrackId"].as_u64().unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": t1, "startMs": 500.0, "endMs": 800.0, "pitch": 60, "velocity": 100
        }))
        .unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": t2, "startMs": 1200.0, "endMs": 1500.0, "pitch": 48, "velocity": 100
        }))
        .unwrap();

        // Save an unsoloed .dawsuks snapshot for the live load_dawsuks resync check below.
        let unsoloed_path = scratch.path("unsoloed.dawsuks");
        app.keysounds_action(&json!({
            "kind": "save_dawsuks", "path": unsoloed_path.to_string_lossy()
        }))
        .unwrap();

        settle_cue_clips(&app);
        assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 4);
        assert_eq!(count_at(&app, 500.0), 1);
        assert_eq!(count_at(&app, 1200.0), 1);
        assert_eq!(count_at(&app, 2000.0), 2);

        // Solo Track 1: immediately resyncs live audio, mutes song, excludes hitsounds & Track 2.
        arm_sync_sentinel(&mut app);
        app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
        assert_synced(&app, "toggle_solo on");
        assert_eq!(app.playback_song_gain(), 0.0);
        assert!(app.playback_hitsound_gain() > 0.0);
        let cues = app.scheduled_sounds(app.document().unwrap());
        assert_eq!(cues.len(), 1, "only Track 1 keysound cue should be scheduled");
        assert!((cues[0].at_ms - 500.0).abs() < 1e-6);
        assert_eq!(count_at(&app, 1200.0), 0);
        assert_eq!(count_at(&app, 2000.0), 0);
        assert!(render_at(&app, 500.0) > 0.01, "soloed Track 1 must render audio");
        assert!(render_at(&app, 2000.0) < 1e-6, "song and hitsounds must be silent at 2000 ms");

        // Explicit Song Solo overrides keysound-solo song mute while keeping hitsounds excluded.
        arm_sync_sentinel(&mut app);
        app.set_song_solo(true);
        assert_synced(&app, "set_song_solo(true)");
        assert!(app.playback_song_gain() > 0.0);
        assert!(app.playback_hitsound_gain() > 0.0);
        assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 1);
        assert_eq!(count_at(&app, 500.0), 1);
        assert_eq!(count_at(&app, 2000.0), 0);
        assert!((render_at(&app, 2000.0) - 0.25).abs() < 0.02, "song plays without hitsounds at 2000 ms");

        app.set_song_solo(false);
        assert_eq!(app.playback_song_gain(), 0.0);

        // Explicit Hitsounds Solo overrides keysound-solo hitsound mute while Track 1 stays soloed.
        arm_sync_sentinel(&mut app);
        app.set_hitsounds_solo(true);
        assert_synced(&app, "set_hitsounds_solo(true)");
        assert_eq!(app.playback_song_gain(), 0.0);
        assert_eq!(count_at(&app, 500.0), 1);
        assert_eq!(count_at(&app, 1200.0), 0);
        assert_eq!(count_at(&app, 2000.0), 2);
        app.set_hitsounds_solo(false);
        assert_eq!(count_at(&app, 2000.0), 0);

        // Explicit lane solo overrides keysound-solo hitsound mute for just the soloed lane.
        arm_sync_sentinel(&mut app);
        app.solo(clap_lane.clone());
        assert_synced(&app, "lane solo on");
        assert_eq!(app.playback_song_gain(), 0.0);
        assert_eq!(count_at(&app, 500.0), 1);
        assert_eq!(count_at(&app, 1200.0), 0);
        assert_eq!(count_at(&app, 2000.0), 1);
        app.solo(clap_lane);
        assert_eq!(count_at(&app, 2000.0), 0);

        // Muting the soloed keysound track triggers live resync and drops its cue while song stays muted.
        arm_sync_sentinel(&mut app);
        app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert_synced(&app, "toggle_mute on soloed track");
        assert_eq!(app.playback_song_gain(), 0.0);
        assert!(app.scheduled_sounds(app.document().unwrap()).is_empty());
        app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert_eq!(count_at(&app, 500.0), 1);

        // Unsolo Track 1: restores song gain, hitsounds, and both keysound tracks.
        arm_sync_sentinel(&mut app);
        app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
        assert_synced(&app, "toggle_solo off");
        assert!(app.playback_song_gain() > 0.0);
        assert!(app.playback_hitsound_gain() > 0.0);
        assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 4);
        assert_eq!(count_at(&app, 500.0), 1);
        assert_eq!(count_at(&app, 1200.0), 1);
        assert_eq!(count_at(&app, 2000.0), 2);

        // Switching out of Keysounds tab while Track 1 is soloed must NOT silently mute the map.
        app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
        assert_eq!(app.playback_song_gain(), 0.0);
        arm_sync_sentinel(&mut app);
        app.set_keysounds_playback(false);
        assert_synced(&app, "set_keysounds_playback(false)");
        assert!(app.playback_song_gain() > 0.0);
        assert!(app.playback_hitsound_gain() > 0.0);
        assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 2);
        assert_eq!(count_at(&app, 2000.0), 2);

        // Returning to Keysounds tab immediately re-engages Track 1 solo on live playback.
        arm_sync_sentinel(&mut app);
        app.set_keysounds_playback(true);
        assert_synced(&app, "set_keysounds_playback(true) with solo retained");
        settle_cue_clips(&app); // the clips were freed while playback was off
        assert_eq!(app.playback_song_gain(), 0.0);
        assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 1);
        assert_eq!(count_at(&app, 500.0), 1);

        // Loading an unsoloed .dawsuks project while Track 1 is soloed must resync live audio too.
        arm_sync_sentinel(&mut app);
        app.keysounds_action(&json!({
            "kind": "load_dawsuks", "path": unsoloed_path.to_string_lossy()
        }))
        .unwrap();
        assert_synced(&app, "load_dawsuks");
        settle_cue_clips(&app); // Track 2's clip was not built while Track 1 was soloed
        assert!(app.playback_song_gain() > 0.0);
        assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 4);
    }

    #[test]
    fn clear_instrument_resets_track_to_builtin_synth_and_supports_undo() {
        let plugin = if cfg!(windows) { "C:/VST3/Vital.vst3" } else { "/vst3/Vital.vst3" };
        let scratch = Scratch::new("keysound-ops-clear-instrument");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let r = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = r["activeTrackId"].as_u64().unwrap();

        {
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
            track.instrument.name = "Vital (vst3-1)".to_string();
            track.instrument.soundfont_path = Some(plugin.to_string());
            track.instrument.program = Some(3);
            track.instrument.vst3_plugin_uid = Some("uid-vital".to_string());
            track.instrument.vst3_state_b64 = Some("AQID".to_string());
        }

        let cleared = app.keysounds_action(&json!({ "kind": "clear_instrument", "trackId": tid })).unwrap();
        let track = &app.keysound.keysounds.document.tracks[0];
        assert_eq!(track.instrument.name, "Built-in synth");
        assert!(track.instrument.soundfont_path.is_none());
        assert!(track.instrument.program.is_none());
        assert!(track.instrument.vst3_plugin_uid.is_none());
        assert!(track.instrument.vst3_state_b64.is_none());
        assert_eq!(cleared["tracks"][0]["instrument"], "Built-in synth");
        assert_eq!(cleared["tracks"][0]["hasVst3"], false);

        // One undo step restores the previous instrument metadata.
        app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
        let restored = &app.keysound.keysounds.document.tracks[0];
        assert_eq!(restored.instrument.name, "Vital (vst3-1)");
        assert_eq!(restored.instrument.soundfont_path.as_deref(), Some(plugin));
        assert_eq!(restored.instrument.vst3_plugin_uid.as_deref(), Some("uid-vital"));

        // Unknown track ID returns an error.
        let err = app.keysounds_action(&json!({ "kind": "clear_instrument", "trackId": 999999 })).unwrap_err();
        assert!(err.contains("not found"), "unexpected error: {err}");
    }
}
