//! Repeat…: where the copies of the selected hits go. The preview and the edit read one plan, so
//! what the dialog shows is what Repeat adds.

use crate::workflows::Destinations;
use crate::{Composer, HitKey, default_mode};
use dawsu_editor::tempo::{SnapSpacing, TempoMap, TimingSection};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::model::DrumStrike;
use dawsu_hitsounding::{Hitsounds, MomentId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::convert::Infallible;

pub const MAX_REPEAT_COPIES: u32 = 64;
pub const MAX_REPEAT_GAP: u32 = 1_024;
/// Copied hits (selected hits times copies) the preview still counts. It runs on the UI thread.
pub const MAX_PREVIEW_HITS: usize = 4_096;

/// A copy lands on the object within this distance, as other edits do.
const OBJECT_TOLERANCE_MS: f64 = 5.0;
/// Two hits closer than this are the same time with another rounding.
const SAME_TIME_MS: f64 = 1e-3;
/// Objects and red lines stand on whole milliseconds, so up to this far from their grid line.
const ROUNDING_MS: f64 = 2.0;

/// What Repeat adds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepeatCounts {
    pub added: usize,
    /// Hitnormals Default mode puts under added whistles, finishes and claps that have none.
    pub hitnormals: usize,
    /// Copies left out because their hit is already there, from before or from another copy.
    pub skipped: usize,
}

/// Where the copies go, on the object where there is one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeatPreview {
    pub first_ms: f64,
    /// The last hit of the last copy.
    pub last_ms: f64,
    /// `None` with more than [`MAX_PREVIEW_HITS`] copied hits.
    pub counts: Option<RepeatCounts>,
}

/// The gap the dialog opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepeatSuggestion {
    pub gap_steps: u32,
    /// The bars this gap is long; `None` when the selection has no clear length in bars.
    pub bars: Option<u32>,
}

/// A bar position as the editor shows it: the bar, the beat in it, how far into the beat, and the
/// meter there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarPosition {
    pub bar: i64,
    pub beat: u32,
    pub beat_fraction: f64,
    pub meter: (u32, u32),
}

/// The grid lines of a tempo map, numbered through its red lines. A time between two lines has the
/// fraction of the way as its decimals, so whole steps keep a hit's place between the lines.
struct GridLines(Vec<GridSection>);

struct GridSection {
    start: f64,
    step: f64,
    /// The number of the line at `start`, and the number of lines up to the next red line.
    first: f64,
    lines: f64,
}

impl GridLines {
    fn new(tempo: &TempoMap, spacing: SnapSpacing) -> Self {
        let sections = if tempo.sections().is_empty() { &[TimingSection::DEFAULT][..] } else { tempo.sections() };
        let mut grid: Vec<GridSection> = Vec::new();
        let mut end = f64::INFINITY;
        for section in sections.iter().rev() {
            let (start, step) = (section.start.ms(), spacing.step_ms(section.beat_length_ms));
            // A line just before the next red line is that red line, a rounding away.
            let lines = ((end - start - ROUNDING_MS.min(step / 4.0)) / step).ceil();
            if step > 0.0 && lines > 0.0 {
                grid.push(GridSection { start, step, first: 0.0, lines });
                end = start;
            }
        }
        grid.reverse();
        let mut first = 0.0;
        for section in &mut grid {
            section.first = first;
            first += section.lines;
        }
        Self(grid)
    }

    /// The lines around line `line` + `fraction`, and the time there.
    fn between(&self, index: usize, line: f64, fraction: f64) -> f64 {
        let section = &self.0[index];
        let left = section.start + line * section.step;
        left + fraction * (self.line_after(index, line) - left)
    }

    fn line_after(&self, index: usize, line: f64) -> f64 {
        let section = &self.0[index];
        match self.0.get(index + 1) {
            Some(next) if line + 1.0 >= section.lines => next.start,
            _ => section.start + (line + 1.0) * section.step,
        }
    }

    fn position(&self, time: f64) -> f64 {
        let index = self.0.partition_point(|section| section.start <= time).saturating_sub(1);
        let Some(section) = self.0.get(index) else { return 0.0 };
        let line = ((time - section.start) / section.step).floor().min(section.lines - 1.0);
        let left = section.start + line * section.step;
        section.first + line + (time - left) / (self.line_after(index, line) - left)
    }

    fn time(&self, position: f64) -> f64 {
        let line = position.floor();
        let index = self.0.partition_point(|section| section.first <= line).saturating_sub(1);
        self.0.get(index).map_or(0.0, |section| self.between(index, line - section.first, position - line))
    }
}

struct Original {
    time: f64,
    lane: SampleIdentity,
    volume: i32,
    color: Option<String>,
    strike: Option<DrumStrike>,
}

struct Placed {
    moment: usize,
    lane: SampleIdentity,
    volume: i32,
    /// The selected hit it copies; `None` for a hitnormal Default mode adds.
    original: Option<usize>,
}

/// Every hit and moment Repeat adds. Moments that are not in the map yet are numbered after it.
struct RepeatPlan {
    originals: Vec<Original>,
    moments: Vec<(f64, i32)>,
    placed: Vec<Placed>,
    preview: RepeatPreview,
}

impl Composer {
    /// The selected hits, and how far each copy moves.
    fn repeat_source(&self, copies: u32, gap_steps: u32) -> Option<(Vec<Original>, Vec<f64>)> {
        if !(1..=MAX_REPEAT_COPIES).contains(&copies) || !(1..=MAX_REPEAT_GAP).contains(&gap_steps) {
            return None;
        }
        let originals: Vec<_> = self
            .selected_keys_in_order()
            .into_iter()
            .filter_map(|key| {
                let moment = self.hitsounds().moments().get(key.moment).filter(|moment| moment.has_hit(&key.lane))?;
                Some(Original {
                    time: moment.time().ms(),
                    volume: moment.hit_volume(&key.lane),
                    color: moment.hit_color(&key.lane).map(str::to_owned),
                    strike: moment.strike(&key.lane).cloned(),
                    lane: key.lane,
                })
            })
            .collect();
        let first = originals.iter().map(|hit| hit.time).reduce(f64::min)?;
        let grid = GridLines::new(&self.tempo, self.spacing);
        let start = grid.position(first);
        // The whole copy moves as far as its first hit, so its own timing stays.
        let shifts = (1..=copies).map(|copy| grid.time(start + f64::from(copy) * f64::from(gap_steps)) - first).collect();
        Some((originals, shifts))
    }

    fn repeat_plan(&self, copies: u32, gap_steps: u32) -> Option<RepeatPlan> {
        let (originals, shifts) = self.repeat_source(copies, gap_steps)?;
        let hits = self.hitsounds();
        let mut places = Destinations::new(hits, self.default_hitsound_mode);
        let mut preview = ends(&originals, &shifts, hits, &places)?;
        let mut added = Additions { hits, default_mode: self.default_hitsound_mode, by_moment: HashMap::new(), placed: Vec::new() };
        let (mut moments, mut counts) = (Vec::new(), RepeatCounts::default());
        for shift in &shifts {
            for (index, hit) in originals.iter().enumerate() {
                let time = (hit.time + shift).max(0.0);
                let moment = places.find(time, OBJECT_TOLERANCE_MS, SAME_TIME_MS).unwrap_or_else(|| {
                    let id = MomentId(hits.moments().len() + moments.len());
                    moments.push((time, hit.volume));
                    places.remember(time, id);
                    id
                });
                if added.copy(moment.0, index, hit) {
                    counts.added += 1;
                } else {
                    counts.skipped += 1;
                }
            }
        }
        counts.hitnormals = added.hitnormals();
        preview.counts = Some(counts);
        let placed = added.placed;
        Some(RepeatPlan { originals, moments, placed, preview })
    }

    /// What [`Self::repeat_selected`] would do now. `None` without a selection or outside the limits.
    pub fn repeat_preview(&self, copies: u32, gap_steps: u32) -> Option<RepeatPreview> {
        if self.selected.items().len().saturating_mul(copies as usize) <= MAX_PREVIEW_HITS {
            return self.repeat_plan(copies, gap_steps).map(|plan| plan.preview);
        }
        let (originals, shifts) = self.repeat_source(copies, gap_steps)?;
        ends(&originals, &shifts, self.hitsounds(), &Destinations::new(self.hitsounds(), self.default_hitsound_mode))
    }

    /// Copies the selected hits `copies` times, each `gap_steps` snap steps after the one before, and
    /// selects the hits it added. Hits that are there stay as they are. Without a new hit nothing
    /// changes: not the selection, not Undo or Redo.
    pub fn repeat_selected(&mut self, copies: u32, gap_steps: u32) -> bool {
        self.repeat_with_report(copies, gap_steps).and_then(|p| p.counts).is_some_and(|counts| counts.added > 0)
    }

    /// Also returns the placement counts so the caller can distinguish overlaps from invalid input.
    pub fn repeat_with_report(&mut self, copies: u32, gap_steps: u32) -> Option<RepeatPreview> {
        let plan = self.repeat_plan(copies, gap_steps)?;
        if plan.placed.is_empty() {
            return Some(plan.preview);
        }
        let default_mode = self.default_hitsound_mode;
        self.move_stroke = None;
        let _ = self.history.apply("Repeat hits", true, |hits| {
            for (time, volume) in &plan.moments {
                hits.add_moment(SongTime::from_ms(*time), *volume);
            }
            for placed in &plan.placed {
                place(hits, placed, placed.original.map(|index| &plan.originals[index]), default_mode);
            }
            Ok::<_, Infallible>(())
        });
        let lanes: BTreeSet<_> = plan.placed.iter().map(|placed| placed.lane.clone()).collect();
        self.add_edit_lanes(lanes.into_iter().collect());
        self.selected
            .replace(plan.placed.into_iter().filter(|placed| placed.original.is_some()).map(|placed| HitKey { moment: placed.moment, lane: placed.lane }));
        Some(plan.preview)
    }

    /// The snap steps that put the first copy right behind the selection.
    pub fn repeat_gap(&self) -> Option<u32> {
        let (_, _, steps) = self.selection_steps()?;
        Some(steps_after(&steps))
    }

    /// The grid, the place of the first selected hit on it, and how many steps after it each hit is.
    fn selection_steps(&self) -> Option<(GridLines, f64, Vec<f64>)> {
        let moments = self.hitsounds().moments();
        let times: Vec<_> = self.selected.items().iter().filter_map(|key| moments.get(key.moment)).map(|moment| moment.time().ms()).collect();
        let first = times.iter().copied().reduce(f64::min)?;
        let grid = GridLines::new(&self.tempo, self.spacing);
        let start = grid.position(first);
        let steps = times.into_iter().map(|time| grid.position(time) - start).collect();
        Some((grid, start, steps))
    }

    /// Whole bars when the selection fills them and the bars go on the same way up to the first
    /// copy, by the bars the editor shows (`bar_at`). Otherwise the steps right behind it.
    pub fn suggest_repeat(&self, bar_at: impl Fn(SongTime) -> BarPosition) -> Option<RepeatSuggestion> {
        let (grid, start, steps) = self.selection_steps()?;
        let bars = self.whole_bars(&grid, start, &steps, bar_at);
        Some(bars.map_or_else(
            || RepeatSuggestion { gap_steps: steps_after(&steps), bars: None },
            |(gap_steps, bars)| RepeatSuggestion { gap_steps, bars: Some(bars) },
        ))
    }

    fn whole_bars(&self, grid: &GridLines, start: f64, steps: &[f64], bar_at: impl Fn(SongTime) -> BarPosition) -> Option<(u32, u32)> {
        let step_ms = self.spacing.step_ms(self.tempo.beat_length_at(SongTime::from_ms(grid.time(start))));
        let rounding = ROUNDING_MS.min(step_ms / 4.0);
        // An object just before its line belongs to the bar of that line.
        let bar = |position: f64| bar_at(SongTime::from_ms(grid.time(position) + rounding));
        let from = bar(start);
        let beat = 4.0 / f64::from(from.meter.1) * f64::from(self.spacing.divisions()) / f64::from(self.spacing.beats());
        let (length, slack) = (beat * f64::from(from.meter.0), rounding / step_ms);
        let last = steps.iter().copied().fold(0.0, f64::max);
        let count = ((last + slack) / length).floor() + 1.0;
        let gap = count * length;
        let whole = (gap - gap.round()).abs() < 1e-6 && gap.round() <= f64::from(MAX_REPEAT_GAP);
        // Each bar needs a hit, and less than a bar only counts as one when it reaches the last beat.
        if !whole || count > steps.len() as f64 || (count == 1.0 && (steps.len() < 2 || last + slack + beat < length)) {
            return None;
        }
        let mut filled = vec![false; count as usize];
        for step in steps {
            filled[((step + slack) / length).floor().max(0.0) as usize] = true;
        }
        let same_place = |i: u32| {
            let there = bar(start + f64::from(i) * length);
            there.bar == from.bar + i64::from(i)
                && there.beat == from.beat
                && there.meter == from.meter
                && (there.beat_fraction - from.beat_fraction).abs() < 0.05
        };
        (filled.into_iter().all(|bar| bar) && (1..=count as u32).all(same_place)).then_some((gap.round() as u32, count as u32))
    }
}

fn steps_after(steps: &[f64]) -> u32 {
    let last = steps.iter().copied().fold(0.0, f64::max);
    ((last + 0.5).ceil() as u32).clamp(1, MAX_REPEAT_GAP)
}

/// Where the first copy starts and the last one ends.
fn ends(originals: &[Original], shifts: &[f64], hits: &Hitsounds, places: &Destinations) -> Option<RepeatPreview> {
    let times = || originals.iter().map(|hit| hit.time);
    let lands = |time: f64| places.find(time, OBJECT_TOLERANCE_MS, SAME_TIME_MS).map_or(time, |id| hits.moment(id).time().ms());
    Some(RepeatPreview {
        first_ms: lands((times().reduce(f64::min)? + shifts.first()?).max(0.0)),
        last_ms: lands((times().reduce(f64::max)? + shifts.last()?).max(0.0)),
        counts: None,
    })
}

/// The hits planned so far, on top of the ones in the map.
struct Additions<'a> {
    hits: &'a Hitsounds,
    default_mode: bool,
    by_moment: PlacedAt,
    placed: Vec<Placed>,
}

type PlacedAt = HashMap<usize, Vec<usize>>;

impl Additions<'_> {
    /// Each hit at `moment`, in the map or planned, with its volume.
    fn at(&self, moment: usize) -> impl Iterator<Item = (&SampleIdentity, i32)> {
        let there = self.hits.moments().get(moment).into_iter().flat_map(|m| m.hits().map(|lane| (lane, m.hit_volume(lane))));
        let planned = self.by_moment.get(&moment).into_iter().flatten().map(|&index| (&self.placed[index].lane, self.placed[index].volume));
        there.chain(planned)
    }

    fn push(&mut self, placed: Placed) {
        self.by_moment.entry(placed.moment).or_default().push(self.placed.len());
        self.placed.push(placed);
    }

    /// Plans one copy; false when its hit is already there.
    fn copy(&mut self, moment: usize, original: usize, hit: &Original) -> bool {
        let skin = self.default_mode.then(|| skin_hit(self.hits, &hit.lane)).flatten();
        let Some((set, role)) = skin else {
            if self.at(moment).any(|(lane, _)| *lane == hit.lane) {
                return false;
            }
            self.push(Placed { moment, lane: hit.lane.clone(), volume: hit.volume, original: Some(original) });
            return true;
        };
        // Default mode: one hitnormal, one set for the additions and one volume. What is there decides.
        let (mut bank, mut volume) = (set, None);
        for (lane, there) in self.at(moment) {
            let Some((other_set, other)) = skin_hit(self.hits, lane) else { continue };
            if other == role {
                return false;
            }
            volume.get_or_insert(there);
            if other != Hitsound::Normal && role != Hitsound::Normal {
                bank = other_set;
            }
        }
        let volume = volume.unwrap_or_else(|| hit.volume.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100));
        self.push(Placed { moment, lane: default_mode::canonical_default_lane(bank, role), volume, original: Some(original) });
        true
    }

    /// Default mode: puts a hitnormal under planned additions that have none. Returns how many.
    fn hitnormals(&mut self) -> usize {
        if !self.default_mode {
            return 0;
        }
        let mut missing = BTreeMap::new();
        for placed in &self.placed {
            if let Some((set, _)) = skin_hit(self.hits, &placed.lane) {
                missing.entry(placed.moment).or_insert((set, placed.volume));
            }
        }
        missing.retain(|&moment, _| !self.at(moment).any(|(lane, _)| matches!(skin_hit(self.hits, lane), Some((_, Hitsound::Normal)))));
        let count = missing.len();
        for (moment, (set, volume)) in missing {
            self.push(Placed { moment, lane: default_mode::canonical_default_lane(set, Hitsound::Normal), volume, original: None });
        }
        count
    }
}

/// The set and sound of a hit Default mode keeps in order.
fn skin_hit(hits: &Hitsounds, lane: &SampleIdentity) -> Option<(SampleSet, Hitsound)> {
    match lane {
        SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } if default_mode::is_default_skin_lane(hits, lane) => Some((*set, *role)),
        _ => None,
    }
}

fn place(hits: &mut Hitsounds, placed: &Placed, original: Option<&Original>, default_mode: bool) {
    let id = MomentId(placed.moment);
    if default_mode && default_mode::is_default_skin_lane(hits, &placed.lane) {
        // The first skin hit of a moment sets its volume; the hits on other lanes keep theirs.
        default_mode::prepare_skin_volume(hits, id, placed.volume);
    }
    hits.add_hit_with_volume_and_color(id, placed.lane.clone(), placed.volume, original.and_then(|hit| hit.color.as_deref()));
    if let Some(strike) = original.and_then(|hit| hit.strike.clone()) {
        hits.set_strike(id, &placed.lane, strike);
    }
}
