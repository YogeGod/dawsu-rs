//! A rule is edited independently of the one-hit file allocator. Only the worker
//! reads source bytes or walks moments. Dropping the receiver cancels publication.
use super::{Application, Arc, AudioClip, SampleIdentity, WaveformSummary, build_waveform_summary, files, listen, mpsc};
use dawsu_hitsounding::{
    choke::{self, Rule, Rules},
    rules::lane_name,
};
use std::collections::{BTreeMap, BTreeSet};

pub struct Example {
    pub at: f64,
    pub cut: Option<choke::Cut>,
    pub frames: usize,
    lane: SampleIdentity,
    volume: i32,
}

pub struct CutoffDraft {
    stamp: (u64, u64, u64),
    pub source: String,
    pub targets: Vec<(String, bool)>,
    pub lanes: Vec<(SampleIdentity, String)>,
    pub triggers: BTreeSet<SampleIdentity>,
    pub saved: bool,
    named: bool,
    pub problem: Option<String>,
    pub wave: WaveformSummary,
    pub examples: Vec<Example>,
    pub affected: usize,
    pub current: usize,
    digest: Option<String>,
    bindings: Vec<SampleIdentity>,
    clip: Option<Arc<AudioClip>>,
    rx: Option<mpsc::Receiver<Result<Reply, String>>>,
}

enum Reply {
    Preview(String, WaveformSummary, Vec<Example>),
    Audition(Arc<AudioClip>),
    Apply,
}

impl CutoffDraft {
    pub fn loading(&self) -> bool {
        self.rx.is_some()
    }
    fn start(&mut self, work: impl FnOnce() -> Result<Reply, String> + Send + 'static) -> Result<(), String> {
        if self.loading() {
            return Err("Wait for the cutoff preview.".into());
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("cutoff-rule".into())
            .spawn(move || {
                let _ = tx.send(work());
            })
            .map_err(|e| e.to_string())?;
        self.rx = Some(rx);
        Ok(())
    }
    fn rule(&self) -> Rule {
        Rule { digest: self.digest.clone().unwrap_or_default(), triggers: self.triggers.clone() }
    }
}

impl Application {
    pub fn cutoff_draft(&self) -> Option<&CutoffDraft> {
        self.editor_view.cutoff.as_ref()
    }
    /// Capture the current drum and custom row titles once, preserving exact lane IDs.
    pub fn label_cutoff_lanes(&mut self, label: impl FnOnce(&mut [(SampleIdentity, String)])) {
        if let Some(d) = self.editor_view.cutoff.as_mut()
            && !d.named
        {
            label(&mut d.lanes);
            d.named = true;
            self.bump_view_revision();
        }
    }

    pub fn cancel_cutoff_rules(&mut self) {
        self.editor_view.cutoff = None;
        self.bump_view_revision();
    }

    fn cutoff_stamp(&self) -> Result<(u64, u64, u64), String> {
        let doc = self.document().ok_or("Open a difficulty first.")?;
        if self.is_playing()
            || self.tap_recording_armed()
            || self.midi_recorder_armed()
            || self.is_busy()
            || self.save_review_pending()
            || self.is_stroke_open()
            || doc.composer.history.is_transaction_open()
        {
            return Err("Stop playback and finish the current edit first.".into());
        }
        Ok((self.document_generation(), doc.composer.history.version(), doc.pending.revision()))
    }

    fn checked_cutoff(&self) -> Result<&CutoffDraft, String> {
        let d = self.cutoff_draft().ok_or("Open Cutoff rules first.")?;
        if d.stamp != self.cutoff_stamp()? {
            return Err("The difficulty changed. Reopen Cutoff rules.".into());
        }
        Ok(d)
    }

    fn cutoff_clip(&self, d: &CutoffDraft) -> Result<Arc<AudioClip>, String> {
        let played = SampleIdentity::File(d.source.clone());
        let lane = d.bindings.first().ok_or("This sample is no longer assigned. Remove its rule or restore the original.")?;
        let clip = self.lane_clip(lane).ok_or("Original sample unavailable. Restore it or remove the rule.")?;
        if d.clip.as_ref().is_some_and(|old| !Arc::ptr_eq(old, &clip)) {
            return Err("The sample changed. Reopen Cutoff rules.".into());
        }
        for id in &d.bindings {
            if self.drum_vst().is_some_and(|v| v.routed_note_for(id).is_some() || v.routed_note_for(&played).is_some())
                || self.part_strike(id).is_some()
                || crate::sound_groups::is_slider_identity(id)
            {
                return Err("Render live instruments and velocity layers to one-shot samples first.".into());
            }
            if self.plugins.mixer_fx.session().strips.contains_key(&super::lane_strip(&played)) {
                return Err("Bounce the sample\u{2019}s lane effects before adding a cutoff rule.".into());
            }
            if self.listen_clip_for_lane(id).is_none_or(|current| !Arc::ptr_eq(current, &clip)) {
                return Err("Turn off sample substitution before editing this rule.".into());
            }
        }
        Ok(clip)
    }

    pub fn open_cutoff_rules(&mut self, target: Option<String>) -> Result<(), String> {
        let stamp = self.cutoff_stamp()?;
        let doc = self.document().unwrap();
        let c = &doc.composer;
        let hits = c.hitsounds();
        let saved = hits.choke_rules();
        let mut targets: BTreeMap<_, _> = saved.keys().map(|name| (name.clone(), true)).collect();
        let mut lanes = BTreeMap::new();
        let selected = c.selected.items();
        let preferred = selected.iter().next().filter(|_| selected.len() == 1).map(|key| &key.lane);
        let active = c.lanes.get(self.active_lane());
        let mut active_source = None;
        let mut chosen = None;
        // On reopen, restore_hidden_lanes already protects occupied slots. Keep
        // authored uses of a render without walking the song again on the UI thread.
        let hidden_output = |id| hits.is_lane_hidden(id) && doc.is_rendered_lane(id);
        for lane in hits.lanes() {
            let id = &lane.identity;
            if crate::sound_groups::is_slider_identity(id) || hidden_output(id) {
                continue;
            }
            let mut label = lane_name(id);
            if let SampleIdentity::File(name) = lane.plays_as() {
                if Some(id) == preferred {
                    chosen = Some(name.clone());
                }
                if Some(id) == active {
                    active_source = Some(name.clone());
                }
                if !matches!(id, SampleIdentity::File(_)) {
                    label = format!("{label} \u{b7} {name}");
                }
                targets.entry(name).or_insert(false);
            }
            lanes.insert(id.clone(), label);
        }
        let source = target
            .or(chosen)
            // Undo can clear the selection and leave an unrelated lane active.
            .or_else(|| active_source.as_ref().filter(|name| saved.contains_key(*name)).cloned())
            .or_else(|| saved.keys().next().cloned())
            .or(active_source)
            .or_else(|| targets.keys().next().cloned())
            .filter(|name| targets.contains_key(name))
            .ok_or("Assign a mapset sample to a lane first.")?;
        let rule = saved.get(&source);
        let triggers = rule.map(|r| r.triggers.clone()).unwrap_or_default();
        for id in &triggers {
            lanes.entry(id.clone()).or_insert_with(|| format!("{} \u{b7} missing", lane_name(id)));
        }
        let mut lanes: Vec<_> = lanes.into_iter().collect();
        lanes.sort_by_key(|(id, _)| (!triggers.contains(id), !matches!(id, SampleIdentity::File(_))));
        let played = SampleIdentity::File(source.clone());
        let mut draft = CutoffDraft {
            stamp,
            bindings: hits.lanes().iter().filter(|l| !hidden_output(&l.identity) && l.plays_as() == played).map(|l| l.identity.clone()).collect(),
            targets: targets.into_iter().collect(),
            source,
            lanes,
            triggers,
            saved: rule.is_some(),
            named: false,
            digest: rule.map(|r| r.digest.clone()),
            clip: None,
            rx: None,
            problem: None,
            wave: Default::default(),
            examples: vec![],
            affected: 0,
            current: 0,
        };
        match self.cutoff_clip(&draft) {
            Ok(clip) => {
                draft.clip = Some(clip);
                self.preview_cutoff(&mut draft)?;
            }
            Err(e) => draft.problem = Some(e),
        }
        self.editor_view.hit_tail = None;
        self.editor_view.cutoff = Some(draft);
        self.bump_view_revision();
        Ok(())
    }

    fn preview_cutoff(&self, d: &mut CutoffDraft) -> Result<(), String> {
        let doc = self.document().unwrap();
        let hits = doc.composer.hitsounds().clone();
        let pending = doc.pending.clone();
        let path = doc.path.clone();
        let clip = self.cutoff_clip(d)?;
        let source = d.source.clone();
        let bindings = d.bindings.clone();
        let expected = d.digest.clone();
        let rules = Rules::from([(source.clone(), d.rule())]);
        d.start(move || {
            let root = path.parent().ok_or("Missing mapset folder.")?;
            let digest = files::source(root, &pending, &source, &clip, &bindings[0])?;
            if expected.is_some_and(|old| old != digest) {
                return Err("The source changed. Restore it or remove the old rule.".into());
            }
            let wave = build_waveform_summary(&clip, 0., 1., 640);
            let mut index = choke::index_for(&hits, &rules);
            let mut examples = Vec::new();
            for (i, m) in hits.moments().iter().enumerate() {
                for lane in m.hits().filter(|id| bindings.contains(id)) {
                    let cut = index.remove(&(i, lane.clone())).filter(|c| dawsu_audio::choke::frames(c.after_ms, clip.sample_rate) < wave.frames);
                    let frames = cut.as_ref().map_or(wave.frames, |c| dawsu_audio::choke::frames(c.after_ms, clip.sample_rate).min(wave.frames));
                    examples.push(Example { at: m.time().ms(), lane: lane.clone(), volume: m.hit_volume(lane), frames, cut });
                }
            }
            examples.sort_by(|a, b| a.at.total_cmp(&b.at));
            Ok(Reply::Preview(digest, wave, examples))
        })
    }

    pub fn toggle_cutoff_lane(&mut self, lane: SampleIdentity) -> Result<(), String> {
        let d = self.checked_cutoff()?;
        if d.loading() || d.problem.is_some() || !d.lanes.iter().any(|(id, _)| *id == lane) {
            return Err("Choose an available trigger lane.".into());
        }
        let mut d = self.editor_view.cutoff.take().unwrap();
        if !d.triggers.remove(&lane) {
            d.triggers.insert(lane);
        }
        let result = self.preview_cutoff(&mut d);
        if let Err(e) = &result {
            d.problem = Some(e.clone());
        }
        self.editor_view.cutoff = Some(d);
        self.bump_view_revision();
        result
    }

    pub fn select_cutoff_example(&mut self, index: usize) {
        if let Some(d) = self.editor_view.cutoff.as_mut()
            && !d.loading()
            && index < d.examples.len()
        {
            d.current = index;
            self.bump_view_revision();
        }
    }

    pub fn run_cutoff_rule(&mut self, apply: bool) -> Result<(), String> {
        let d = self.checked_cutoff()?;
        if d.problem.is_some() || d.loading() || (apply && d.triggers.is_empty()) {
            return Err("Check at least one trigger lane and wait for the preview.".into());
        }
        let clip = self.cutoff_clip(d)?;
        let doc = self.document().unwrap();
        let path = doc.path.clone();
        let pending = doc.pending.clone();
        let source = d.source.clone();
        let digest = d.digest.clone().ok_or("Wait for the source check.")?;
        let bindings = d.bindings.clone();
        let after = d.examples.get(d.current).and_then(|e| e.cut.as_ref()).map(|cut| cut.after_ms);
        self.editor_view.cutoff.as_mut().unwrap().start(move || {
            let audition = if !apply && let Some(ms) = after { Arc::new(dawsu_sample_editor::hit_tail::cut_for_trigger(&clip, ms)?) } else { clip.clone() };
            let root = path.parent().ok_or("Missing mapset folder.")?;
            for lane in &bindings {
                if files::source(root, &pending, &source, &clip, lane)? != digest {
                    return Err("The original changed. Reload the map.".into());
                }
            }
            Ok(if apply { Reply::Apply } else { Reply::Audition(audition) })
        })?;
        self.bump_view_revision();
        Ok(())
    }

    pub fn remove_cutoff_rule(&mut self) -> Result<(), String> {
        let d = self.checked_cutoff()?;
        if d.loading() || !d.saved {
            return Err("Choose a saved rule first.".into());
        }
        self.commit_cutoff(None);
        Ok(())
    }

    fn commit_cutoff(&mut self, rule: Option<Rule>) {
        let d = self.editor_view.cutoff.take().unwrap();
        let c = &mut self.doc_session.document.as_mut().unwrap().composer;
        let mut rules = c.hitsounds().choke_rules().clone();
        if let Some(rule) = rule {
            rules.insert(d.source.clone(), rule);
        } else {
            rules.remove(&d.source);
        }
        if c.set_choke_rules(rules) {
            self.shell.status = format!("Cutoff rules updated \u{b7} {}", d.source);
            self.sync_audio();
            self.refresh_recovery_edit();
        }
        self.bump_view_revision();
    }

    pub fn poll_cutoff_rules(&mut self) -> Result<(), String> {
        if self.cutoff_draft().is_none() {
            return Ok(());
        }
        if let Err(e) = self.checked_cutoff() {
            self.cancel_cutoff_rules();
            return Err(e);
        }
        let d = self.editor_view.cutoff.as_mut().unwrap();
        let Some(rx) = &d.rx else { return Ok(()) };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => Err("Cutoff preview stopped.".into()),
        };
        d.rx = None;
        match reply {
            Err(e) => d.problem = Some(e),
            Ok(Reply::Preview(digest, wave, examples)) => {
                d.digest = Some(digest);
                d.wave = wave;
                d.affected = examples.iter().filter(|e| e.cut.is_some()).count();
                d.current = examples.iter().position(|e| e.cut.is_some()).unwrap_or(0);
                d.examples = examples;
            }
            Ok(Reply::Apply | Reply::Audition(_)) => {
                let d = self.cutoff_draft().unwrap();
                if let Err(e) = self.cutoff_clip(d) {
                    self.cancel_cutoff_rules();
                    return Err(e);
                }
                if let Ok(Reply::Audition(clip)) = reply {
                    if let Some(audio) = &self.playback.audio {
                        let gain = d.examples.get(d.current).map_or(1., |e| listen::gain(&e.lane, e.volume) as f32);
                        audio.audition(clip, gain * self.lane_gain(&SampleIdentity::File(d.source.clone())));
                    }
                } else {
                    self.commit_cutoff(Some(d.rule()));
                }
            }
        }
        self.bump_view_revision();
        Ok(())
    }
}
