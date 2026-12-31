use super::{Application, Document, SampleSet, lane_name, sample_path};
use crate::tick_sounds::put_tick_sound;
use dawsu_foundation::{CustomIndex, SampleIdentity, SliderSound, Sound};
use dawsu_hitsounding::tick_render::{TickSound, find_tick_pair, tick_pairs_at};
use dawsu_hitsounding::{Lane, LaneSource, Place};
use dawsu_osu_format::LineId;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

#[path = "slider_body_batch.rs"]
mod slider_body_batch;

/// Read-only cached snapshot of all slider bodies and custom `+5 ms` tick overrides for the
/// collapsible `SliderSamples` drawer (built in one O(M) pass and cached per `ViewStateToken`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SliderDrawerSnapshot {
    pub bodies: Vec<SliderBodyInfo>,
    pub tick_overrides: BTreeMap<i64, (SampleSet, u32)>,
}

/// History label of a tick-override step (keys `TickOverrideUndoLog` entries).
const TICK_STEP: &str = "Slider tick sample";

/// Undo/Redo log for custom `+5 ms` slider tick green-line overrides on the open document.
#[derive(Clone, Debug, Default)]
pub(crate) struct TickOverrideUndoLog {
    /// `Application::opens` the entries belong to: a Save keeps them, opening a map drops them.
    opens: u64,
    entries: BTreeMap<u64, Vec<TickOverrideStep>>,
    /// Lanes a history step (with its label) added to the lane list, keyed like `entries`: Undo
    /// removes them again and Redo puts them back, so a body sound change or a W/E/R toggle leaves
    /// no empty lane behind.
    added_lanes: BTreeMap<u64, (&'static str, Vec<SampleIdentity>)>,
}

/// The history step key and lane list before a step that may add lanes (`begin_lane_step`).
pub(crate) struct LaneStepStart {
    old_global: u64,
    lanes_before: Vec<SampleIdentity>,
}

/// One tick-sound change, kept as the sound before and after rather than whole files: Undo and Redo
/// re-apply it to the file as it is now, so they still work after a Save rewrote the file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TickOverrideStep {
    pub(crate) time_ms: f64,
    pub(crate) before: Option<TickSound>,
    pub(crate) after: Option<TickSound>,
}

impl TickOverrideUndoLog {
    pub(crate) fn restore_ticks(&mut self, opens: u64, changes: Vec<TickOverrideStep>) {
        self.sync_doc(opens);
        // Restore starts a new history with one step over the saved state.
        if !changes.is_empty() {
            self.entries.insert(1, changes);
        }
    }

    fn sync_doc(&mut self, opens: u64) {
        if self.opens != opens {
            self.opens = opens;
            self.entries.clear();
            self.added_lanes.clear();
        }
    }
}

/// History label of a slider body sound step (keys `TickOverrideUndoLog::added_lanes` entries).
const BODY_STEP: &str = "Slider body sounds";

/// Read-only snapshot of a single slider's body, whistle, and tick sound settings.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderBodyInfo {
    pub index: usize,
    pub object: usize,
    pub start_ms: f64,
    pub end_ms: f64,
    pub set: Option<SampleSet>,
    pub whistle: bool,
    pub whistle_set: Option<SampleSet>,
    pub volume: i32,
    pub slide_label: String,
    pub whistle_label: String,
    pub tick_label: String,
    pub tick_times_ms: Vec<f64>,
}

/// Which slider-body component to audition from the Song-bar popover or Inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderBodyPreview {
    Slide,
    Tick,
    Whistle,
}

impl Document {
    /// A single slider selected by any of its hit points.
    pub fn selected_slider_body_index(&self) -> Option<usize> {
        let hits = self.composer.hitsounds();
        let mut selected = self.composer.selected.items().iter();
        let object_of = |moment: usize| match hits.moments().get(moment)?.place() {
            Place::SliderNode { object, .. } => Some(object),
            _ => None,
        };
        let slider = object_of(selected.next()?.moment)?;
        if selected.any(|hit| object_of(hit.moment) != Some(slider)) {
            return None;
        }
        hits.bodies().iter().position(|body| body.object() == slider)
    }
}

impl Application {
    /// Looks up the slider body index matching beatmap `object_index`, if that object is a slider.
    pub fn slider_body_for_object(&self, object_index: usize) -> Option<usize> {
        let doc = self.document()?;
        let line = doc.file.hit_objects_shared().get(object_index)?.line();
        doc.composer.hitsounds().bodies().iter().position(|body| body.object().line() == line)
    }

    /// Returns a read-only summary of slider body `index` (set, whistle, volume, tick timestamps,
    /// and resolved sample labels) for the Song-bar right-click popover and Inspector.
    pub fn slider_body_info(&self, index: usize) -> Option<SliderBodyInfo> {
        let doc = self.document()?;
        let hits = doc.composer.hitsounds();
        let body = hits.bodies().get(index)?;
        let slide = body.slide();
        let whistle_lane = body.whistle_lane();
        let tick = body.tick();
        let object = doc.file.hit_objects_shared().iter().position(|o| o.line() == body.object().line()).unwrap_or(0);
        Some(SliderBodyInfo {
            index,
            object,
            start_ms: body.start().ms(),
            end_ms: body.end().ms(),
            set: body.set(),
            whistle: body.whistle(),
            whistle_set: body.whistle_set(),
            volume: body.volume(),
            slide_label: lane_name(slide),
            whistle_label: lane_name(&whistle_lane),
            tick_label: lane_name(tick),
            tick_times_ms: body.ticks().iter().map(|t| t.ms()).collect(),
        })
    }

    /// Edits slider body `index` directly (without requiring selection first), e.g. from a
    /// right-click on the Song objects bar or instant controls in the Inspector.
    pub fn edit_slider_body_at(
        &mut self,
        index: usize,
        set: Option<SampleSet>,
        whistle_set: Option<Option<SampleSet>>,
        whistle: bool,
        volume: i32,
    ) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider body".into());
        }
        let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
        let body = doc.composer.hitsounds().bodies().get(index).ok_or("Slider body not found")?;
        // A changed volume is never under 5% (R15); a quieter one the map already has may stay.
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let volume = if volume == body.volume() { volume } else { volume.clamp(floor, 100) };
        let changed_set = set.filter(|&set| body.set().is_some_and(|before| before != set));
        let changed_volume = body.volume() != volume;
        let changed_whistle = body.whistle() != whistle;
        let changed_whistle_set = whistle_set.filter(|requested| *requested != body.whistle_set() || requested.is_none() && changed_set.is_some());
        if changed_set.is_none() && changed_whistle_set.is_none() && !changed_volume && !changed_whistle {
            return Ok(());
        }
        let default_mode = doc.composer.default_hitsound_mode;
        let Some(lane_step) = self.begin_lane_step() else { return Err("Open a difficulty first".into()) };
        let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
        doc.composer.apply(BODY_STEP, |hits| {
            if let Some(set) = changed_set {
                hits.set_body_set(index, set);
            }
            if let Some(set) = changed_whistle_set {
                hits.set_body_whistle_set(index, set);
            }
            if changed_whistle {
                hits.set_body_whistle(index, whistle);
            }
            if changed_volume {
                sync_slider_body_volume(hits, index, volume, default_mode);
            }
        });

        self.finish_body_step(BODY_STEP, index, lane_step);
        self.bump_view_revision();
        Ok(())
    }

    /// Shows and loads the sounds slider body `index` plays after history step `label` changed it.
    fn finish_body_step(&mut self, label: &'static str, index: usize, start: LaneStepStart) {
        let body = self.document().and_then(|doc| doc.composer.hitsounds().bodies().get(index));
        for id in body.map(|body| body.playable_lanes().collect::<BTreeSet<_>>()).unwrap_or_default() {
            let _ = self.ensure_slider_lane_clip(&id, true);
        }
        self.finish_lane_step(label, start);
        self.sync_audio();
    }

    /// Call before a history step that may add lanes to the lane list; pass the answer to
    /// `finish_lane_step` after the step and its lane registration.
    pub(crate) fn begin_lane_step(&mut self) -> Option<LaneStepStart> {
        self.editor_view.tick_overrides.sync_doc(self.doc_session.opens);
        let doc = self.doc_session.document.as_ref()?;
        let old_evicted = doc.composer.history.evicted();
        let old_global = old_evicted.saturating_add(doc.composer.history.position() as u64);
        self.editor_view.tick_overrides.added_lanes.retain(|&step, _| step > old_evicted && step <= old_global);
        Some(LaneStepStart { old_global, lanes_before: doc.composer.lanes.clone() })
    }

    /// The lanes history step `label` added belong to it: Undo removes them and Redo puts them back
    /// (`put_added_lanes`). Nothing is recorded when no history step was made.
    pub(crate) fn finish_lane_step(&mut self, label: &'static str, start: LaneStepStart) {
        let Some(doc) = self.doc_session.document.as_ref() else { return };
        let history = &doc.composer.history;
        let new_evicted = history.evicted();
        let new_global = new_evicted.saturating_add(history.position() as u64);
        if new_global == start.old_global {
            return;
        }
        let added: Vec<SampleIdentity> = doc.composer.lanes.iter().filter(|lane| !start.lanes_before.contains(lane)).cloned().collect();
        self.editor_view.tick_overrides.added_lanes.retain(|&step, _| step > new_evicted && step < new_global);
        if !added.is_empty() {
            self.editor_view.tick_overrides.added_lanes.insert(new_global, (label, added));
        }
    }

    /// Auditions slider body `index`'s slide, tick, or whistle sample on demand, decoding and
    /// caching the sample clip if it has not been loaded yet.
    pub fn audition_slider_body(&mut self, index: usize, which: SliderBodyPreview) -> Result<(), String> {
        let (target, volume) = {
            let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first")?;
            let body = doc.composer.hitsounds().bodies().get(index).ok_or("Slider body not found")?;
            match which {
                SliderBodyPreview::Slide => (body.slide().clone(), body.volume()),
                SliderBodyPreview::Tick => {
                    body.tick_events().next().map_or_else(|| (body.tick().clone(), body.volume()), |(_, lane, volume)| (lane.clone(), volume))
                }
                SliderBodyPreview::Whistle => (body.whistle_lane(), body.volume()),
            }
        };
        self.audition_slider_lane(&target, volume)
    }

    fn audition_slider_lane(&mut self, target: &SampleIdentity, volume: i32) -> Result<(), String> {
        let source = self.ensure_slider_lane_clip(target, false)?;
        let gain = dawsu_hitsounding::listen::gain(target, volume) as f32;
        if let (Some(audio), Some(doc)) = (&self.playback.audio, &self.doc_session.document)
            && let Some(clip) = self.listen_clip(doc.composer.hitsounds(), &self.playback.samples, &source)
        {
            audio.audition(clip.clone(), gain);
        }
        Ok(())
    }

    pub(crate) fn ensure_slider_lane_clip(&mut self, id: &SampleIdentity, register_composer_lane: bool) -> Result<SampleIdentity, String> {
        let (folder, lane, pending_snapshot) = {
            let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
            let hits = doc.composer.history.document();
            let lane = hits.lane(id).cloned().unwrap_or_else(|| Lane { identity: id.clone(), source: LaneSource::Skin });
            if register_composer_lane && hits.lane(id).is_some() && !doc.composer.lanes.contains(&lane.identity) {
                doc.composer.lanes.push(lane.identity.clone());
            }
            let folder = doc.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
            (folder, lane, doc.pending.clone())
        };
        let source = lane.plays_as();
        if self.playback.samples.contains_key(&source) {
            return Ok(source);
        }
        let defaults = &self.shell.preferences.default_samples;
        let defaults_list = crate::pending::sample_folder(defaults);
        match sample_path(&lane, &folder, &pending_snapshot, defaults, &defaults_list)
            .and_then(|path| dawsu_audio::decode(&path).map_err(|err| err.to_string()))
        {
            Ok(clip) => {
                self.playback.samples.insert(source.clone(), clip);
            }
            Err(error) if !self.shell.warnings.contains(&error) => {
                self.shell.warnings.push(error);
                self.editor_view.view_revision = self.editor_view.view_revision.wrapping_add(1);
            }
            Err(_) => {}
        }
        Ok(source)
    }

    /// Persists whether the collapsible `SliderSamples` drawer above `Song · objects` is expanded.
    pub fn set_slider_samples_drawer_open(&mut self, open: bool) {
        if self.shell.preferences.slider_samples_drawer_open == open {
            return;
        }
        self.shell.preferences.slider_samples_drawer_open = open;
        self.save_preferences();
        self.bump_view_revision();
    }

    /// Returns a single-pass snapshot of all slider bodies and active custom `+5 ms` tick
    /// overrides (O(M) over hit objects/timing points, intended to be cached per `ViewStateToken`).
    pub fn slider_drawer_snapshot(&self) -> SliderDrawerSnapshot {
        let Some(doc) = self.document() else {
            return SliderDrawerSnapshot::default();
        };
        let obj_index_by_line: HashMap<LineId, usize> = doc.file.hit_objects_shared().iter().enumerate().map(|(i, o)| (o.line(), i)).collect();
        let hits = doc.composer.hitsounds();
        let bodies: Vec<SliderBodyInfo> = hits
            .bodies()
            .iter()
            .enumerate()
            .map(|(index, body)| {
                let slide = body.slide();
                let whistle_lane = body.whistle_lane();
                let tick = body.tick();
                let object = obj_index_by_line.get(&body.object().line()).copied().unwrap_or(0);
                SliderBodyInfo {
                    index,
                    object,
                    start_ms: body.start().ms(),
                    end_ms: body.end().ms(),
                    set: body.set(),
                    whistle: body.whistle(),
                    whistle_set: body.whistle_set(),
                    volume: body.volume(),
                    slide_label: lane_name(slide),
                    whistle_label: lane_name(&whistle_lane),
                    tick_label: lane_name(tick),
                    tick_times_ms: body.ticks().iter().map(|t| t.ms()).collect(),
                }
            })
            .collect();
        let tick_times: Vec<f64> = bodies.iter().flat_map(|body| body.tick_times_ms.iter().copied()).collect();
        let tick_overrides = tick_pairs_at(&doc.file, &tick_times)
            .into_iter()
            .map(|(time_ms, pair)| (time_ms.round() as i64, (pair.sound.sample_set, pair.sound.custom_index)))
            .collect();
        SliderDrawerSnapshot { bodies, tick_overrides }
    }

    /// Toggles or sets a slider body's `sliderslide` sample set in one Undo step.
    /// If the slider already uses `target_set`, cycles `Normal -> Soft -> Drum -> Normal`.
    pub fn toggle_slider_slide_lane(&mut self, index: usize, target_set: SampleSet) -> Result<SampleSet, String> {
        let info = self.slider_body_info(index).ok_or("Slider body not found")?;
        let next = if info.set == Some(target_set) {
            match target_set {
                SampleSet::Normal => SampleSet::Soft,
                SampleSet::Soft => SampleSet::Drum,
                SampleSet::Drum => SampleSet::Normal,
            }
        } else {
            target_set
        };
        self.edit_slider_body_at(index, Some(next), None, info.whistle, info.volume)?;
        if self.shell.preferences.audition {
            let _ = self.audition_slider_body(index, SliderBodyPreview::Slide);
        }
        Ok(next)
    }

    /// Toggles a slider body's `sliderwhistle` bar in one Undo step.
    /// If off, enables it with `target_set`; if on with another set, switches to `target_set`;
    /// if already on with `target_set`, turns it off.
    pub fn toggle_slider_whistle_lane(&mut self, index: usize, target_set: SampleSet) -> Result<bool, String> {
        let info = self.slider_body_info(index).ok_or("Slider body not found")?;
        let effective_set = info.whistle_set.or(info.set);
        let (next_on, next_set) = if !info.whistle || effective_set != Some(target_set) { (true, Some(Some(target_set))) } else { (false, None) };
        self.edit_slider_body_at(index, None, next_set, next_on, info.volume)?;
        if next_on && self.shell.preferences.audition {
            let _ = self.audition_slider_body(index, SliderBodyPreview::Whistle);
        }
        Ok(next_on)
    }

    /// Returns the custom per-tick override `(SampleSet, custom_index >= 2)` dawsu! wrote at
    /// `time_ms` (format-offset aware for `.osu` v4 and earlier). A mapper's own green line with
    /// index 2+ that also changes SV or kiai is not one (`find_tick_pair`, the rule clearing uses).
    pub fn slider_tick_override_at(&self, time_ms: f64) -> Option<(SampleSet, u32)> {
        let doc = self.document()?;
        find_tick_pair(&doc.file, time_ms).map(|pair| (pair.sound.sample_set, pair.sound.custom_index))
    }

    /// Auditions a slider tick at `time_ms`, playing its active custom `<set>-slidertick<N>`
    /// override when set or falling back to the slider's native tick sample.
    pub fn audition_slider_tick_at(&mut self, body_index: usize, time_ms: f64) -> Result<(), String> {
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first")?;
        let body = doc.composer.hitsounds().bodies().get(body_index).ok_or("Slider body not found")?;
        let (lane, volume) = if let Some(pair) = find_tick_pair(&doc.file, time_ms) {
            let TickSound { sample_set: set, custom_index, volume } = pair.sound;
            (SampleIdentity::Standard { set, sound: Sound::Slider(SliderSound::Tick), index: CustomIndex::new(custom_index) }, volume)
        } else if let Some((_, lane, volume)) = body.tick_events().find(|(t, _, _)| t.ms().round() == time_ms.round()) {
            (lane.clone(), volume)
        } else {
            (body.tick().clone(), body.volume())
        };
        self.audition_slider_lane(&lane, volume)
    }

    /// Atomically clears any custom tick override at `time_ms` and sets the slider body's native
    /// sample set (shared with `sliderslide` per osu! rules) in a single Undo step.
    pub fn set_slider_tick_native_set(&mut self, body_index: usize, time_ms: f64, set: SampleSet) -> Result<(), String> {
        let info = self.slider_body_info(body_index).ok_or("Slider body not found")?;
        if self.slider_tick_override_at(time_ms).is_some() {
            self.set_slider_tick_override_with_body_set(body_index, time_ms, None, Some(set))?;
        } else {
            self.edit_slider_body_at(body_index, Some(set), None, info.whistle, info.volume)?;
        }
        if self.shell.preferences.audition {
            let _ = self.audition_slider_body(body_index, SliderBodyPreview::Tick);
        }
        Ok(())
    }

    /// Lists custom `<set>-slidertick<N>` sample files (`N >= 2`) on disk or pending Save.
    pub fn custom_slidertick_samples(&self) -> Vec<(SampleSet, u32, String)> {
        let Some(doc) = self.document() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for name in doc.files.iter().map(String::as_str).chain(doc.pending.files().map(|f| f.name.as_str())) {
            let lower = name.to_ascii_lowercase();
            let stem = lower.rsplit_once('.').map_or(lower.as_str(), |(s, _)| s);
            let parsed = [("normal-slidertick", SampleSet::Normal), ("soft-slidertick", SampleSet::Soft), ("drum-slidertick", SampleSet::Drum)]
                .into_iter()
                .find_map(|(prefix, set)| stem.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok()).filter(|&n| n >= 2).map(|n| (set, n)));
            if let Some((set, idx)) = parsed {
                out.push((set, idx, name.to_owned()));
            }
        }
        out.sort_by_key(|a| (a.0 as u8, a.1));
        out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        out
    }

    /// Imports an audio file from disk as a custom `<set>-slidertick<N>.<ext>` sample in the
    /// open mapset folder (never overwriting an existing file) and assigns it to the slider tick
    /// at `time_ms` in one Undo step.
    pub fn import_custom_slidertick_sample(
        &mut self,
        body_index: usize,
        time_ms: f64,
        set: SampleSet,
        source: &Path,
    ) -> Result<(SampleSet, u32, String), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before importing a slider tick sample".into());
        }
        if self.slider_body_info(body_index).is_none() {
            return Err("Slider body not found".into());
        }
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first")?;
        let folder = doc.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| format!("Opening mapset folder: {e}"))?;
        let canonical = source.canonicalize().map_err(|e| format!("Opening {}: {e}", source.display()))?;
        let raw_ext = canonical
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|e| matches!(e.as_str(), "wav" | "ogg" | "mp3" | "flac"))
            .ok_or("Choose a WAV, OGG, MP3, or FLAC audio file.")?;

        // If the chosen file is already a `<set>-slidertick<N>` inside this mapset folder, reuse it directly.
        if raw_ext != "flac"
            && canonical.parent() == Some(folder.as_path())
            && let Some(existing_name) = canonical.file_name().and_then(|n| n.to_str()).map(str::to_owned)
            && let Some(SampleIdentity::Standard { set: existing_set, sound: Sound::Slider(SliderSound::Tick), index }) =
                dawsu_hitsounding::rules::read_sample_file_name(&existing_name)
            && index.get() >= 2
        {
            let clip = dawsu_audio::decode(&canonical).map_err(|e| e.to_string())?;
            let doc = self.doc_session.document.as_mut().expect("checked above");
            if !doc.files.iter().any(|f| f.eq_ignore_ascii_case(&existing_name)) {
                doc.files.push(existing_name.clone());
                doc.files.sort();
                doc.files.dedup();
            }
            doc.composer.history.update_external(|hits| hits.add_folder_samples(std::slice::from_ref(&existing_name)));
            self.playback.samples.insert(SampleIdentity::File(existing_name.clone()), clip);
            self.set_slider_tick_override(body_index, time_ms, Some((existing_set, index.get())))?;
            if self.shell.preferences.audition {
                let _ = self.audition_slider_tick_at(body_index, time_ms);
            }
            self.shell.status = format!("Assigned {existing_name} to slider tick");
            return Ok((existing_set, index.get(), existing_name));
        }

        let (ext, bytes, clip) = crate::lane_edit::stage_sample_source(&canonical)?;
        let slug = match set {
            SampleSet::Normal => "normal",
            SampleSet::Soft => "soft",
            SampleSet::Drum => "drum",
        };
        let doc = self.doc_session.document.as_ref().expect("checked above");
        let listing = crate::pending::listing(&folder, &doc.pending)?;
        let (reserved, references) = crate::layers::reservations(&folder, &listing)?;
        let taken_stems: BTreeSet<String> = listing
            .into_iter()
            .chain(references)
            .chain(doc.files.iter().cloned())
            .chain(doc.pending.taken_names())
            .map(|name| {
                let lower = name.to_ascii_lowercase();
                match lower.rsplit_once('.') {
                    Some((stem, _)) => stem.to_owned(),
                    None => lower,
                }
            })
            .collect();

        let idx = (2u32..=9999)
            .find(|idx| !reserved.contains(idx) && !taken_stems.contains(&format!("{slug}-slidertick{idx}")))
            .ok_or("No free custom slider tick index available in this mapset")?;
        let filename = format!("{slug}-slidertick{idx}.{ext}");
        self.add_new_sound(&filename, &bytes)?;
        let doc = self.doc_session.document.as_mut().expect("checked above");
        doc.composer.history.update_external(|hits| hits.add_folder_samples(std::slice::from_ref(&filename)));
        self.playback.samples.insert(SampleIdentity::File(filename.clone()), clip);
        self.set_slider_tick_override(body_index, time_ms, Some((set, idx)))?;
        if self.shell.preferences.audition {
            let _ = self.audition_slider_tick_at(body_index, time_ms);
        }
        self.shell.status = format!("Assigned {filename} to slider tick");
        Ok((set, idx, filename))
    }

    /// Sets or clears a 100% osu!-legal per-tick custom sample override at `time_ms` via the
    /// `+5 ms` green-line engine (`dawsu_hitsounding::tick_render::apply_tick_greenlines`),
    /// tracked in Undo/Redo history and dirty state.
    pub fn set_slider_tick_override(&mut self, body_index: usize, time_ms: f64, custom: Option<(SampleSet, u32)>) -> Result<(), String> {
        self.set_slider_tick_override_with_body_set(body_index, time_ms, custom, None)
    }

    fn set_slider_tick_override_with_body_set(
        &mut self,
        body_index: usize,
        time_ms: f64,
        custom: Option<(SampleSet, u32)>,
        also_body_set: Option<SampleSet>,
    ) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider tick".into());
        }
        let info = self.slider_body_info(body_index).ok_or("Slider body not found")?;
        let before = self.doc_session.document.as_ref().and_then(|doc| find_tick_pair(&doc.file, time_ms)).map(|pair| pair.sound);
        let after = custom.filter(|&(_, custom_index)| custom_index >= 2).map(|(sample_set, custom_index)| TickSound {
            sample_set,
            custom_index,
            volume: info.volume.clamp(5, 100),
        });
        if before.is_none() && after.is_none() {
            // Nothing of dawsu!'s to clear: no History step, the map stays as it is.
            if let Some(set) = also_body_set {
                self.edit_slider_body_at(body_index, Some(set), None, info.whistle, info.volume)?;
            }
            return Ok(());
        }

        let changed_set = also_body_set.filter(|&set| info.set.is_some_and(|before| before != set));
        let Some(lane_step) = self.begin_lane_step() else { return Err("Open a difficulty first".into()) };
        let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
        let old_evicted = doc.composer.history.evicted();
        let old_global = old_evicted.saturating_add(doc.composer.history.position() as u64);
        self.editor_view.tick_overrides.entries.retain(|&step, _| step > old_evicted && step <= old_global);
        let _ = doc.composer.history.apply::<(), ()>(TICK_STEP, true, |hits| {
            if let Some(set) = changed_set {
                hits.set_body_set(body_index, set);
            }
            Ok(())
        });
        let new_evicted = doc.composer.history.evicted();
        let new_global = new_evicted.saturating_add(doc.composer.history.position() as u64);
        self.editor_view.tick_overrides.entries.retain(|&step, _| step > new_evicted);
        self.editor_view.tick_overrides.entries.insert(new_global, vec![TickOverrideStep { time_ms, before, after }]);
        put_tick_sound(&mut doc.file, time_ms, after);
        put_tick_sound(&mut doc.compile_base, time_ms, after);
        if changed_set.is_some() {
            self.finish_body_step(TICK_STEP, body_index, lane_step);
        } else {
            self.finish_lane_step(TICK_STEP, lane_step);
        }

        self.refresh_recovery_edit();
        self.bump_view_revision();
        Ok(())
    }

    /// Whether history step `key` (`evicted + position`) is still a tick-override step: an entry
    /// left from a redo branch that another edit replaced never applies.
    fn is_tick_step(&self, key: u64) -> bool {
        self.step_label_is(key, TICK_STEP) || self.step_label_is(key, "Restore recovery copy")
    }

    fn step_label_is(&self, key: u64, label: &str) -> bool {
        self.doc_session.document.as_ref().is_some_and(|d| {
            let history = &d.composer.history;
            let index = key.checked_sub(history.evicted()).and_then(|p| usize::try_from(p).ok()).and_then(|p| p.checked_sub(1));
            index.and_then(|i| history.steps().get(i).copied()) == Some(label)
        })
    }

    pub(crate) fn apply_tick_override_undo(&mut self, before_key: u64) {
        self.put_tick_step(before_key, |step| step.before);
        self.put_added_lanes(before_key, false);
    }

    /// Removes (`show == false`) or puts back the lanes history step `key` added. A lane that
    /// still has hits is never removed, and an entry left from a replaced redo branch never applies.
    fn put_added_lanes(&mut self, key: u64, show: bool) {
        self.editor_view.tick_overrides.sync_doc(self.doc_session.opens);
        let Some((label, lanes)) = self.editor_view.tick_overrides.added_lanes.get(&key).cloned() else { return };
        if !self.step_label_is(key, label) {
            return;
        }
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        let hits = doc.composer.history.document();
        let mut changed = false;
        for lane in lanes {
            let in_list = doc.composer.lanes.contains(&lane);
            if show && !in_list && hits.lane(&lane).is_some() {
                doc.composer.lanes.push(lane);
                changed = true;
            } else if !show && in_list && hits.lane(&lane).is_none() {
                doc.composer.lanes.retain(|l| *l != lane);
                changed = true;
            }
        }
        if changed {
            self.bump_view_revision();
        }
    }

    /// Re-applies the tick sound history step `key` names (`pick` chooses before or after) to the
    /// file and compile base as they are now.
    fn put_tick_step(&mut self, key: u64, pick: impl Fn(&TickOverrideStep) -> Option<TickSound>) {
        self.editor_view.tick_overrides.sync_doc(self.doc_session.opens);
        if self.is_tick_step(key)
            && let Some(steps) = self.editor_view.tick_overrides.entries.get(&key)
            && let Some(doc) = self.doc_session.document.as_mut()
        {
            for step in steps {
                put_tick_sound(&mut doc.file, step.time_ms, pick(step));
                put_tick_sound(&mut doc.compile_base, step.time_ms, pick(step));
            }
            self.bump_view_revision();
        }
    }

    /// A History panel jump from `from` to `to`: each crossed tick-override step is undone or redone
    /// in order, keyed like Undo/Redo (`evicted + position`).
    pub(crate) fn apply_tick_overrides_for_history_jump(&mut self, from: usize, to: usize) {
        let Some(evicted) = self.doc_session.document.as_ref().map(|d| d.composer.history.evicted()) else { return };
        if to < from {
            for step in ((to + 1)..=from).rev() {
                self.apply_tick_override_undo(evicted.saturating_add(step as u64));
            }
        } else {
            for step in (from + 1)..=to {
                self.apply_tick_override_redo(evicted.saturating_add(step as u64));
            }
        }
    }

    pub(crate) fn apply_tick_override_redo(&mut self, after_key: u64) {
        self.put_tick_step(after_key, |step| step.after);
        self.put_added_lanes(after_key, true);
    }
}

/// Updates slider body `index`'s volume and syncs its slider head (stopping quiet hits at `SAVED_VOLUME_FLOOR`).
fn sync_slider_body_volume(hits: &mut dawsu_hitsounding::Hitsounds, index: usize, volume: i32, default_mode: bool) {
    let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
    hits.set_body_volume(index, volume);
    let object = hits.bodies()[index].object();
    if let Some(head) = hits.moments().iter().position(|m| m.place() == Place::SliderNode { object, node: 0 }) {
        let id = dawsu_hitsounding::MomentId(head);
        if default_mode {
            hits.set_volume(id, volume);
        } else {
            let quiet: Vec<_> = hits.moment(id).hits().filter(|l| hits.moment(id).hit_volume(l) < floor).cloned().collect();
            for lane in quiet {
                hits.set_hit_volume(id, &lane, floor);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/slider_body.rs"]
mod tests;
