//! Apply roll gestures and commands to the active track.

use super::*;

impl Roll {
    pub fn run(&mut self, app: &mut Application, ask: Ask) {
        let track = self.track_id();
        match ask {
            Ask::Send(payload) => {
                if self.send(app, payload.clone()) {
                    let told = match payload["kind"].as_str() {
                        Some("load_soundfont") => Some(("SoundFont loaded", app.status().to_string())),
                        Some("load_dawsuks") => Some(("Keysound tracks opened", app.status().to_string())),
                        Some("sync_to_objects") => {
                            self.summary.as_ref().and_then(|s| s.sync_result.as_ref()).map(|r| ("Synced to beatmap objects", sync_text(r)))
                        }
                        _ => None,
                    };
                    if let Some((title, body)) = told {
                        let lacks_samples = payload["path"].as_str().is_some_and(|path| app.soundfont_lacks_samples(path));
                        let tone = if lacks_samples { "warning" } else { "success" };
                        crate::toasts::show(crate::toasts::Input { tone, title: title.into(), body, ..Default::default() });
                    }
                }
            }
            Ask::Add { start, length, pitch } => {
                let Some(track) = track else { return };
                let (start, length) = (start.round().max(0.0), length.round().max(0.0));
                let payload = json!({ "kind": "add_note", "trackId": track, "startMs": start, "endMs": start + length, "pitch": pitch, "velocity": 100 });
                if self.send(app, payload) {
                    let found = ks::find_note_index(self.notes(), start, pitch);
                    self.set_single_selection(found);
                    if app.preferences().audition {
                        self.preview(app, pitch, 100);
                    }
                }
            }
            Ask::Moved { payload, from_pitch, velocity } => {
                if self.send(app, payload.clone()) && payload["kind"] == "move_note" {
                    let pitch = payload["pitch"].as_u64().unwrap_or(0) as u8;
                    let found = ks::find_note_index(self.notes(), payload["startMs"].as_f64().unwrap_or(0.0), pitch);
                    self.set_single_selection(found);
                    if pitch != from_pitch && app.preferences().audition {
                        self.preview(app, pitch, velocity);
                    }
                }
            }
            Ask::MovedMany { track_id, moves } => {
                let targets: Vec<(f64, u8)> = moves.iter().map(|&(_, s, p)| (s, p)).collect();
                let moves_json: Vec<Value> =
                    moves.into_iter().map(|(idx, start, pitch)| json!({ "noteIndex": idx, "startMs": start, "pitch": pitch })).collect();
                if self.send(app, json!({ "kind": "move_notes", "trackId": track_id, "moves": moves_json })) {
                    self.clear_selection();
                    let notes = self.summary.as_deref().and_then(Summary::active).map_or(&[][..], |track| track.notes.as_slice());
                    let mut used = std::collections::BTreeSet::new();
                    for (start_ms, pitch) in targets {
                        if let Some(note) = notes.iter().find(|n| !used.contains(&n.index) && n.pitch == pitch && (n.start_ms - start_ms).abs() < 1.0) {
                            used.insert(note.index);
                            self.selected_notes.insert(note.index);
                        }
                    }
                    self.selected = self.selected_notes.iter().next().copied();
                }
            }
            Ask::CopyMany { track_id, notes, select } => {
                if self.send(app, json!({ "kind": "add_notes", "trackId": track_id, "notes": notes })) {
                    crate::keysound_keys::select_matching_notes(self, &select);
                    if app.preferences().audition
                        && let Some(((_, pitch), vel)) = select.first().zip(self.notes().iter().find(|n| self.is_selected(n.index)).map(|n| n.velocity))
                    {
                        self.preview(app, *pitch, vel);
                    }
                }
            }
            Ask::SplitAt { track_id, note_indices, cut_ms, repeated_step_ms } => {
                self.split_notes(app, track_id, note_indices, cut_ms, repeated_step_ms);
            }
            Ask::AdjustVelocities { track_id, note_indices, delta } => {
                let selected_pairs: Vec<(f64, u8)> = self.notes().iter().filter(|n| note_indices.contains(&n.index)).map(|n| (n.start_ms, n.pitch)).collect();
                if self.send(app, json!({ "kind": "adjust_velocities", "trackId": track_id, "noteIndices": note_indices, "delta": delta })) {
                    crate::keysound_keys::select_matching_notes(self, &selected_pairs);
                }
            }
            Ask::Delete(indices) => {
                let Some(track) = track.filter(|_| !indices.is_empty()) else { return };
                let next = ks::selection_after_delete(self.selected, &indices);
                self.clear_selection();
                if self.send(app, json!({ "kind": "delete_notes", "trackId": track, "noteIndices": indices })) {
                    self.set_single_selection(next);
                }
            }
            Ask::Preview(pitch, velocity) => self.preview(app, pitch, velocity),
            Ask::SidebarPress(pitch) => {
                if let Some(prev) = self.sidebar_mouse_pitch.take()
                    && prev != pitch
                {
                    self.release_live_source(app, HoldSource::SidebarKey(prev));
                }
                self.sidebar_mouse_pitch = Some(pitch);
                self.press_live_note(app, HoldSource::SidebarKey(pitch), pitch, self.typing.velocity);
            }
            Ask::SidebarRelease => {
                if let Some(prev) = self.sidebar_mouse_pitch.take() {
                    self.release_live_source(app, HoldSource::SidebarKey(prev));
                }
            }
            Ask::SelectPitch { pitch, additive } => self.select_pitch(app, pitch, additive),
            Ask::SelectLaterPitch { pitch, from_ms, additive } => self.select_later_pitch(app, pitch, from_ms, additive),
            Ask::SelectTrack(id) => {
                if self.send(app, json!({ "kind": "select_track", "trackId": id })) {
                    self.clear_selection();
                    self.sustain_off = app.keysound_sustain_pedal(id) == Some(false);
                }
            }
            Ask::AddTrack => {
                let before: Vec<u64> = self.summary.iter().flat_map(|s| s.tracks.iter().map(|t| t.id)).collect();
                if self.send(app, json!({ "kind": "add_track", "name": "Keysound Track" }))
                    && let Some(new) = self.summary.as_ref().and_then(|s| s.tracks.iter().find(|t| !before.contains(&t.id))).map(|t| t.id)
                {
                    self.run(app, Ask::SelectTrack(new));
                }
            }
            Ask::ImportMidi => {
                if let Some(paths) = rfd::FileDialog::new().set_title("Import MIDI").add_filter("MIDI", &["mid", "midi"]).pick_files() {
                    for path in paths {
                        self.send(app, json!({ "kind": "import_midi", "path": path.to_string_lossy() }));
                    }
                }
            }
            Ask::TrackColor { .. } | Ask::ToolPicker(_) => {}
        }
    }

    fn split_notes(&mut self, app: &mut Application, track_id: u64, note_indices: Vec<usize>, cut_ms: f64, repeated_step_ms: Option<f64>) {
        let before_selected: std::collections::BTreeSet<usize> = self.selected_note_indices().into_iter().collect();
        let mut select_pairs: Vec<(f64, u8)> = self.notes().iter().filter(|n| before_selected.contains(&n.index)).map(|n| (n.start_ms, n.pitch)).collect();
        let payload = if let Some(step) = repeated_step_ms {
            for idx in &note_indices {
                if let Some(n) = self.notes().iter().find(|n| n.index == *idx) {
                    for c in ks::repeated_split_cuts(n.start_ms, n.end_ms, step) {
                        if before_selected.contains(idx) {
                            select_pairs.push((c, n.pitch));
                        }
                    }
                }
            }
            json!({ "kind": "split_notes", "trackId": track_id, "noteIndices": note_indices, "repeatedStepMs": step })
        } else {
            for idx in &note_indices {
                if before_selected.contains(idx)
                    && let Some(n) = self.notes().iter().find(|n| n.index == *idx)
                    && cut_ms > n.start_ms + ks::NOTE_FLOOR_MS - 1e-6
                    && cut_ms < n.end_ms - ks::NOTE_FLOOR_MS + 1e-6
                {
                    select_pairs.push((cut_ms, n.pitch));
                }
            }
            json!({ "kind": "split_notes", "trackId": track_id, "noteIndices": note_indices, "splitMs": cut_ms })
        };
        if self.send(app, payload) && !before_selected.is_empty() {
            crate::keysound_keys::select_matching_notes(self, &select_pairs);
        }
    }

    fn select_pitch(&mut self, app: &mut Application, pitch: u8, additive: bool) {
        let matching: Vec<(usize, u8)> = self.notes().iter().filter(|n| n.pitch == pitch).map(|n| (n.index, n.velocity)).collect();
        if !additive {
            self.clear_selection();
            for &(idx, _) in &matching {
                self.selected_notes.insert(idx);
            }
            self.selected = self.selected_notes.iter().next().copied();
        } else {
            let all_already = !matching.is_empty() && matching.iter().all(|(idx, _)| self.is_selected(*idx));
            for &(idx, _) in &matching {
                if all_already {
                    self.selected_notes.remove(&idx);
                    if self.selected == Some(idx) {
                        self.selected = None;
                    }
                } else {
                    self.selected_notes.insert(idx);
                }
            }
            self.selected = self.selected.or_else(|| self.selected_notes.iter().next().copied());
        }
        if app.preferences().audition
            && let Some(&(_, vel)) = matching.first()
        {
            self.preview(app, pitch, vel);
        }
    }

    fn select_later_pitch(&mut self, app: &mut Application, pitch: u8, from_ms: f64, additive: bool) {
        let matching: Vec<(usize, u8)> =
            self.notes().iter().filter(|n| n.pitch == pitch && n.start_ms >= from_ms - 0.5).map(|n| (n.index, n.velocity)).collect();
        if !additive {
            self.clear_selection();
        }
        for &(idx, _) in &matching {
            self.selected_notes.insert(idx);
        }
        self.selected = self.selected_notes.iter().next().copied();
        if app.preferences().audition
            && let Some(&(_, vel)) = matching.first()
        {
            self.preview(app, pitch, vel);
        }
    }
}
