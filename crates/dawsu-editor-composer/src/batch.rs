//! The batch step (composer TDD R23): many hits added as one undo step (MIDI import, recording).
//!
//! [`Composer::plan_batch`] and [`Composer::add_batch`] share one planner, so the counts a review
//! shows are the counts Apply gives. Grid lines arrive with each hit ([`BatchHit::grid`]): the
//! caller measures them against the map's grid, so this step does no grid maths of its own.

use crate::{Composer, HitKey};
use dawsu_editor::tempo::SnapSpacing;
use dawsu_foundation::{SampleIdentity, SongTime};
use dawsu_hitsounding::{MomentId, Place};
use std::collections::HashMap;
use std::convert::Infallible;

/// One generated hit.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchHit {
    /// Song time in ms, as detected.
    pub time: f64,
    pub lane: SampleIdentity,
    /// Stronger hits are placed first and win a duplicate.
    pub strength: f64,
    /// The grid line this hit snaps to, already corrected for lag, or `None` when it is too far from
    /// every allowed line.
    pub grid: Option<f64>,
}

/// What happens to hits that land on no object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Yoge's default (2026-11-20): an object within `object_ms`, else the hit's grid line, else
    /// flagged and left out.
    Snap,
    /// 3.1.4's auto-fill (`DrumAutoFillPlan.Create`), kept for parity: with `filter_grid`, hits off
    /// the grid are dropped and the rest move to their line first; hits on no object are counted as
    /// unmatched and added only with `include_unmatched`.
    Classic { filter_grid: bool, include_unmatched: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatchOptions {
    /// How far a hit may be from an object and still land on it.
    pub object_ms: f64,
    /// Hits on one lane this close count as the same hit; loose hits this close share a moment.
    pub dedupe_ms: f64,
    /// The detections' constant lag behind the grid, taken off before matching objects.
    pub shift_ms: f64,
    /// Hits and objects from the start (inclusive) to the end (exclusive) only.
    pub range: Option<(f64, f64)>,
    pub policy: Policy,
}

impl Default for BatchOptions {
    fn default() -> Self {
        Self { object_ms: 30.0, dedupe_ms: 2.0, shift_ms: 0.0, range: None, policy: Policy::Snap }
    }
}

/// Where one hit lands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lands {
    /// On this object moment.
    Object(MomentId),
    /// On a moment with no object, at the row's time.
    Loose,
    /// Too far from the grid; left out (Snap).
    Flagged,
    /// Off the grid; dropped (Classic).
    OffGrid,
    /// On no object; dropped (Classic without unmatched).
    Unmatched,
    /// The lane already has a hit here.
    Duplicate,
    /// Outside the range, or a time or strength that is not a number.
    Skipped,
}

/// One input hit's outcome; `hit` indexes the input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatchRow {
    pub hit: usize,
    pub time: f64,
    pub lands: Lands,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchCounts {
    pub added: usize,
    pub on_objects: usize,
    pub loose: usize,
    /// Hits that found no object (3.1.4's counter).
    pub unmatched: usize,
    pub duplicates: usize,
    pub flagged: usize,
    pub off_grid: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatchPlan {
    pub rows: Vec<BatchRow>,
    pub counts: BatchCounts,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatchReport {
    pub counts: BatchCounts,
    /// The added hits, now the selection.
    pub added: Vec<HitKey>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BatchRefusal {
    /// An undo step or a stroke is open; the batch would merge into it.
    StepOpen,
    /// A target lane no longer exists (the batch never adds lanes).
    MissingLane(SampleIdentity),
}

#[derive(Clone, Copy)]
enum Target {
    Existing(MomentId),
    New(usize),
}

struct Planned {
    plan: BatchPlan,
    targets: Vec<(usize, Target)>,
    new_moments: Vec<f64>,
}

impl Composer {
    /// The editor's grid for a batch: the nearest line at 1/`divisor` (or the long snap's beats when
    /// set) and that line spacing in ms. Before the first red line the spacing is infinite, so
    /// nothing there counts as off the grid (3.1.4).
    pub fn grid_line(&self, time: f64, divisor: u32) -> (f64, f64) {
        let spacing =
            SnapSpacing::new(self.spacing.beats(), divisor.max(1)).or_else(|_| SnapSpacing::fraction(divisor.max(1))).expect("a divisor of at least 1");
        let snapped = self.tempo.snap(SongTime::from_ms(time), spacing).ms();
        let mapped = self.tempo.sections().first().is_some_and(|first| first.start.ms() <= time);
        let step = if mapped { spacing.step_ms(self.tempo.beat_length_at(SongTime::from_ms(time))) } else { f64::INFINITY };
        (snapped, step)
    }

    /// A MIDI note velocity (0 to 127) as a hit volume in percent: 64 is 50, 127 is 100. The same
    /// scale MIDI export uses the other way round.
    pub fn velocity_volume(velocity: u8) -> i32 {
        (f64::from(velocity.min(127)) / 127.0 * 100.0).round() as i32
    }

    /// Where each hit would land, read-only.
    pub fn plan_batch(&self, hits: &[BatchHit], options: &BatchOptions) -> BatchPlan {
        self.planned(hits, options).plan
    }

    fn planned(&self, hits: &[BatchHit], options: &BatchOptions) -> Planned {
        let model = self.hitsounds();
        let inside = |time: f64| options.range.is_none_or(|(from, to)| time >= from && time < to);
        // Sorted by time, so each hit finds its nearest object by a binary search: the drum window
        // re-plans thousands of hits after every edit.
        let mut objects: Vec<(MomentId, f64)> = model
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| m.place() != Place::NoObject && inside(m.time().ms()))
            .map(|(i, m)| (MomentId(i), m.time().ms()))
            .collect();
        objects.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.0.cmp(&b.0.0)));
        let loose_existing: Vec<(MomentId, f64)> =
            model.moments().iter().enumerate().filter(|(_, m)| m.place() == Place::NoObject).map(|(i, m)| (MomentId(i), m.time().ms())).collect();
        // Every hit already there and every hit this batch places: sorted times per lane, for duplicates.
        let mut taken: HashMap<&SampleIdentity, Vec<f64>> = HashMap::new();
        for m in model.moments() {
            for lane in m.hits() {
                taken.entry(lane).or_default().push(m.time().ms());
            }
        }
        for times in taken.values_mut() {
            times.sort_by(f64::total_cmp);
        }
        let near_any = |times: &[f64], time: f64| {
            let at = times.partition_point(|t| *t < time - options.dedupe_ms);
            times.get(at).is_some_and(|t| (t - time).abs() <= options.dedupe_ms)
        };
        let mut new_moments: Vec<f64> = Vec::new();
        let mut rows: Vec<BatchRow> = hits.iter().enumerate().map(|(hit, h)| BatchRow { hit, time: h.time, lands: Lands::Skipped }).collect();
        let mut targets = Vec::new();
        let mut counts = BatchCounts::default();
        let mut order: Vec<usize> = (0..hits.len()).collect();
        order.sort_by(|&a, &b| hits[b].strength.total_cmp(&hits[a].strength).then(hits[a].time.total_cmp(&hits[b].time)));
        let nearest_object = |time: f64| {
            let at = objects.partition_point(|o| o.1 < time);
            // The last object before the time (the first at that time) and the first after it.
            let before = at.checked_sub(1).map(|i| objects.partition_point(|o| o.1 < objects[i].1));
            [before, Some(at)]
                .into_iter()
                .flatten()
                .filter_map(|i| objects.get(i))
                .map(|&(id, t)| (id, t, (t - time).abs()))
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .filter(|o| o.2 <= options.object_ms)
        };
        for index in order {
            let hit = &hits[index];
            if !hit.time.is_finite() || !hit.strength.is_finite() || hit.time < 0.0 || !inside(hit.time) {
                continue;
            }
            let (time, object) = match options.policy {
                Policy::Snap => match nearest_object(hit.time - options.shift_ms) {
                    Some((id, t, _)) => (t, Some(id)),
                    None => {
                        counts.unmatched += 1;
                        // A grid line outside the range is as good as none: flagged, never placed there.
                        match hit.grid.filter(|line| inside(*line)) {
                            Some(line) => (line, None),
                            None => {
                                counts.flagged += 1;
                                rows[index].lands = Lands::Flagged;
                                continue;
                            }
                        }
                    }
                },
                Policy::Classic { filter_grid, include_unmatched } => {
                    let time = match (filter_grid, hit.grid) {
                        (false, _) => hit.time,
                        (true, Some(line)) => line,
                        (true, None) => {
                            counts.off_grid += 1;
                            rows[index].lands = Lands::OffGrid;
                            continue;
                        }
                    };
                    match nearest_object(time) {
                        Some((id, t, _)) => (t, Some(id)),
                        None => {
                            counts.unmatched += 1;
                            if !include_unmatched {
                                rows[index].time = time;
                                rows[index].lands = Lands::Unmatched;
                                continue;
                            }
                            (time, None)
                        }
                    }
                }
            };
            rows[index].time = time;
            if taken.get(&hit.lane).is_some_and(|times| near_any(times, time)) {
                counts.duplicates += 1;
                rows[index].lands = Lands::Duplicate;
                continue;
            }
            let target = match object {
                Some(id) => {
                    counts.on_objects += 1;
                    rows[index].lands = Lands::Object(id);
                    Target::Existing(id)
                }
                None => {
                    counts.loose += 1;
                    rows[index].lands = Lands::Loose;
                    // The nearest no-object moment within the dedupe distance, made earlier or in this batch.
                    let existing = loose_existing.iter().map(|&(id, t)| (Target::Existing(id), t));
                    let made = new_moments.iter().enumerate().map(|(n, &t)| (Target::New(n), t));
                    match existing
                        .chain(made)
                        .filter(|(_, t)| (t - time).abs() <= options.dedupe_ms)
                        .min_by(|a, b| (a.1 - time).abs().total_cmp(&(b.1 - time).abs()))
                    {
                        Some((target, t)) => {
                            rows[index].time = t;
                            target
                        }
                        None => {
                            new_moments.push(time);
                            Target::New(new_moments.len() - 1)
                        }
                    }
                }
            };
            let times = taken.entry(&hit.lane).or_default();
            let placed = rows[index].time;
            times.insert(times.partition_point(|t| *t < placed), placed);
            counts.added += 1;
            targets.push((index, target));
        }
        Planned { plan: BatchPlan { rows, counts }, targets, new_moments }
    }

    /// Adds the planned hits as one undo step labelled `label` and selects them. Adds no step when
    /// nothing lands. Refused while a step is open or when a target lane is gone.
    pub fn add_batch(&mut self, label: &str, hits: &[BatchHit], options: &BatchOptions) -> Result<BatchReport, BatchRefusal> {
        self.add_batch_with_volumes(label, hits, options, &[])
    }

    /// [`Composer::add_batch`] with a volume for each input hit (`volumes[i]` for `hits[i]`), set in
    /// the same undo step (MIDI import's "Follow note velocity as volume"). `None`, or no entry,
    /// keeps the volume the hit would get anyway; a volume is kept between the saved floor and 100.
    pub fn add_batch_with_volumes(
        &mut self,
        label: &str,
        hits: &[BatchHit],
        options: &BatchOptions,
        volumes: &[Option<i32>],
    ) -> Result<BatchReport, BatchRefusal> {
        self.add_batch_with_strikes(label, hits, options, volumes, &[])
    }

    /// Keep input strength and row on the exact hits accepted by the batch planner.
    pub fn add_batch_with_strikes(
        &mut self,
        label: &str,
        hits: &[BatchHit],
        options: &BatchOptions,
        volumes: &[Option<i32>],
        strikes: &[dawsu_hitsounding::model::DrumStrike],
    ) -> Result<BatchReport, BatchRefusal> {
        if self.history.is_transaction_open() {
            return Err(BatchRefusal::StepOpen);
        }
        if let Some(missing) = hits.iter().find(|h| self.hitsounds().lane(&h.lane).is_none()) {
            return Err(BatchRefusal::MissingLane(missing.lane.clone()));
        }
        let Planned { plan, targets, new_moments } = self.planned(hits, options);
        if targets.is_empty() {
            return Ok(BatchReport { counts: plan.counts, added: Vec::new() });
        }
        let volume = self.insert_volume.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100);
        let mut added = Vec::new();
        let _ = self.history.apply(label, true, |h| {
            let created: Vec<MomentId> = new_moments.iter().map(|&t| h.add_moment(SongTime::from_ms(t), volume)).collect();
            for (index, target) in &targets {
                let id = match *target {
                    Target::Existing(id) => id,
                    Target::New(n) => created[n],
                };
                h.add_hit(id, hits[*index].lane.clone());
                if let Some(Some(gain)) = volumes.get(*index) {
                    h.set_hit_volume(id, &hits[*index].lane, (*gain).clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100));
                }
                if let Some(strike) = strikes.get(*index) {
                    h.set_strike(id, &hits[*index].lane, strike.clone());
                }
                added.push(HitKey { moment: id.0, lane: hits[*index].lane.clone() });
            }
            Ok::<_, Infallible>(())
        });
        for key in &added {
            if !self.lanes.contains(&key.lane) {
                self.lanes.push(key.lane.clone());
            }
        }
        self.selected.replace(added.clone());
        Ok(BatchReport { counts: plan.counts, added })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_editor::tempo::{TempoMap, TimingSection};
    use dawsu_hitsounding::{Decompiled, decompile};
    use dawsu_osu_format::OsuFile;

    fn lane(name: &str) -> SampleIdentity {
        SampleIdentity::File(format!("{name}.wav"))
    }

    /// Two circles at 1000 and 1500 ms; the timing point's volume is 45.
    fn composer() -> Composer {
        let osu = "osu file format v14\n[General]\nSampleSet:Soft\nMode:0\n[Metadata]\nVersion:Test\n[TimingPoints]\n0,500,4,2,0,45,1,0\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n100,100,1500,1,0,0:0:0:0:\n";
        let file = OsuFile::read(osu.as_bytes().to_vec()).file;
        let files = vec!["kick.wav".to_owned(), "snare.wav".to_owned(), "tom.wav".to_owned()];
        let Decompiled::Done(mut hits) = decompile(&file, &files, &|| false, &mut |_, _| {}) else { panic!("fixture map") };
        hits.add_folder_samples(&files);
        let mut composer = Composer::new(hits);
        composer.tempo = TempoMap::new(vec![TimingSection { beat_length_ms: 500.0, ..TimingSection::DEFAULT }]);
        composer
    }

    fn hit(name: &str, time: f64) -> BatchHit {
        BatchHit { time, lane: lane(name), strength: 1.0, grid: Some(time) }
    }

    /// The volume of `name`'s hit at `time`, if there is one.
    fn volume_at(c: &Composer, name: &str, time: f64) -> Option<i32> {
        let lane = lane(name);
        c.hitsounds().moments().iter().find(|m| m.time().ms() == time && m.has_hit(&lane)).map(|m| m.hit_volume(&lane))
    }

    #[test]
    fn velocity_maps_to_volume_in_percent() {
        assert_eq!(Composer::velocity_volume(64), 50);
        assert_eq!(Composer::velocity_volume(127), 100);
        assert_eq!(Composer::velocity_volume(0), 0);
        assert_eq!(Composer::velocity_volume(255), 100);
    }

    /// R-MIDI-VELOCITY: each hit gets its own volume, on an object and on a new moment, in one undo
    /// step; `None` keeps the default; undo takes it all back.
    #[test]
    fn batch_volumes_set_each_hit_and_undo_restores() {
        let mut c = composer();
        let hits = [hit("kick", 1000.0), hit("snare", 2000.0), hit("tom", 1500.0), hit("kick", 2500.0)];
        let volumes = [Some(Composer::velocity_volume(64)), Some(Composer::velocity_volume(127)), None, Some(1)];
        let report = c.add_batch_with_volumes("Import MIDI", &hits, &BatchOptions::default(), &volumes).unwrap();
        assert_eq!(report.counts.added, 4);
        assert_eq!(volume_at(&c, "kick", 1000.0), Some(50), "velocity 64 on an object");
        assert_eq!(volume_at(&c, "snare", 2000.0), Some(100), "velocity 127 on a new moment");
        assert_eq!(volume_at(&c, "tom", 1500.0), Some(45), "no volume: the object's own");
        assert_eq!(volume_at(&c, "kick", 2500.0), Some(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR), "kept at the saved floor");
        c.undo();
        assert_eq!((volume_at(&c, "kick", 1000.0), volume_at(&c, "snare", 2000.0), volume_at(&c, "tom", 1500.0)), (None, None, None));
        assert!(c.hitsounds().moments().iter().all(|m| m.time().ms() < 1600.0), "the new moments are gone");
    }

    /// The plain batch (switch off) keeps today's volumes: new moments at the insert volume.
    #[test]
    fn no_volumes_keep_the_default() {
        let mut c = composer();
        c.add_batch("Import MIDI", &[hit("kick", 1000.0), hit("snare", 2000.0)], &BatchOptions::default()).unwrap();
        assert_eq!(volume_at(&c, "kick", 1000.0), Some(45));
        assert_eq!(volume_at(&c, "snare", 2000.0), Some(c.insert_volume));
    }
}
