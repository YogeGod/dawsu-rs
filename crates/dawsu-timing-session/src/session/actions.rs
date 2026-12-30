use super::*;

impl Session {
    pub(super) fn snapshot(&self) -> Option<Entry> {
        let doc = self.song.as_ref()?;
        Some(Entry {
            sheet: doc.sheet.clone(),
            track: doc.track.clone(),
            click_setup: doc.click_setup,
            baseline: self.baseline.clone(),
            shift_ms: self.shift_ms,
        })
    }

    pub(super) fn changed(&mut self, old: Entry, status: String) {
        self.record(old, status, None);
    }

    fn record(&mut self, old: Entry, status: String, cursor: Option<(f64, f64)>) {
        let doc = self.song.as_ref().unwrap();
        let sheet_changed = doc.sheet != old.sheet;
        let track_changed = doc.track != old.track;
        let sound_changed = doc.click_setup != old.click_setup;
        let conversion_changed = self.shift_ms != old.shift_ms || self.baseline != old.baseline;
        if sheet_changed || track_changed || sound_changed || conversion_changed {
            self.undo.push(UndoState { entry: old, cursor });
            // Bound history by both actions and data. A dense imported map
            // should not multiply into hundreds of full song copies.
            let mut size = 0;
            let keep = self
                .undo
                .iter()
                .rev()
                .take(256)
                .take_while(|e| {
                    let e = &e.entry;
                    size += e.sheet.lines.len() + e.baseline.len() + e.sheet.marks.len() + e.track.changes.len() + usize::from(e.track.whole.is_some());
                    size <= 1_000_000
                })
                .count()
                .max(1);
            self.undo.drain(..self.undo.len() - keep);
            self.redo.clear();
            self.committed(sheet_changed, track_changed, sound_changed, conversion_changed, cursor);
        }
        self.message = status;
    }
    fn committed(&mut self, sheet_changed: bool, track_changed: bool, sound_changed: bool, conversion_changed: bool, cursor: Option<(f64, f64)>) {
        if sheet_changed || track_changed || conversion_changed {
            self.draft_conflict = false;
        }
        self.cancel_retime();
        self.dirty = self.store.is_some();
        if sheet_changed {
            self.auto_apply = false;
        }
        if let Some((from, to)) = cursor
            && !self.player.is_playing()
            && (self.player.position_ms() - from).abs() <= 1.
        {
            self.player.seek(to);
        }
        if sheet_changed || track_changed {
            self.rebuild(sheet_changed);
        } else if let Some(doc) = self.song.as_mut() {
            if sound_changed {
                doc.sync_clicks(&mut self.player);
            }
            // Conversion-only changes must not restart the player's click schedule.
            self.revision += 1;
            doc.revision = self.revision;
        }
    }
    pub fn edit(&mut self, edit: Edit) {
        self.stop_meter_preview();
        let Some(old) = self.snapshot() else {
            self.error = Some("Open a song first.".into());
            return;
        };
        let d = self.song.as_mut().unwrap();
        let shifted = if let Edit::Shift { delta_ms } = edit {
            let mut track = d.track.clone();
            for change in &mut track.changes {
                change.time_ms += f64::from(delta_ms);
            }
            if let Err(e) = track.validate() {
                self.error = Some(e);
                return;
            }
            Some(track)
        } else {
            None
        };
        let cursor = match edit {
            Edit::DragBeat { from_ms, to_ms, lock } if !self.player.is_playing() && (self.player.position_ms() - from_ms).abs() <= 1. => {
                let target = if lock { to_ms } else { d.snap(to_ms).unwrap_or(to_ms) };
                (target != from_ms).then_some((from_ms, target))
            }
            _ => None,
        };
        match d.sheet.apply(edit, &d.analysis, d.duration_ms) {
            Ok(status) => {
                if let Some(track) = shifted {
                    d.track = track;
                }
                self.record(old, status, cursor)
            }
            Err(e) => self.error = Some(e),
        }
    }
    fn shift(&mut self, ms: f64) {
        if self.shift_ms != ms {
            self.shift_ms = ms;
            if self.store.is_some() {
                self.preferred = Some(ms);
                self.shift_dirty = true;
            }
        }
    }
    pub fn set_shift(&mut self, ms: f64) {
        self.stop_meter_preview();
        if !draft::valid_shift(ms) {
            self.error = Some("Use a shift within 60 seconds of the sound.".into());
            return;
        }
        let Some(old) = self.snapshot() else {
            self.error = Some("Open a song first.".into());
            return;
        };
        self.shift(ms);
        self.changed(old, format!("osu! shift {ms} ms. The click stays in place."));
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) {
        self.history(false)
    }
    pub fn redo(&mut self) {
        self.history(true)
    }
    fn history(&mut self, redo: bool) {
        self.stop_meter_preview();
        let stack = if redo { &mut self.redo } else { &mut self.undo };
        let Some(UndoState { entry, cursor }) = stack.pop() else {
            self.message = if redo { "Nothing to redo." } else { "Nothing to undo." }.into();
            return;
        };
        let current = self.snapshot().unwrap();
        let sheet_changed = current.sheet != entry.sheet;
        let track_changed = current.track != entry.track;
        let sound_changed = current.click_setup != entry.click_setup;
        let conversion_changed = current.shift_ms != entry.shift_ms || current.baseline != entry.baseline;
        let current = UndoState { entry: current, cursor };
        let cursor = cursor.map(|(from, to)| if redo { (from, to) } else { (to, from) });
        if redo {
            self.undo.push(current)
        } else {
            self.redo.push(current)
        }
        let doc = self.song.as_mut().unwrap();
        doc.sheet = entry.sheet;
        doc.track = entry.track;
        doc.click_setup = entry.click_setup;
        self.baseline = entry.baseline;
        self.shift(entry.shift_ms);
        self.committed(sheet_changed, track_changed, sound_changed, conversion_changed, cursor);
        self.message = if redo { "Redid the edit." } else { "Undid the edit." }.into();
    }

    pub fn draft_conflict(&self) -> bool {
        self.draft_conflict
    }

    /// Acknowledge this opening only. Keep the saved baseline and history intact.
    pub fn keep_draft(&mut self) {
        if self.draft_conflict {
            self.draft_conflict = false;
            self.message = "Kept your draft.".into();
        }
    }

    pub fn use_map(&mut self) {
        self.replace_grid(true)
    }
    pub fn use_analysis(&mut self) {
        self.replace_grid(false)
    }
    fn replace_grid(&mut self, map: bool) {
        self.stop_meter_preview();
        let Some(old) = self.snapshot() else {
            self.error = Some("Open a song first.".into());
            return;
        };
        let d = self.song.as_mut().unwrap();
        let lines = if map { source::to_sound(&d.source.map_lines, self.shift_ms) } else { d.analysis.lines.clone() };
        if lines.is_empty() {
            self.error = Some(if map { "This song has no map timing." } else { "No automatic timing is available yet." }.into());
            return;
        }
        let added = match d.sheet.replace_lines(lines) {
            Ok(added) => added,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let mut status = if map {
            self.baseline = d.source.map_lines.clone();
            if d.track.is_empty() {
                "Using the map’s timing."
            } else {
                d.track = MeterTrack::default();
                "Applied map timing and meter. Undo restores your local pattern."
            }
        } else {
            "Using the detected beat."
        }
        .to_owned();
        if added > 0 {
            let noun = if added == 1 { "line" } else { "lines" };
            status.push_str(&format!(" Added {added} timing {noun} at marks."));
        }
        self.changed(old, status);
    }

    pub(super) fn sync_tap_clock(&mut self) {
        let clock = self.player.tap_clock();
        if self.tap_clock != clock {
            self.taps.clear();
            self.tap_clock = clock;
        }
    }

    /// Median interval rejects an isolated double tap or missed beat.
    pub fn tap(&mut self, now_seconds: f64) -> Option<f64> {
        if !now_seconds.is_finite() {
            return None;
        }
        self.sync_tap_clock();
        let (_, _, playing, speed) = self.tap_clock;
        let rate = if playing { speed } else { 1. };
        if let Some(last) = self.taps.last() {
            let dt = (now_seconds - last) * rate;
            if dt > 2.1 || dt <= 0. {
                self.taps.clear()
            } else if dt < 0.09 {
                return None;
            }
        }
        self.taps.push(now_seconds);
        if self.taps.len() > 13 {
            self.taps.remove(0);
        }
        if self.taps.len() < 3 {
            self.message = "Keep tapping the beat.".into();
            return None;
        }
        let mut intervals: Vec<_> = self.taps.windows(2).map(|p| (p[1] - p[0]) * rate).collect();
        intervals.sort_by(f64::total_cmp);
        let mid = intervals.len() / 2;
        let period = (intervals[mid] + intervals[(intervals.len() - 1) / 2]) * 0.5;
        let bpm = (60. / period).clamp(30., 600.);
        self.message = format!("Taps suggest {bpm:.2} BPM.");
        Some(bpm)
    }

    pub fn seek(&mut self, ms: f64) {
        self.stop_meter_preview();
        if !ms.is_finite() {
            return;
        }
        if self.range.is_some_and(|(a, b)| ms < a || ms >= b) {
            self.loop_bar(false)
        }
        // An explicit seek takes ownership of the cursor, even for a sub-ms nudge.
        // Undo and redo may still restore the timing, but must not undo navigation.
        for state in self.undo.iter_mut().chain(&mut self.redo) {
            state.cursor = None;
        }
        self.player.seek(ms);
    }
    pub fn toggle_play(&mut self) {
        self.stop_meter_preview();
        if self.song.is_none() {
            self.message = "Open a song first.".into();
            return;
        }
        self.player.play(!self.player.is_playing());
    }
    pub fn loop_bar(&mut self, on: bool) {
        self.stop_meter_preview();
        self.range = self.song.as_ref().filter(|_| on).and_then(|d| {
            let (a, b) = d.bar_range(self.player.position_ms().min((d.duration_ms - 0.001).max(0.)))?;
            let start = a.max(0.);
            let end = b.min(d.duration_ms);
            (start < end).then_some((start, end))
        });
        self.player.set_loop(self.range);
        if on && self.range.is_none() {
            self.message = "Set a beat before looping a bar.".into()
        }
    }
    pub fn loop_range(&self) -> Option<(f64, f64)> {
        self.range
    }
    pub fn next_check(&mut self, worst: bool) {
        self.stop_meter_preview();
        let Some(d) = &self.song else {
            self.message = "Open a song first.".into();
            return;
        };
        let at = self.player.position_ms();
        let check = if worst {
            d.checks.iter().rev().max_by(|a, b| a.severity.total_cmp(&b.severity))
        } else {
            let i = d.checks.partition_point(|c| c.time_ms <= at + 0.001);
            d.checks.get(i).or_else(|| d.checks.first())
        };
        let Some(c) = check else {
            self.message = "No spots left to check.".into();
            return;
        };
        let t = c.time_ms;
        let ms = t.max(0.).round() as u64;
        self.message = format!("Review {:02}:{:02}.{:03} · {}", ms / 60000, ms / 1000 % 60, ms % 1000, c.reason);
        self.seek(t);
        self.loop_bar(true);
        self.player.play(true);
    }
}

#[test]
fn worst_check_prefers_the_first_of_equal_priorities() {
    let mut session = Session::silent(super::tests::folder());
    session.demo();
    session.song.as_mut().unwrap().checks =
        vec![crate::Check { time_ms: 500., reason: "first".into(), severity: 3. }, crate::Check { time_ms: 2500., reason: "last".into(), severity: 3. }];
    session.next_check(true);
    assert_eq!(session.message, "Review 00:00.500 · first");
}
