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
#[path = "../../../tests/crates/dawsu-application/unit/keysound_ops.rs"]
mod tests;
