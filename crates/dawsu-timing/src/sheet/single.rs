use super::*;

#[cfg(test)]
mod tests;

impl Sheet {
    pub(super) fn drag_beat(&mut self, from: f64, to: f64, lock: bool, found: &Analysis, end: f64) -> Result<String, String> {
        if !(0.0..=end).contains(&from) || !(0.0..=end).contains(&to) {
            return Err("Choose a beat position within the song.".into());
        }
        let beats = self.beats(end);
        let i = beat_index(&beats, from)?;
        if (beats[i].time_ms - from).abs() > EPS {
            return Err("Select the beat again before moving it.".into());
        }
        if i == 0 || i + 1 >= beats.len() || beats[i - 1].time_ms < 0. || beats[i + 1].time_ms > end {
            return Err("One beat needs a beat on each side inside the song. Choose Section to move a wider range.".into());
        }
        let (left, current, right) = (beats[i - 1], beats[i], beats[i + 1]);
        let target = if lock { to } else { nearest_attack(&found.attacks, to).unwrap_or(to) };
        let before = target - left.time_ms;
        let after = right.time_ms - target;
        if !(100.0..=2000.0).contains(&before) || !(100.0..=2000.0).contains(&after) {
            return Err("Keep both neighboring intervals within 30–600 BPM.".into());
        }

        let old = self.mark_at(current.time_ms);
        if old.is_some_and(|j| self.marks[j].locked) {
            return Err("Unlock this mark before moving it.".into());
        }
        if self.marks.iter().enumerate().any(|(j, m)| Some(j) != old && m.time_ms > left.time_ms + EPS && m.time_ms < right.time_ms - EPS) {
            return Err("Another mark lies between the neighboring beats.".into());
        }
        if let Some(j) = old {
            self.marks[j].time_ms = target;
            self.marks[j].locked = lock;
        } else if lock {
            self.put_mark(target, true);
        }

        if (target - current.time_ms).abs() > EPS {
            // The first line also drives all earlier beats. Pin its old phase
            // one interval earlier before changing the tempo at the left beat.
            if left.time_ms <= self.lines[0].time_ms {
                self.insert(Line { time_ms: left.time_ms - left.beat_ms, beat_ms: left.beat_ms, meter: left.meter, omit_first_bar: true });
            }
            // Keep explicit resets and omitted bars. New anchors continue the
            // existing count, even when the edited beat precedes bar one.
            for (beat, time_ms, beat_ms) in [(left, left.time_ms, before), (current, target, after), (right, right.time_ms, right.beat_ms)] {
                let j = self.lines.partition_point(|l| l.time_ms < beat.time_ms);
                if let Some(l) = self.lines.get_mut(j).filter(|l| l.time_ms == beat.time_ms) {
                    l.time_ms = time_ms;
                    l.beat_ms = beat_ms;
                } else {
                    self.lines.insert(j, Line { time_ms, beat_ms, meter: beat.meter, omit_first_bar: true });
                }
            }

            // A short join can suppress a projected beat. Reject such a change
            // on the working copy instead of repairing the rest of the sheet.
            let revised = self.beats(end);
            let playable = |b: &&Beat| (0.0..=end).contains(&b.time_ms);
            let mut actual = revised.iter().filter(playable);
            for b in beats.iter().filter(playable) {
                let expected = if b.time_ms == current.time_ms { target } else { b.time_ms };
                if actual.next().is_none_or(|a| (a.time_ms - expected).abs() > EPS || (a.bar, a.index, a.meter) != (b.bar, b.index, b.meter)) {
                    return Err("This edit would change other beats or the bar count.".into());
                }
            }
            if actual.next().is_some() {
                return Err("This edit would add another beat.".into());
            }
        }
        Ok(format!("Beat at {target:.2} ms. Neighboring beats stayed in place."))
    }
}
