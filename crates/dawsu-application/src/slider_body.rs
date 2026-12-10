use super::{Application, Document, SampleSet, lane_name, sample_path};
use dawsu_foundation::{CustomIndex, SampleIdentity, SliderSound, Sound};
use dawsu_hitsounding::lazer::control_points::offset_for;
use dawsu_hitsounding::{Lane, LaneSource, Place};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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
    doc_gen: u64,
    injected_times_ms: BTreeSet<i64>,
    entries: BTreeMap<u64, TickOverrideStep>,
}

#[derive(Clone, Debug)]
struct TickOverrideStep {
    before_file: OsuFile,
    before_base: OsuFile,
    before_injected: BTreeSet<i64>,
    after_file: OsuFile,
    after_base: OsuFile,
    after_injected: BTreeSet<i64>,
}

impl TickOverrideUndoLog {
    fn sync_doc(&mut self, doc_gen: u64) {
        if self.doc_gen != doc_gen {
            self.doc_gen = doc_gen;
            self.injected_times_ms.clear();
            self.entries.clear();
        }
    }
}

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
        let line = doc.file.hit_objects().get(object_index)?.line();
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
        let object = doc.file.hit_objects().iter().position(|o| o.line() == body.object().line()).unwrap_or(0);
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

    /// Edits the currently selected slider's body sounds (selection-guarded wrapper around
    /// [`Self::edit_slider_body_at`]).
    pub fn edit_slider_body(
        &mut self,
        index: usize,
        set: Option<SampleSet>,
        whistle_set: Option<Option<SampleSet>>,
        whistle: bool,
        volume: i32,
    ) -> Result<(), String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider body".into());
        }
        let doc = self.document.as_ref().ok_or("Open a difficulty first")?;
        if doc.selected_slider_body_index() != Some(index) {
            return Err("Select a hit point on the slider to change its body sounds".into());
        }
        self.edit_slider_body_at(index, set, whistle_set, whistle, volume)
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
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider body".into());
        }
        let doc = self.document.as_mut().ok_or("Open a difficulty first")?;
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
        doc.composer.apply("Slider body sounds", |hits| {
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
                hits.set_body_volume(index, volume);
                // The head's hits move with the body and stop at 5% too.
                let object = hits.bodies()[index].object();
                let head = hits.moments().iter().position(|m| m.place() == Place::SliderNode { object, node: 0 });
                if let Some(head) = head {
                    let id = dawsu_hitsounding::MomentId(head);
                    if default_mode {
                        hits.set_volume(id, volume);
                    } else {
                        let quiet: Vec<_> = hits.moment(id).hits().filter(|lane| hits.moment(id).hit_volume(lane) < floor).cloned().collect();
                        for lane in quiet {
                            hits.set_hit_volume(id, &lane, floor);
                        }
                    }
                }
            }
        });

        let playable_lanes = {
            let hits = self.document.as_ref().ok_or("Open a difficulty first")?.composer.history.document();
            let body = &hits.bodies()[index];
            [Some(body.slide().clone()), body.whistle().then(|| body.whistle_lane()), (!body.ticks().is_empty()).then(|| body.tick().clone())]
        };
        for id in playable_lanes.into_iter().flatten() {
            let _ = self.ensure_slider_lane_clip(&id, true);
        }
        self.sync_audio();
        self.bump_view_revision();
        Ok(())
    }

    /// Auditions slider body `index`'s slide, tick, or whistle sample on demand, decoding and
    /// caching the sample clip if it has not been loaded yet.
    pub fn audition_slider_body(&mut self, index: usize, which: SliderBodyPreview) -> Result<(), String> {
        let (target, volume) = {
            let doc = self.document.as_ref().ok_or("Open a difficulty first")?;
            let body = doc.composer.hitsounds().bodies().get(index).ok_or("Slider body not found")?;
            let id = match which {
                SliderBodyPreview::Slide => body.slide().clone(),
                SliderBodyPreview::Tick => body.tick().clone(),
                SliderBodyPreview::Whistle => body.whistle_lane(),
            };
            (id, body.volume())
        };
        let source = self.ensure_slider_lane_clip(&target, false)?;
        let gain = (volume as f32 / 100.0).clamp(0.05, 1.0);
        if let (Some(audio), Some(doc)) = (&self.audio, &self.document)
            && let Some(clip) = self.listen_clip(doc.composer.hitsounds(), &self.samples, &source)
        {
            audio.audition(clip.clone(), gain);
        }
        Ok(())
    }

    pub(crate) fn ensure_slider_lane_clip(&mut self, id: &SampleIdentity, register_composer_lane: bool) -> Result<SampleIdentity, String> {
        let (folder, lane, pending_snapshot) = {
            let doc = self.document.as_mut().ok_or("Open a difficulty first")?;
            let hits = doc.composer.history.document();
            let lane = hits.lane(id).cloned().unwrap_or_else(|| Lane { identity: id.clone(), source: LaneSource::Skin });
            if register_composer_lane && hits.lane(id).is_some() && !doc.composer.lanes.contains(&lane.identity) {
                doc.composer.lanes.push(lane.identity.clone());
            }
            let folder = doc.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
            (folder, lane, doc.pending.clone())
        };
        let source = lane.plays_as();
        if self.samples.contains_key(&source) {
            return Ok(source);
        }
        let defaults = &self.preferences.default_samples;
        let defaults_list = crate::pending::sample_folder(defaults);
        match sample_path(&lane, &folder, &pending_snapshot, defaults, &defaults_list)
            .and_then(|path| dawsu_audio::decode(&path).map_err(|err| err.to_string()))
        {
            Ok(clip) => {
                self.samples.insert(source.clone(), clip);
            }
            Err(error) if !self.warnings.contains(&error) => {
                self.warnings.push(error);
                self.view_revision = self.view_revision.wrapping_add(1);
            }
            Err(_) => {}
        }
        Ok(source)
    }

    /// Persists whether the collapsible `SliderSamples` drawer above `Song · objects` is expanded.
    pub fn set_slider_samples_drawer_open(&mut self, open: bool) {
        if self.preferences.slider_samples_drawer_open == open {
            return;
        }
        self.preferences.slider_samples_drawer_open = open;
        self.save_preferences();
        self.bump_view_revision();
    }

    /// Returns a single-pass snapshot of all slider bodies and active custom `+5 ms` tick
    /// overrides (O(M) over hit objects/timing points, intended to be cached per `ViewStateToken`).
    pub fn slider_drawer_snapshot(&self) -> SliderDrawerSnapshot {
        let Some(doc) = self.document() else {
            return SliderDrawerSnapshot::default();
        };
        let obj_index_by_line: HashMap<LineId, usize> = doc.file.hit_objects().iter().enumerate().map(|(i, o)| (o.line(), i)).collect();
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
        let offset = offset_for(doc.file.format_version());
        let mut tick_overrides = BTreeMap::new();
        for tp in doc.file.timing_points() {
            if tp.uninherited() {
                continue;
            }
            let idx = tp.sample_index().unwrap_or(0).max(0) as u32;
            if idx < 2 {
                continue;
            }
            let set = match tp.sample_set().unwrap_or(1) {
                2 => SampleSet::Soft,
                3 => SampleSet::Drum,
                _ => SampleSet::Normal,
            };
            tick_overrides.insert((tp.time() + offset).round() as i64, (set, idx));
        }
        SliderDrawerSnapshot { bodies, tick_overrides }
    }

    /// Returns read-only summaries for every slider body in the open difficulty.
    pub fn slider_bodies_summary(&self) -> Vec<SliderBodyInfo> {
        self.slider_drawer_snapshot().bodies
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
        if self.preferences.audition {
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
        if next_on && self.preferences.audition {
            let _ = self.audition_slider_body(index, SliderBodyPreview::Whistle);
        }
        Ok(next_on)
    }

    /// Returns any custom per-tick green-line override `(SampleSet, custom_index >= 2)` at `time_ms`
    /// (format-offset aware for `.osu` v4 and earlier).
    pub fn slider_tick_override_at(&self, time_ms: f64) -> Option<(SampleSet, u32)> {
        let doc = self.document()?;
        let offset = offset_for(doc.file.format_version());
        let tp = doc.file.timing_points().into_iter().find(|tp| !tp.uninherited() && ((tp.time() + offset) - time_ms).abs() <= 1.0)?;
        let idx = tp.sample_index().unwrap_or(0).max(0) as u32;
        if idx < 2 {
            return None;
        }
        let set = match tp.sample_set().unwrap_or(1) {
            2 => SampleSet::Soft,
            3 => SampleSet::Drum,
            _ => SampleSet::Normal,
        };
        Some((set, idx))
    }

    /// Auditions a slider tick at `time_ms`, playing its active custom `<set>-slidertick<N>`
    /// override when set or falling back to the slider's native tick sample.
    pub fn audition_slider_tick_at(&mut self, body_index: usize, time_ms: f64) -> Result<(), String> {
        if let Some((set, idx)) = self.slider_tick_override_at(time_ms) {
            let volume = self.slider_body_info(body_index).ok_or("Slider body not found")?.volume;
            let id = SampleIdentity::Standard { set, sound: Sound::Slider(SliderSound::Tick), index: CustomIndex::new(idx) };
            let source = self.ensure_slider_lane_clip(&id, false)?;
            let gain = (volume as f32 / 100.0).clamp(0.05, 1.0);
            if let (Some(audio), Some(doc)) = (&self.audio, &self.document)
                && let Some(clip) = self.listen_clip(doc.composer.hitsounds(), &self.samples, &source)
            {
                audio.audition(clip.clone(), gain);
            }
            return Ok(());
        }
        self.audition_slider_body(body_index, SliderBodyPreview::Tick)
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
        if self.preferences.audition {
            let _ = self.audition_slider_body(body_index, SliderBodyPreview::Tick);
        }
        Ok(())
    }

    /// Lists custom `<set>-slidertick<N>` sample files (`N >= 2`) present in the mapset folder.
    pub fn custom_slidertick_samples(&self) -> Vec<(SampleSet, u32, String)> {
        let Some(doc) = self.document() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for name in &doc.files {
            let lower = name.to_ascii_lowercase();
            let stem = lower.rsplit_once('.').map_or(lower.as_str(), |(s, _)| s);
            let parsed = [("normal-slidertick", SampleSet::Normal), ("soft-slidertick", SampleSet::Soft), ("drum-slidertick", SampleSet::Drum)]
                .into_iter()
                .find_map(|(prefix, set)| stem.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok()).filter(|&n| n >= 2).map(|n| (set, n)));
            if let Some((set, idx)) = parsed {
                out.push((set, idx, name.clone()));
            }
        }
        out.sort_by_key(|a| (a.0 as u8, a.1));
        out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        out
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
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider tick".into());
        }
        let info = self.slider_body_info(body_index).ok_or("Slider body not found")?;
        let doc_gen = self.document_generation();
        self.tick_overrides.sync_doc(doc_gen);

        let key_ms = time_ms.round() as i64;
        // A Save or reopen starts a new document generation, which forgets what this session
        // injected; an override line still in the file is removed all the same.
        let was_injected = self.tick_overrides.injected_times_ms.contains(&key_ms) || self.slider_tick_override_at(time_ms).is_some();
        let before_injected = self.tick_overrides.injected_times_ms.clone();

        let (before_file, before_base, after_file, after_base, after_injected) = {
            let doc = self.document.as_ref().ok_or("Open a difficulty first")?;
            let before_file = doc.file.clone();
            let before_base = doc.compile_base.clone();
            let mut next_file = before_file.clone();
            let mut next_base = before_base.clone();
            let mut next_injected = before_injected.clone();

            if was_injected {
                remove_injected_tick_greenline_at(&mut next_file, time_ms);
                remove_injected_tick_greenline_at(&mut next_base, time_ms);
                next_injected.remove(&key_ms);
            }
            if let Some((sample_set, custom_index)) = custom
                && custom_index >= 2
            {
                let write = [dawsu_hitsounding::tick_render::TickWrite { time_ms, sample_set, custom_index, volume: info.volume }];
                let (pf, _) = dawsu_hitsounding::tick_render::apply_tick_greenlines(&next_file, &write);
                let (pb, _) = dawsu_hitsounding::tick_render::apply_tick_greenlines(&next_base, &write);
                next_file = pf;
                next_base = pb;
                next_injected.insert(key_ms);
            }
            (before_file, before_base, next_file, next_base, next_injected)
        };

        let doc = self.document.as_mut().ok_or("Open a difficulty first")?;
        let old_evicted = doc.composer.history.evicted();
        let old_global = old_evicted.saturating_add(doc.composer.history.position() as u64);
        self.tick_overrides.entries.retain(|&step, _| step > old_evicted && step <= old_global);
        let _ = doc.composer.history.apply::<(), ()>(TICK_STEP, true, |hits| {
            if let Some(set) = also_body_set
                && hits.bodies().get(body_index).and_then(|b| b.set()).is_some_and(|before| before != set)
            {
                hits.set_body_set(body_index, set);
            }
            Ok(())
        });
        let new_evicted = doc.composer.history.evicted();
        let new_global = new_evicted.saturating_add(doc.composer.history.position() as u64);
        self.tick_overrides.entries.retain(|&step, _| step > new_evicted);
        self.tick_overrides.entries.insert(
            new_global,
            TickOverrideStep {
                before_file,
                before_base,
                before_injected,
                after_file: after_file.clone(),
                after_base: after_base.clone(),
                after_injected: after_injected.clone(),
            },
        );
        self.tick_overrides.injected_times_ms = after_injected;
        doc.file = after_file;
        doc.compile_base = after_base;

        self.refresh_recovery_edit();
        self.bump_view_revision();
        Ok(())
    }

    /// Whether history step `key` (`evicted + position`) is still a tick-override step: an entry
    /// left from a redo branch that another edit replaced never applies.
    fn is_tick_step(&self, key: u64) -> bool {
        self.document.as_ref().is_some_and(|d| {
            let history = &d.composer.history;
            let index = key.checked_sub(history.evicted()).and_then(|p| usize::try_from(p).ok()).and_then(|p| p.checked_sub(1));
            index.and_then(|i| history.steps().get(i).copied()) == Some(TICK_STEP)
        })
    }

    pub(crate) fn apply_tick_override_undo(&mut self, before_key: u64) {
        let doc_gen = self.document_generation();
        self.tick_overrides.sync_doc(doc_gen);
        if self.is_tick_step(before_key)
            && let Some(step) = self.tick_overrides.entries.get(&before_key).cloned()
            && let Some(doc) = self.document.as_mut()
        {
            doc.file = step.before_file;
            doc.compile_base = step.before_base;
            self.tick_overrides.injected_times_ms = step.before_injected;
            self.bump_view_revision();
        }
    }

    /// A History panel jump from `from` to `to`: each crossed tick-override step is undone or redone
    /// in order, keyed like Undo/Redo (`evicted + position`).
    pub(crate) fn apply_tick_overrides_for_history_jump(&mut self, from: usize, to: usize) {
        let Some(evicted) = self.document.as_ref().map(|d| d.composer.history.evicted()) else { return };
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
        let doc_gen = self.document_generation();
        self.tick_overrides.sync_doc(doc_gen);
        if self.is_tick_step(after_key)
            && let Some(step) = self.tick_overrides.entries.get(&after_key).cloned()
            && let Some(doc) = self.document.as_mut()
        {
            doc.file = step.after_file;
            doc.compile_base = step.after_base;
            self.tick_overrides.injected_times_ms = step.after_injected;
            self.bump_view_revision();
        }
    }
}

fn remove_injected_tick_greenline_at(file: &mut OsuFile, time_ms: f64) {
    let offset = offset_for(file.format_version());
    let tps = file.timing_points();
    let mut lines = Vec::new();
    for (i, tp) in tps.iter().enumerate() {
        if !tp.uninherited() && ((tp.time() + offset) - time_ms).abs() <= 1.0 && tp.sample_index().unwrap_or(0) >= 2 {
            lines.push(tp.line());
            if let Some(next) = tps.get(i + 1)
                && !next.uninherited()
                && (next.time() - tp.time() - dawsu_hitsounding::tick_render::TICK_REVERT_MS).abs() <= 1.5
            {
                lines.push(next.line());
            }
        }
    }
    for line in lines {
        let _ = file.remove_green_line(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::{
        fs,
        time::{Duration, Instant},
    };

    #[test]
    fn a_slider_body_volume_under_5_percent_becomes_5() {
        let fixture = Scratch::new("slider-body-volume-floor");
        let path = fixture.path("Slider.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "slider fixture did not open");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        app.command("selectAll");
        let whistle = app.document().unwrap().composer.hitsounds().bodies()[0].whistle();
        app.edit_slider_body(0, None, None, whistle, 2).unwrap();

        let hits = app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.bodies()[0].volume(), 5, "typing 2 gives 5");
        let object = hits.bodies()[0].object();
        let head = hits.moments().iter().find(|m| m.place() == Place::SliderNode { object, node: 0 }).expect("the slider has a head");
        assert_eq!(head.volume(), 5, "the head moves with the body and stops at 5");
        assert!(head.hits().all(|lane| head.hit_volume(lane) >= 5));
    }

    #[test]
    fn edited_slider_cues_load_and_play_new_slide_whistle_and_tick_samples() {
        let fixture = Scratch::new("slider-preview-cues");
        let path = fixture.path("Slider.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let header = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
        for (name, amplitude) in [
            ("soft-sliderslide.wav", 4096i16),
            ("soft-slidertick.wav", 4096),
            ("drum-sliderslide.wav", 8192),
            ("soft-sliderwhistle.wav", 16384),
            ("normal-sliderwhistle.wav", 4096),
            ("drum-sliderwhistle.wav", 20480),
            ("drum-slidertick.wav", 24576),
        ] {
            let mut wave = header.to_vec();
            wave.extend(amplitude.to_le_bytes());
            fs::write(fixture.path(name), wave).unwrap();
        }
        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "slider fixture did not open");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        app.command("selectAll");
        app.edit_slider_body(0, Some(SampleSet::Drum), None, true, 80).unwrap();

        let doc = app.document().unwrap();
        let end = doc.composer.hitsounds().bodies()[0].end().ms();
        let cues = app.scheduled_sounds(doc);
        for amplitude in [0.25, 0.5] {
            assert!(
                cues.iter().any(|cue| cue.at_ms == 1000.0 && cue.end_ms == Some(end) && cue.gain == 0.8 && cue.clip.samples == [amplitude]),
                "missing {amplitude} loop"
            );
        }
        assert!(cues.iter().any(|cue| cue.at_ms > 1000.0 && cue.end_ms.is_none() && cue.clip.samples == [0.75]), "missing changed tick");

        for (choice, amplitude) in [(Some(SampleSet::Normal), 0.125), (None, 0.625)] {
            app.edit_slider_body(0, None, Some(choice), true, 80).unwrap();
            let doc = app.document().unwrap();
            assert_eq!(doc.composer.hitsounds().bodies()[0].whistle_set(), choice);
            assert!(
                app.scheduled_sounds(doc)
                    .iter()
                    .any(|cue| cue.at_ms == 1000.0 && cue.end_ms == Some(end) && cue.gain == 0.8 && cue.clip.samples == [amplitude])
            );
        }
        app.command("undo");
        let choice = app.document().unwrap().composer.hitsounds().bodies()[0].whistle_set();
        assert_eq!(choice, Some(SampleSet::Normal));
    }

    #[test]
    fn slider_body_info_direct_edit_bounds_check_and_uncached_audition() {
        let fixture = Scratch::new("slider-body-direct-edit");
        let path = fixture.path("Slider.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let header = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
        let mut wave = header.to_vec();
        wave.extend(8192i16.to_le_bytes());
        fs::write(fixture.path("soft-sliderwhistle.wav"), &wave).unwrap();

        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);

        assert_eq!(app.slider_body_for_object(0), Some(0));
        assert_eq!(app.slider_body_for_object(99), None);
        let info = app.slider_body_info(0).expect("slider body 0");
        assert_eq!(info.object, 0);
        assert_eq!(info.volume, 60);
        assert!(!info.whistle);
        assert!(!info.tick_times_ms.is_empty());

        // Bounds check returns Err instead of panicking.
        assert!(app.edit_slider_body_at(99, None, None, false, 60).is_err());

        // Direct edit without selection succeeds.
        app.edit_slider_body_at(0, Some(SampleSet::Drum), Some(Some(SampleSet::Soft)), true, 75).unwrap();
        let after = app.slider_body_info(0).unwrap();
        assert_eq!(after.set, Some(SampleSet::Drum));
        assert!(after.whistle);
        assert_eq!(after.whistle_set, Some(SampleSet::Soft));
        assert_eq!(after.volume, 75);

        // Audition decodes an uncached whistle clip cleanly without error.
        app.audition_slider_body(0, SliderBodyPreview::Whistle).unwrap();
        assert!(app.audition_slider_body(99, SliderBodyPreview::Slide).is_err());
    }

    #[test]
    fn slider_lane_toggles_and_custom_tick_greenline_override_round_trip() {
        let fixture = Scratch::new("slider-lanes-and-tick-override");
        let path = fixture.path("SliderLanesUnit.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);

        // Toggle slide lane: Soft -> Drum (cycling since already Soft), Undo restores Soft.
        assert_eq!(app.toggle_slider_slide_lane(0, SampleSet::Soft).unwrap(), SampleSet::Drum);
        assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Drum));
        app.command("undo");
        assert_eq!(app.slider_body_info(0).unwrap().set, Some(SampleSet::Soft));

        // Toggle whistle lane ON then OFF.
        assert!(app.toggle_slider_whistle_lane(0, SampleSet::Normal).unwrap());
        assert!(app.slider_body_info(0).unwrap().whistle);
        assert_eq!(app.slider_body_info(0).unwrap().whistle_set, Some(SampleSet::Normal));
        assert!(!app.toggle_slider_whistle_lane(0, SampleSet::Normal).unwrap());
        assert!(!app.slider_body_info(0).unwrap().whistle);

        // Custom +5 ms green-line tick override marks beatmap dirty and supports Undo/Redo.
        let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
        assert_eq!(app.slider_tick_override_at(tick_ms), None);
        app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
        assert!(app.has_dirty_beatmap(), "custom tick override must mark beatmap dirty");
        assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)));
        app.command("undo");
        assert_eq!(app.slider_tick_override_at(tick_ms), None, "Undo must revert custom tick override");
        app.command("redo");
        assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "Redo must restore custom tick override");
        app.set_slider_tick_override(0, tick_ms, None).unwrap();
        assert_eq!(app.slider_tick_override_at(tick_ms), None);

        // A History panel jump undoes and redoes the override like Undo and Redo do.
        app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
        let at = app.document().unwrap().composer.history.position();
        app.go_to_history(at - 1);
        assert_eq!(app.slider_tick_override_at(tick_ms), None, "History jump back must revert the tick override");
        app.go_to_history(at);
        assert_eq!(app.slider_tick_override_at(tick_ms), Some((SampleSet::Drum, 2)), "History jump forward must restore it");

        // An undone override whose redo branch is replaced by another edit never comes back.
        app.command("undo");
        assert_eq!(app.slider_tick_override_at(tick_ms), None);
        app.toggle_slider_slide_lane(0, SampleSet::Normal).unwrap();
        app.command("undo");
        app.command("redo");
        assert_eq!(app.slider_tick_override_at(tick_ms), None, "an unrelated redo must not put the dropped override back");
    }

    #[test]
    fn clearing_a_saved_tick_override_removes_its_green_lines_from_the_osu() {
        let fixture = Scratch::new("slider-tick-override-after-save");
        let path = fixture.path("SliderTickSaved.osu");
        let map = concat!(
            "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
            "[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n",
            "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n",
        );
        fs::write(&path, map).unwrap();
        let mut app = Application::headless();
        app.preferences.default_samples = fixture.path("defaults");
        app.request_open(path.clone());
        let wait = |app: &mut Application| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while app.busy {
                app.poll();
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let save = |app: &mut Application| {
            app.save();
            wait(app);
            if app.save_review_pending() {
                app.answer_save_review(true);
                wait(app);
            }
            assert!(app.error.is_none() && !app.is_dirty(), "{:?}", app.error);
        };
        let custom_lines = |path: &std::path::Path| {
            let text = fs::read_to_string(path).unwrap();
            let timing = text.split("[TimingPoints]").nth(1).unwrap().split("\n\n").next().unwrap().to_owned();
            timing.lines().filter(|l| l.split(',').nth(4).and_then(|i| i.trim().parse::<i32>().ok()).is_some_and(|i| i >= 2)).count()
        };
        wait(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);

        let tick_ms = app.slider_body_info(0).unwrap().tick_times_ms[0];
        app.set_slider_tick_override(0, tick_ms, Some((SampleSet::Drum, 2))).unwrap();
        save(&mut app);
        assert_eq!(custom_lines(&path), 1, "the saved .osu holds the override line");

        app.set_slider_tick_override(0, tick_ms, None).unwrap();
        assert_eq!(app.slider_tick_override_at(tick_ms), None, "clearing after Save removes the override");
        save(&mut app);
        assert_eq!(custom_lines(&path), 0, "the next Save leaves no override line in the .osu");
    }
}
