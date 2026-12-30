//! One independent envelope per voice. Styles are resolved at note-on, so a
//! seek or loop needs neither a preroll control note nor a mutable switch.
use super::{Application, KEYSOUND_RENDER_RATE as RATE};
use crate::bounce_plan::BounceCancelToken;
use dawsu_audio::AudioClip;
use dawsu_keysounding::{
    ExportSettings, KeysoundNote,
    performance::{self, Voice},
};
use serde_json::{Value, json};
use std::sync::{Arc, mpsc};

pub(crate) fn frames(ms: f64) -> u32 {
    (ms * f64::from(RATE) / 1000.).round().clamp(0., 480000.) as u32
}

fn mix(out: &mut [f32], pitch: u8, gain: f64, pluck: bool) {
    let hz = 440. * 2f64.powf((f64::from(pitch) - 69.) / 12.);
    let length = out.len() / 2;
    for (i, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let t = i as f64 / f64::from(RATE);
        let phase = t * hz * std::f64::consts::TAU;
        let wave =
            if pluck { (phase.sin() + 0.48 * (phase * 3.).sin()) * (-18. * t).exp() } else { (phase.sin() + 0.25 * (phase * 2.).sin()) * (-1.3 * t).exp() };
        let onset = (t / if pluck { 0.001 } else { 0.005 }).min(1.);
        let release = ((length - i) as f64 / 240.).min(1.);
        let x = (0.22 * gain * wave * onset * release) as f32;
        pair[0] += x;
        pair[1] += x;
    }
}
pub(crate) fn live_clip(pitch: u8, len: u32, pluck: bool) -> Arc<AudioClip> {
    let mut samples = vec![0.; len as usize * 2];
    mix(&mut samples, pitch, 1., pluck);
    Arc::new(AudioClip { samples, channels: 2, sample_rate: RATE })
}
pub(super) fn synthesize(voices: &[Voice], cancel: Option<&BounceCancelToken>) -> Result<AudioClip, String> {
    let mut samples = Vec::new();
    for v in voices {
        if cancel.is_some_and(BounceCancelToken::is_cancelled) {
            return Err("Render cancelled.".into());
        }
        if !(0.0..=10000.).contains(&v.offset_ms) || !(0.0..=10000.).contains(&v.duration_ms) {
            return Err("The built-in synth supports voices up to 10 seconds.".into());
        }
        let start = frames(v.offset_ms) as usize * 2;
        let end = start + frames(v.duration_ms) as usize * 2;
        samples.resize(samples.len().max(end), 0.);
        mix(&mut samples[start..end], v.pitch, f64::from(v.velocity) / 127., v.pizzicato);
    }
    Ok(AudioClip { samples, channels: 2, sample_rate: RATE })
}

pub(super) fn summary(app: &Application, id: Option<u64>) -> Value {
    let d = &app.keysound.keysounds.document;
    let Some(t) = d.tracks.iter().find(|t| Some(t.id) == id) else { return Value::Null };
    let reference = super::reference::file(app);
    let columns = reference
        .as_ref()
        .ok()
        .and_then(|m| m.value("Difficulty", "CircleSize"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(4.)
        .round()
        .clamp(1., 18.) as usize;
    let keys = reference.as_ref().map(|file| performance::targets(file)).unwrap_or_default();
    let mut rows: Vec<_> = keys.iter().enumerate().map(|(i, k)| (i, k.time_ms, k.column)).collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
    let key_indices = keys.iter().enumerate().map(|(i, k)| (k.identity(), i)).collect::<std::collections::BTreeMap<_, _>>();
    let mut voices = vec![Value::Null; t.notes.len()];
    let ends = t.sounding_ends_ms();
    let by_voice = t.notes.iter().enumerate().filter_map(|(i, n)| n.voice_id.map(|v| (v, (i, n)))).collect::<std::collections::BTreeMap<_, _>>();
    let groups = d
        .assignments
        .iter()
        .filter(|a| a.track_id == t.id)
        .map(|a| {
            let key = key_indices.get(&a.target.identity()).copied();
            let notes = a
                .voices
                .iter()
                .filter_map(|v| by_voice.get(v))
                .map(|&(i, n)| {
                    let offset = if a.keep_timing { n.start_ms - a.anchor_ms } else { 0. };
                    voices[i] = json!([a.target.column, offset, a.keep_timing, key]);
                    (n.pitch, offset, n.velocity, i, ends[i] - n.start_ms)
                })
                .collect::<Vec<_>>();
            json!({"x":a.target.column,"key":key,"time":a.target.time_ms,"notes":notes})
        })
        .collect::<Vec<_>>();
    json!({
        "keys":rows,
        "voices":voices,
        "generation":app.doc_session.document_generation,
        "columns":columns,
        "edited":d.has_performance_edits(),
        "styleSupport":performance::supported(t),
        "supported":performance::can_assign(t)&& !app.keysound.keysound_history.track_instances.contains_key(&t.id),
        "reference":d.reference.as_ref().map(|r|&r.name),
        "warning":reference.and_then(|map|d.validate_performance(map)).err(),
        "styles":d.styles.iter().filter(|s|s.track_id==t.id).collect::<Vec<_>>(),
        "groups":groups
    })
}

pub(crate) struct Preview {
    generation: u64,
    revision: u64,
    result: mpsc::Receiver<Result<Vec<f32>, String>>,
}
pub(super) fn poll_waveform(app: &mut Application) -> Result<Value, String> {
    let Some(job) = app.keysound.assigned_preview.as_ref() else { return Ok(json!([])) };
    if job.generation != app.doc_session.document_generation || job.revision != app.keysounds_revision() {
        app.keysound.assigned_preview = None;
        return Ok(json!([]));
    }
    let result = match job.result.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return Ok(Value::Null),
        Err(_) => Err("The preview worker stopped.".into()),
    };
    app.keysound.assigned_preview = None;
    result.map(|v| json!(v))
}
pub(super) fn handle(app: &mut Application, p: &Value, id: u64) -> Result<(), String> {
    if p["action"] == "step" && (app.is_playing() || app.tap_recording_armed() || app.midi_recording_port_name().is_some() || app.is_busy()) {
        return Err("Stop playback and recording and finish active jobs before step entry.".into());
    }
    if p["generation"].as_u64().is_some_and(|generation| generation != app.doc_session.document_generation) {
        return Err("Difficulty changed. Select the key again.".into());
    }
    if let Some(rev) = p["revision"].as_u64()
        && rev != app.keysound.keysound_history.revision
    {
        return Err("Notes changed. Select them again.".into());
    }
    let reference = super::reference::file(app)?.clone();
    let map = &reference;
    let action = p["action"].as_str().unwrap_or_default();
    let d = &mut app.keysound.keysounds.document;
    if action == "reset" {
        d.reset_chord(id, p["time"].as_f64().ok_or("Choose a chord.")?);
        return Ok(());
    }
    if action == "clear_styles" {
        d.styles.retain(|s| s.track_id != id);
        return Ok(());
    }
    let t = d.tracks.iter().find(|t| t.id == id).ok_or("Choose a track.")?;
    if !performance::can_assign(t) || app.keysound.keysound_history.track_instances.contains_key(&id) {
        return Err("Choose the built-in synth.".into());
    }
    let indices: Vec<usize> = serde_json::from_value(p["indices"].clone()).unwrap_or_default();
    if action == "style" {
        let selected = indices.iter().map(|&i| t.notes.get(i).ok_or("Select notes again.")).collect::<Result<Vec<_>, _>>()?;
        let start = selected.iter().map(|n| n.start_ms).fold(f64::INFINITY, f64::min);
        let last = selected.iter().map(|n| n.start_ms).fold(f64::NEG_INFINITY, f64::max);
        let end = t
            .notes
            .iter()
            .filter(|n| n.start_ms > last)
            .map(|n| n.start_ms)
            .min_by(f64::total_cmp)
            .unwrap_or_else(|| selected.iter().map(|n| n.end_ms).fold(last + 1., f64::max));
        return d.paint_style(id, start, end, p["pluck"] == true);
    }
    if p["kind"] == "hear_performance" {
        d.validate_performance(map)?;
        let plan = dawsu_keysounding::plan_generate_keysounds(d, map, "preview.osu", &ExportSettings::default());
        let name = plan.sync.synced.iter().find(|n| n.track_id == id && indices.contains(&n.note_index)).ok_or("Select an assigned note.")?;
        let entry = plan.manifest.into_iter().find(|m| m.filename == name.filename && !m.voices.is_empty()).ok_or("Assign a key or paint a style first.")?;
        let job = super::prepare_keysound_render_job(app, &[entry])?;
        let (tx, rx) = mpsc::channel();
        let (wave, result) = mpsc::channel();
        let selected =
            app.keysound.keysounds.document.reference.as_ref().map(|r| super::reference::sibling(app, &r.name).map(|path| (path, r.clone()))).transpose()?;
        app.keysound.assigned_preview = Some(Preview { generation: app.doc_session.document_generation, revision: app.keysounds_revision(), result });
        app.jobs.async_jobs.keysounds_preview_rx = Some(rx);
        std::thread::spawn(move || {
            let peaks = (|| -> Result<Vec<f32>, String> {
                if let Some((path, want)) = selected
                    && super::reference::read(&path)?.0 != want
                {
                    return Err("Mania reference changed. Select it again.".into());
                }
                let (mut clips, _) = super::render_manifest_clips_standalone(&job, &BounceCancelToken::new())?;
                let samples = clips.pop().ok_or("No audio to preview.")?;
                let peaks = samples.chunks(samples.len().div_ceil(160).max(1)).map(|chunk| chunk.iter().fold(0f32, |peak, x| peak.max(x.abs()))).collect();
                let _ = tx.send((Some(id), Arc::new(AudioClip { samples, channels: 2, sample_rate: RATE }), 0.8));
                Ok(peaks)
            })();
            let _ = wave.send(peaks);
        });
        return Ok(());
    }
    let keys: Vec<usize> = serde_json::from_value(p["keys"].clone()).map_err(|_| "Choose a key.")?;
    if action == "step" {
        let pitches: Vec<u8> = serde_json::from_value(p["pitches"].clone()).map_err(|_| "Choose pitches.")?;
        let key = *keys.first().ok_or("Choose a key.")?;
        let targets = performance::targets(map);
        let target = targets.get(key).ok_or("Key missing.")?;
        if d.assignments.iter().any(|a| a.target.identity() == target.identity()) {
            return Err("This key already has notes. Choose an empty key or assign the notes directly.".into());
        }
        let at = target.time_ms;
        let mut next = d.clone();
        let t = next.tracks.iter_mut().find(|t| t.id == id).unwrap();
        let start = t.notes.len();
        for pitch in pitches {
            t.notes.push(KeysoundNote::new(at, at + 150., pitch, 96))
        }
        let indices = (start..t.notes.len()).collect::<Vec<_>>();
        next.assign(map, id, &indices, &vec![key; indices.len()], false)?;
        next.tracks.iter_mut().find(|t| t.id == id).unwrap().sort_notes();
        *d = next;
        return Ok(());
    }
    d.assign(map, id, &indices, &keys, p["timing"] == true)
}
pub(crate) fn sample_voices(
    inst: &dawsu_audio_instruments::SampleInstrument,
    preset: usize,
    voices: &[Voice],
    decoded: &mut super::DecodedSamples,
) -> Result<Vec<f32>, String> {
    if voices.is_empty() {
        return Err("No assigned notes to render.".into());
    }
    let missing_samples = !inst.missing_samples().is_empty();
    let notes = voices
        .iter()
        .map(|v| dawsu_audio_instruments::SamplerNote { start_ms: v.offset_ms, duration_ms: v.duration_ms, pitch: v.pitch, velocity: v.velocity })
        .collect::<Vec<_>>();
    if voices.iter().any(|v| v.pizzicato || !(10.0..=10000.).contains(&v.duration_ms) || !(0.0..=10000.).contains(&v.offset_ms)) {
        return Err("Use 10 ms to 10 second sample notes without playing styles.".into());
    }
    // The sampler can play the other regions when one fails to decode. An assigned
    // note must include every matching layer in both the preview and the saved WAV.
    let mut render = |notes: &[dawsu_audio_instruments::SamplerNote]| {
        let mut failure = None;
        let result = inst.render_notes_with(preset, notes, RATE, |path| {
            decoded.load(path).inspect_err(|error| {
                failure.get_or_insert_with(|| format!("Could not load {}: {error}", path.display()));
            })
        });
        failure.map_or(result, Err)
    };
    // A sampler can silently skip a zone. Check each velocity layer in isolation,
    // then render together so choke groups and the original mix are preserved.
    for note in &notes {
        let probe = dawsu_audio_instruments::SamplerNote { start_ms: 0., ..*note };
        let audio = render(&[probe])?;
        if !audio.samples.iter().any(|s| s.is_finite() && *s != 0.) {
            return Err(format!("No audible sample for MIDI pitch {} at velocity {}. Check the instrument mapping.", note.pitch, note.velocity));
        }
        if !missing_samples && notes.len() == 1 && note.start_ms == 0. {
            return Ok(audio.samples);
        }
    }
    if missing_samples {
        return Err("Restore missing instrument samples before rendering assigned notes.".into());
    }
    Ok(render(&notes)?.samples)
}
