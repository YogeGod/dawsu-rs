use crate::project_file::moved::Notice;
use crate::{Application, ManiaImportReport, MidiImportOptions, MidiImportOutcome, keysound_session, midi_import, midi_record, vst3};
use dawsu_foundation::{SampleIdentity, SongTime};
use std::path::{Path, PathBuf};

/// `12 notes` for a take in the keysound track, `12 hits` for one on the lanes.
fn recorded_count(count: usize, keysounds: bool) -> String {
    format!("{count} {}{}", if keysounds { "note" } else { "hit" }, if count == 1 { "" } else { "s" })
}

impl Application {
    /// Imports selected MIDI tracks into the active document as one undo step.
    pub fn apply_midi_import(
        &mut self,
        options: &MidiImportOptions,
        drum_map: Option<&dawsu_hitsounding::drums::DrumMap>,
    ) -> Result<MidiImportOutcome, String> {
        if self.jobs.busy {
            return Err("Wait for the current job to finish before importing MIDI.".into());
        }
        let document = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        let outcome = midi_import::apply_midi_import(&mut document.composer, options, drum_map)?;
        self.refresh_recovery_edit();
        self.shell.status = format!("Imported {} MIDI hits ({} skipped).", outcome.added, outcome.skipped);
        self.bump_view_revision();
        Ok(outcome)
    }

    /// Imports hitsounds from an osu!mania (Mode 3) `.osu` difficulty onto the open document's
    /// timeline as one single Undo step.
    pub fn import_mania_hitsound_diff(&mut self, path: &Path) -> Result<ManiaImportReport, String> {
        if self.jobs.busy {
            return Err("Wait for the current job to finish before importing mania hitsounds.".into());
        }
        if self.doc_session.document.is_none() {
            return Err("Open a difficulty first.".into());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Could not read mania hitsound file: {e}"))?;
        let hits = dawsu_hitsounding::mania_import::parse_mania_hitsounds_bytes(&bytes)?;
        if hits.is_empty() {
            self.shell.status = "No hitsounds found in that mania difficulty.".into();
            self.bump_view_revision();
            return Ok(ManiaImportReport { hits_imported: 0, lanes_touched: 0, lanes_added: 0, matched_moments: 0, created_moments: 0 });
        }

        const MATCH_TOLERANCE_MS: f64 = 5.0;
        let document = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        let existing_lanes: std::collections::BTreeSet<SampleIdentity> = document.composer.hitsounds().lanes().iter().map(|l| l.identity.clone()).collect();
        let mut touched_lanes: std::collections::BTreeSet<SampleIdentity> = std::collections::BTreeSet::new();
        let mut matched_moments = 0usize;
        let mut created_moments = 0usize;
        let hits_imported = hits.len();

        document.composer.apply("Import mania hitsounds", |h| {
            for hit in &hits {
                touched_lanes.insert(hit.lane.clone());
                let existing_moment = h
                    .moments()
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| (m.time().ms() - hit.time_ms).abs() <= MATCH_TOLERANCE_MS)
                    .min_by(|(_, a), (_, b)| {
                        let da = (a.time().ms() - hit.time_ms).abs();
                        let db = (b.time().ms() - hit.time_ms).abs();
                        da.total_cmp(&db).then_with(|| {
                            let a_loose = matches!(a.place(), dawsu_hitsounding::Place::NoObject);
                            let b_loose = matches!(b.place(), dawsu_hitsounding::Place::NoObject);
                            a_loose.cmp(&b_loose)
                        })
                    })
                    .map(|(i, _)| dawsu_hitsounding::MomentId(i));

                let moment = match existing_moment {
                    Some(id) => {
                        matched_moments += 1;
                        id
                    }
                    None => {
                        created_moments += 1;
                        h.add_moment(SongTime::from_ms(hit.time_ms), hit.volume)
                    }
                };

                if h.moment(moment).has_hit(&hit.lane) {
                    h.set_hit_volume(moment, &hit.lane, hit.volume);
                } else {
                    h.add_hit_with_volume(moment, hit.lane.clone(), hit.volume);
                }
            }
        });

        let mut lanes_added = 0usize;
        for lane in &touched_lanes {
            if !existing_lanes.contains(lane) {
                lanes_added += 1;
            }
            if !document.composer.lanes.contains(lane) {
                document.composer.lanes.push(lane.clone());
            }
        }

        let lanes_touched = touched_lanes.len();
        self.sync_audio();
        self.refresh_recovery_edit();
        self.shell.status = format!(
            "Imported {} {} from {} {} (Mania hitsound diff).",
            hits_imported,
            if hits_imported == 1 { "hit" } else { "hits" },
            lanes_touched,
            if lanes_touched == 1 { "lane" } else { "lanes" },
        );
        self.bump_view_revision();
        Ok(ManiaImportReport { hits_imported, lanes_touched, lanes_added, matched_moments, created_moments })
    }

    /// Exports the active document's hitsounds (and any keysound tracks) to a Standard MIDI File.
    pub fn export_midi(&self, path: &Path) -> Result<usize, String> {
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let bpm = document.composer.tempo.sections().first().map(|s| 60_000.0 / s.beat_length_ms).unwrap_or(120.0);
        let ks = (!self.keysound.keysounds.document.tracks.is_empty()).then_some(&self.keysound.keysounds);
        midi_import::export_midi_file(path, &document.composer, bpm, ks)
    }

    /// Places a take in the view it was played in: in Keysounds in the track, else on the lanes.
    fn commit_captured_midi_and_taps(
        &mut self,
        notes: Vec<midi_record::RecordedMidiNote>,
        taps: Vec<midi_record::RecordedTap>,
        drum_map: Option<&dawsu_hitsounding::drums::DrumMap>,
        snap_divisor: Option<u32>,
        retrospective: bool,
        mut lanes: Vec<Option<dawsu_foundation::SampleIdentity>>,
    ) -> Result<midi_record::RetrospectiveCaptureStatus, String> {
        if self.keysound.keysounds_playback {
            // Taps are for lanes, so they wait until the lanes show again.
            if retrospective {
                taps.into_iter().for_each(|tap| self.keysound.midi_recorder.retrospective.push_tap(tap));
            } else {
                self.keysound.tap_recorded_hits.extend(taps);
            }
            return Ok(midi_record::RetrospectiveCaptureStatus { committed_hits: 0, committed_keysounds: self.record_into_track(&notes) });
        }
        let routes = self
            .editor_view
            .drum_inputs
            .as_ref()
            .filter(|(generation, _)| drum_map.is_none() && self.editor_view.drum_row_groups.is_some() && *generation == self.document_generation())
            .map(|(_, routes)| routes);
        let explicit = drum_map.and_then(|map| self.document().map(|doc| midi_record::routing::Routes::new(&doc.composer, Some(map))));
        let routes = routes.or(explicit.as_ref());
        let selected = Some(self.editor_view.active_lane);
        // A take can contain several ambiguous pitches. Keep each choice even
        // when a later pitch still needs a different row before we can commit.
        if let (Some(routes), Some(doc)) = (routes, self.document()) {
            let active = doc.composer.lanes.get(self.editor_view.active_lane);
            lanes.resize(notes.len(), None);
            for (note, lane) in notes.iter().zip(&mut lanes) {
                if lane.is_none() && routes.has_input(note.pitch) {
                    *lane = routes.resolve(note, active).ok().flatten().map(|(lane, _)| lane);
                }
            }
        }
        let mut committed_hits = 0usize;
        if retrospective {
            if (!notes.is_empty() || !taps.is_empty())
                && let Some(doc) = self.doc_session.document.as_mut()
            {
                let result = match routes {
                    Some(routes) => midi_record::record_retrospective_routed(&notes, &taps, &mut doc.composer, routes, snap_divisor, selected, &lanes),
                    None => midi_record::record_retrospective(&notes, &taps, &mut doc.composer, drum_map, snap_divisor, selected),
                };
                committed_hits = match result {
                    Ok(count) => count,
                    Err(error) => {
                        // Routing is checked before any hits are committed. Allow a retry
                        // after the mapper selects the intended row for a shared note.
                        let ring = &mut self.keysound.midi_recorder.retrospective;
                        for note in notes {
                            ring.push_midi_note_on(note);
                        }
                        ring.lanes.extend(lanes);
                        for tap in taps {
                            ring.push_tap(tap);
                        }
                        return Err(error);
                    }
                };
            }
        } else {
            if !notes.is_empty()
                && let Some(doc) = self.doc_session.document.as_mut()
            {
                let result = match routes {
                    Some(routes) => midi_record::record_notes_routed(&notes, &mut doc.composer, routes, snap_divisor, selected, &lanes),
                    None => midi_record::record_notes(&notes, &mut doc.composer, drum_map, snap_divisor, selected),
                };
                match result {
                    Ok(count) => committed_hits += count,
                    Err(error) => {
                        self.keysound.midi_recorder.retry(notes);
                        self.keysound.midi_recorder.lanes = lanes;
                        self.keysound.tap_recorded_hits = taps;
                        self.keysound.tap_recording_armed = true;
                        self.bump_view_revision();
                        return Err(error);
                    }
                }
            }
            if !taps.is_empty()
                && let Some(doc) = self.doc_session.document.as_mut()
            {
                match midi_record::record_taps(&taps, &mut doc.composer, routes) {
                    Ok(count) => committed_hits += count,
                    Err(error) => {
                        self.keysound.tap_recorded_hits = taps;
                        self.keysound.tap_recording_armed = true;
                        self.bump_view_revision();
                        return Err(error);
                    }
                }
            }
        }

        if committed_hits > 0 {
            self.refresh_recovery_edit();
            self.sync_audio();
        }

        Ok(midi_record::RetrospectiveCaptureStatus { committed_hits, committed_keysounds: 0 })
    }

    /// Adds recorded notes to the active keysound track, or to a new one, in one Undo step.
    fn record_into_track(&mut self, notes: &[midi_record::RecordedMidiNote]) -> usize {
        if notes.is_empty() {
            return 0;
        }
        let before = self.keysound.keysounds.document.clone();
        let active = self.keysound.keysound_history.active_track_id.filter(|id| before.tracks.iter().any(|t| t.id == *id));
        let track = active.or_else(|| before.tracks.first().map(|t| t.id)).unwrap_or_else(|| self.keysounds_add_track("Keysound Track", None));
        let added = midi_record::commit_to_keysounds(notes, &mut self.keysound.keysounds, track, 200.0);
        if added == 0 {
            self.keysound.keysounds.document = before;
            return 0;
        }
        self.keysound.keysound_history.record(before);
        self.keysound.keysound_history.active_track_id = Some(track);
        crate::keysound_ops::on_document_changed(self, false);
        self.bump_view_revision();
        added
    }

    /// The view is about to change while recording: what was played so far lands in the view it was
    /// played in. Recording goes on.
    pub(crate) fn commit_take_so_far(&mut self) {
        if !self.tap_recording_armed() {
            return;
        }
        let for_track = self.keysound.keysounds_playback;
        let (notes, lanes) = self.keysound.midi_recorder.take_so_far(for_track);
        let taps = if for_track { Vec::new() } else { std::mem::take(&mut self.keysound.tap_recorded_hits) };
        self.place_take(notes, taps, lanes, " Still recording.");
    }

    /// Taps whose recording ended in Keysounds go to their lanes once these show again.
    pub(crate) fn place_waiting_taps(&mut self) {
        if !self.tap_recording_armed() {
            let taps = std::mem::take(&mut self.keysound.tap_recorded_hits);
            self.place_take(Vec::new(), taps, Vec::new(), "");
        }
    }

    /// The open difficulty is about to go: what was played for it lands in it first, on the lanes also
    /// while Keysounds shows. Recording goes on. A note that still needs a drum row stays
    /// ([`Self::take_waits`]), and the error says so.
    pub(crate) fn place_take_before_leaving(&mut self) {
        self.commit_take_so_far();
        if self.keysound.keysounds_playback && self.take_waits() {
            self.keysound.keysounds_playback = false;
            self.commit_take_so_far();
            self.place_waiting_taps();
            self.keysound.keysounds_playback = true;
            self.sync_audio();
        }
    }

    /// Something that was recorded is not in the difficulty yet.
    pub(crate) fn take_waits(&self) -> bool {
        self.keysound.midi_recorder.has_notes() || !self.keysound.tap_recorded_hits.is_empty()
    }

    /// Forgets what was played and is not in the difficulty. Recording goes on.
    pub(crate) fn drop_take(&mut self) {
        self.keysound.midi_recorder.take_so_far(false);
        self.keysound.midi_recorder.retrospective.clear();
        self.keysound.tap_recorded_hits.clear();
    }

    fn place_take(&mut self, notes: Vec<midi_record::RecordedMidiNote>, taps: Vec<midi_record::RecordedTap>, lanes: Vec<Option<SampleIdentity>>, after: &str) {
        if notes.is_empty() && taps.is_empty() {
            return;
        }
        let divisor = self.document().map(|d| d.composer.spacing.divisions());
        match self.commit_captured_midi_and_taps(notes, taps, None, divisor, false, lanes) {
            Ok(summary) => {
                let count = summary.committed_hits.max(summary.committed_keysounds);
                self.tell_recorded(if count > 0 {
                    format!("Recorded {}.{after}", recorded_count(count, self.keysound.keysounds_playback))
                } else {
                    format!("No notes were recorded.{after}")
                });
            }
            Err(error) => {
                self.keysound.midi_recorder.wait_for_lanes();
                self.shell.error = Some(error);
            }
        }
        self.bump_view_revision();
    }

    /// Nobody pressed a button that answers, and the status line can show hints instead.
    fn tell_recorded(&mut self, text: String) {
        let title = if text.starts_with("Recorded") { "Recorded" } else { midi_record::NOTHING_RECORDED };
        self.shell.notices.push(Notice { title: title.into(), body: text.clone(), stays: false });
        self.shell.status = text;
    }

    pub(super) fn monitor_live_midi_event(&mut self, ev: &dawsu_audio_instruments::MidiInputEvent) {
        if self.keysound.keysounds_playback {
            match *ev {
                dawsu_audio_instruments::MidiInputEvent::NoteOn { pitch, velocity, .. } if velocity > 0 => {
                    self.live_keysound_note_on(None, pitch, velocity);
                }
                dawsu_audio_instruments::MidiInputEvent::NoteOn { pitch, .. } | dawsu_audio_instruments::MidiInputEvent::NoteOff { pitch, .. } => {
                    self.live_keysound_note_off(None, pitch);
                }
                _ => {}
            }
            return;
        }
        if let dawsu_audio_instruments::MidiInputEvent::NoteOn { channel, pitch, velocity } = *ev
            && velocity > 0
        {
            self.monitor_live_midi_note(channel, pitch, velocity);
        }
    }

    fn monitor_live_midi_note(&self, channel: u8, pitch: u8, velocity: u8) {
        if let Some((generation, routes)) = &self.editor_view.drum_inputs
            && *generation == self.document_generation()
            && self.editor_view.drum_row_groups.is_some()
            && let Some(doc) = self.document()
            && routes.has_input(pitch)
        {
            let input = midi_record::RecordedMidiNote { time_ms: 0., pitch, velocity, channel, duration_ms: None };
            let selected = doc.composer.lanes.get(self.editor_view.active_lane);
            let Ok(Some((lane, _))) = routes.resolve(&input, selected) else { return };
            if self.is_muted(&lane) || (!self.playback.solo.is_empty() && !self.is_solo(&lane)) {
                return;
            }
            if let Some(vst) = &self.plugins.drum_vst
                && let Some(note) = vst.routed_note_for(&lane)
            {
                vst.preview(note, velocity);
            } else {
                self.audition_lane(&lane, f32::from(velocity) / 127.);
            }
            return;
        }
        if let Some(vst) = &self.plugins.drum_vst
            && vst.is_enabled()
        {
            vst.preview(pitch, velocity);
            return;
        }
        let Some(doc) = &self.doc_session.document else {
            return;
        };
        let map = midi_record::build_pitch_to_lane_map(&doc.composer, None);
        if let Some(lane) = map.get(&pitch) {
            self.audition_lane(lane, (f32::from(velocity) / 127.0).clamp(0.05, 1.0));
        }
    }

    /// Selects a persistent hardware MIDI input port without arming recording.
    pub fn select_midi_input_port(&mut self, port_index: Option<usize>) -> Result<Option<String>, String> {
        let name = self.keysound.midi_recorder.select_port(port_index)?;
        self.bump_view_revision();
        Ok(name)
    }

    /// Captures buffered unarmed MIDI notes and keyboard taps in one Undo step: on the lanes, or in
    /// the keysound track while Keysounds shows.
    pub fn capture_retrospective(
        &mut self,
        drum_map: Option<&dawsu_hitsounding::drums::DrumMap>,
        snap_divisor: Option<u32>,
    ) -> Result<midi_record::RetrospectiveCaptureStatus, String> {
        if self.doc_session.document.is_none() {
            return Err("Open a difficulty first.".into());
        }
        if self.jobs.busy {
            return Err("Wait for the current job before capturing retrospective taps.".into());
        }
        let lanes = std::mem::take(&mut self.keysound.midi_recorder.retrospective.lanes);
        let (notes, taps) = self.keysound.midi_recorder.take_retrospective();
        if notes.is_empty() && taps.is_empty() {
            self.shell.status = "Nothing recent in retrospective buffer.".into();
            self.bump_view_revision();
            return Ok(midi_record::RetrospectiveCaptureStatus { committed_hits: 0, committed_keysounds: 0 });
        }
        let summary = self.commit_captured_midi_and_taps(notes, taps, drum_map, snap_divisor, true, Vec::from(lanes))?;
        let total = summary.committed_hits.max(summary.committed_keysounds);
        self.shell.status = if total > 0 {
            format!("Captured {total} retrospective hit{}. Press Ctrl+Z to undo.", if total == 1 { "" } else { "s" })
        } else {
            "No matching lanes for buffered retrospective events.".into()
        };
        self.bump_view_revision();
        Ok(summary)
    }

    /// Arms or disarms live MIDI recording (and keyboard tap-recording on the timeline);
    /// disarming commits any captured MIDI notes and keyboard taps cleanly.
    pub fn toggle_midi_recording(
        &mut self,
        port_index: Option<usize>,
        drum_map: Option<&dawsu_hitsounding::drums::DrumMap>,
        snap_divisor: Option<u32>,
    ) -> Result<midi_record::MidiRecordStatus, String> {
        if self.tap_recording_armed() {
            let port_name = self.keysound.midi_recorder.port_name.clone();
            let notes = if self.keysound.midi_recorder.armed {
                let snap = self.clock_snapshot();
                self.keysound.midi_recorder.disarm_with_snapshot(snap, self.position_ms(), self.is_playing(), self.playback.playback_speed)
            } else {
                Vec::new()
            };
            self.keysound.tap_recording_armed = false;
            let taps = std::mem::take(&mut self.keysound.tap_recorded_hits);
            let lanes = std::mem::take(&mut self.keysound.midi_recorder.lanes);
            let summary = self.commit_captured_midi_and_taps(notes, taps, drum_map, snap_divisor, false, lanes)?;
            let committed = summary.committed_hits.max(summary.committed_keysounds);
            let keysounds = self.keysound.keysounds_playback;
            self.shell.status = if committed > 0 { format!("Recorded {}.", recorded_count(committed, keysounds)) } else { "Recording stopped.".into() };
            self.bump_view_revision();
            return Ok(midi_record::MidiRecordStatus { armed: false, port_name, buffered_notes: 0, committed_notes: committed, keysounds });
        }
        let port_name = self.keysound.midi_recorder.arm(port_index)?;
        self.keysound.tap_recording_armed = true;
        self.forget_earlier_taps();
        self.shell.status = match &port_name {
            Some(name) => format!("MIDI recording armed ({name}). Press Space to play and record."),
            None => "Tap recording armed. Press Space and tap A–; (Esc or Stop to finish).".into(),
        };
        self.bump_view_revision();
        Ok(midi_record::MidiRecordStatus { armed: true, port_name, buffered_notes: 0, committed_notes: 0, keysounds: self.keysound.keysounds_playback })
    }

    /// A new recording starts without old taps. Those that wait for the lanes to show stay.
    fn forget_earlier_taps(&mut self) {
        if !self.keysound.keysounds_playback {
            self.keysound.tap_recorded_hits.clear();
        }
    }

    /// True while live keyboard tap-recording (or MIDI recording) is armed.
    pub fn tap_recording_armed(&self) -> bool {
        self.keysound.tap_recording_armed || self.keysound.midi_recorder.armed
    }

    /// Active hardware MIDI input port name while hardware MIDI recording is armed, else `None`.
    pub fn midi_recording_port_name(&self) -> Option<&str> {
        self.keysound.midi_recorder.armed.then_some(self.keysound.midi_recorder.port_name.as_deref()).flatten()
    }

    /// Number of buffered keyboard lane taps waiting to be committed on disarm.
    pub fn tap_recorded_count(&self) -> usize {
        self.keysound.tap_recorded_hits.len()
    }

    /// Plays `row`'s sample live immediately; if tap-recording is armed, records the tap at the
    /// current playhead time (otherwise records into the retrospective buffer).
    pub fn tap_lane(&mut self, row: usize) -> bool {
        if self.jobs.busy {
            return false;
        }
        let pos_ms = self.position_ms().max(0.0);
        let armed = self.tap_recording_armed();
        let Some((audition_row, primary, recorded_lane, volume)) = self.doc_session.document.as_ref().and_then(|d| {
            let members: Vec<usize> = self
                .editor_view
                .drum_row_groups
                .as_ref()
                .and_then(|g| g.members_for_row(row))
                .map(|rows| rows.to_vec())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| vec![row]);
            let primary_row = members[0];
            let primary = d.composer.lanes.get(primary_row)?.clone();
            let vol = d.composer.insert_volume.clamp(1, 100);
            let recorded = if armed && members.len() > 1 {
                let same = self.editor_view.drum_row_groups.as_ref().and_then(|g| g.sound_members_for_row(primary_row)).unwrap_or(&members);
                let member_ids: Vec<SampleIdentity> = same.iter().filter_map(|&r| d.composer.lanes.get(r).cloned()).collect();
                crate::drum_editing::choose_member_lane(d.composer.hitsounds(), &d.file, pos_ms, &member_ids, Some(&primary))
            } else {
                primary.clone()
            };
            Some((primary_row, primary, recorded, vol))
        }) else {
            return false;
        };
        self.audition_lane(&primary, volume as f32 / 100.0);
        if self.editor_view.active_lane != audition_row {
            self.editor_view.active_lane = audition_row;
            self.bump_view_revision();
        }
        let strike = self
            .editor_view
            .drum_inputs
            .as_ref()
            .filter(|(generation, _)| *generation == self.document_generation() && self.editor_view.drum_row_groups.is_some())
            .and_then(|(_, routes)| routes.defaults.get(&primary))
            .cloned();
        let tap = midi_record::RecordedTap { time_ms: pos_ms, lane: recorded_lane, volume, strike };
        if armed {
            self.keysound.tap_recorded_hits.push(tap);
            self.bump_view_revision();
        } else {
            self.keysound.midi_recorder.record_retrospective_tap(tap);
        }
        true
    }

    /// Ends a keyboard tap-record pass, as stopping playback does: its taps land on the timeline as
    /// one Undo step and recording stays armed for the next pass. Armed MIDI keeps committing on disarm.
    pub fn commit_tap_take(&mut self) {
        let waiting = self.keysound.keysounds_playback;
        if !self.keysound.tap_recording_armed || self.keysound.midi_recorder.armed || self.keysound.tap_recorded_hits.is_empty() || waiting {
            return;
        }
        let taps = std::mem::take(&mut self.keysound.tap_recorded_hits);
        match self.commit_captured_midi_and_taps(Vec::new(), taps, None, None, false, Vec::new()) {
            Ok(summary) => {
                let n = summary.committed_hits;
                self.shell.status =
                    format!("Recorded {n} tap{}. Still armed: play again for another pass, Ctrl+Z to undo this one.", if n == 1 { "" } else { "s" });
            }
            Err(error) => self.shell.error = Some(error),
        }
        self.bump_view_revision();
    }

    /// Arms or disarms live keyboard tap-recording on the timeline; disarming commits all
    /// buffered taps (and any armed MIDI notes) cleanly.
    pub fn toggle_tap_recording(&mut self) -> Result<midi_record::TapRecordStatus, String> {
        if self.tap_recording_armed() {
            self.keysound.tap_recording_armed = false;
            let notes = if self.keysound.midi_recorder.armed {
                let snap = self.clock_snapshot();
                self.keysound.midi_recorder.disarm_with_snapshot(snap, self.position_ms(), self.is_playing(), self.playback.playback_speed)
            } else {
                Vec::new()
            };
            let taps = std::mem::take(&mut self.keysound.tap_recorded_hits);
            let lanes = std::mem::take(&mut self.keysound.midi_recorder.lanes);
            let summary = self.commit_captured_midi_and_taps(notes, taps, None, None, false, lanes)?;
            let committed = summary.committed_hits.max(summary.committed_keysounds);
            if committed > 0 && self.keysound.keysounds_playback {
                self.tell_recorded(format!("Recorded {}. Press Ctrl+Z to undo.", recorded_count(committed, true)));
            } else if committed > 0 {
                self.shell.status = format!("Recorded {committed} tap{}. Press Ctrl+Z to undo.", if committed == 1 { "" } else { "s" });
            } else {
                self.shell.status = "Tap recording stopped.".into();
            }
            self.bump_view_revision();
            return Ok(midi_record::TapRecordStatus { armed: false, buffered_taps: 0, committed_taps: committed });
        }
        self.keysound.tap_recording_armed = true;
        self.forget_earlier_taps();
        self.shell.status = "Tap recording armed. Press Space and tap A–; (Esc or Stop to finish).".into();
        self.bump_view_revision();
        Ok(midi_record::TapRecordStatus { armed: true, buffered_taps: 0, committed_taps: 0 })
    }

    pub fn set_reload_osu_after_save(&mut self, enabled: bool) {
        if self.shell.preferences.reload_osu_after_save == enabled {
            return;
        }
        self.shell.preferences.reload_osu_after_save = enabled;
        self.save_preferences();
    }

    /// Scans the standard system VST3 folders (plus `extra_folders`) for instrument/FX plugins.
    pub fn scan_vst3_plugins(&mut self, extra_folders: &[PathBuf]) -> Result<vst3::Vst3ScanReport, String> {
        if !extra_folders.is_empty() {
            let mut dirs = self.plugins.vst3.search_dirs().to_vec();
            dirs.extend(extra_folders.iter().cloned());
            self.plugins.vst3.set_search_dirs(dirs);
        }
        self.plugins.vst3.scan_plugins().map_err(|e| e.to_string())
    }

    /// Parses and inspects an `.sfz` or `.sf2` SoundFont file, caching it for fast playback.
    pub fn inspect_soundfont_file(&mut self, path: &Path) -> Result<dawsu_audio_instruments::SamplerSummary, String> {
        keysound_session::inspect_soundfont(self, path)
    }

    /// Renders and auditions one note from an `.sfz` or `.sf2` SoundFont file.
    pub fn audition_soundfont_note(&mut self, path: &Path, preset_index: usize, pitch: u8, velocity: u8, duration_ms: f64) -> Result<(), String> {
        keysound_session::audition_soundfont_note(self, path, preset_index, pitch, velocity, duration_ms)
    }

    /// Adds a keysound track (optionally naming a scanned VST3 instrument) and returns its ID.
    pub fn keysounds_add_track(&mut self, name: &str, vst3_plugin_name: Option<&str>) -> u64 {
        let ch = (self.keysound.keysounds.document.tracks.len() % 15) as u8;
        let id = self.keysound.keysounds.document.add_track(name, ch, false);
        if let Some(plugin) = vst3_plugin_name
            && let Some(track) = self.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id)
        {
            track.instrument.name = plugin.to_string();
        }
        id
    }

    /// Executes a Keysounding Piano Roll / VST3 / `[Keysounds]` generation action.
    pub fn keysounds_action(&mut self, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
        keysound_session::handle(self, payload)
    }
}
