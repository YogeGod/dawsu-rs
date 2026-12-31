//! A cycle Export may change sounds only between its two markers, and only in the chosen
//! difficulties. This check compares what osu! plays now with what it would play after the write:
//! hits, slider bodies, ticks, timed sounds and the bytes of every file they find. It reads the
//! mapset, so it runs on the workers that plan and write.

use super::{PlannedFile, WritePlan, difficulty_label};
use crate::mixes::StagedMix;
use crate::pending::{Pending, listing};
use crate::{lane_name, played};
use dawsu_foundation::{SampleIdentity, Sound, digest::sha256_hex};
use dawsu_hitsounding::copy::range::{Section as Range, body_in_range, in_range};
use dawsu_hitsounding::rules::{Answer, ClientRules, Plays, Sample, answer_for, played_volume};
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, Moment, cue_list, decompile, listen};
use dawsu_osu_format::{FolderIndex, OsuFile, StoryboardSample, path_on_disk};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// The end of a slider is computed, so it can miss a marker by a hair (as in `copy::range`).
const EPS: f64 = 1e-6;

fn is_outside(range: Option<Range>, ms: f64) -> bool {
    range.is_none_or(|range| !in_range(range, ms))
}

/// The hits of a difficulty, or `None` for taiko and mania, whose hits dawsu! does not follow.
fn hits_of(file: &OsuFile, files: &[String]) -> Option<Hitsounds> {
    match decompile(file, files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => Some(hits),
        Decompiled::UnsupportedMode { .. } | Decompiled::Cancelled => None,
    }
}

fn file_name(path: &Path) -> Result<&str, String> {
    path.file_name().and_then(|name| name.to_str()).ok_or_else(|| "Invalid file name.".into())
}

/// The difficulties of the mapset, by their names in its folder.
fn difficulties(files: &[String]) -> impl Iterator<Item = &String> {
    files.iter().filter(|name| !name.contains('/') && name.to_ascii_lowercase().ends_with(".osu"))
}

fn read(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path_on_disk(root, name)).map_err(|error| format!("Could not check {name}: {error}"))
}

/// One sound as osu! plays it. `sample` is a file of the mapset or a sound of the skin.
#[derive(Clone, Debug)]
struct Heard {
    sample: SampleIdentity,
    gain: f64,
    volume: i32,
}

/// A part of a slide or of a slider whistle, cut at the markers.
#[derive(Debug)]
struct Slide {
    from: f64,
    to: f64,
    sound: Heard,
}

fn heard(hits: &Hitsounds, lane: &SampleIdentity, volume: i32) -> Heard {
    let sample = hits.lane(lane).map_or_else(|| lane.clone(), |lane| lane.plays_as());
    Heard { sample, gain: listen::gain(lane, volume), volume: played_volume(volume) }
}

fn heard_at(hits: &Hitsounds, moment: &Moment) -> Vec<Heard> {
    moment.hits().map(|lane| heard(hits, lane, moment.hit_volume(lane))).collect()
}

fn slides(hits: &Hitsounds, range: Option<Range>) -> Vec<Slide> {
    let mut slides = Vec::new();
    for cue in cue_list(hits, &[], &[]) {
        let Some(end) = cue.loop_end() else { continue };
        let (from, to) = (cue.time().ms(), end.ms());
        let outside = match range {
            Some((start, end)) => vec![(from, to.min(start)), (from.max(end), to)],
            None => vec![(from, to)],
        };
        let parts = outside.into_iter().filter(|(from, to)| to - from > EPS);
        slides.extend(parts.map(|(from, to)| Slide { from, to, sound: Heard { sample: cue.sample().clone(), gain: cue.gain(), volume: 0 } }));
    }
    slides
}

/// The mapset folder now and after the write.
struct Folder<'a> {
    root: &'a Path,
    before: Vec<String>,
    after: Vec<String>,
    /// The files of the plan, by lowercase name.
    staged: HashMap<String, &'a StagedMix>,
    /// The digests of the files read so far, by lowercase name.
    digests: RefCell<HashMap<String, String>>,
    /// The new sounds of the open difficulty that its Save has not written yet, by lowercase name.
    unsaved: BTreeSet<String>,
}

impl<'a> Folder<'a> {
    /// The folder after a write of `pending`, the mixes of `plan` and `held`.
    fn read(plan: &'a WritePlan, pending: &'a [StagedMix], held: &'a [StagedMix]) -> Result<Self, String> {
        let root = plan.source.parent().ok_or("Missing mapset folder")?;
        let before = listing(root, &Pending::default())?;
        let mut present: BTreeSet<String> = before.iter().map(|name| name.to_lowercase()).collect();
        let (mut after, mut staged) = (before.clone(), HashMap::new());
        for mix in pending.iter().chain(&plan.mixes).chain(held) {
            let name = file_name(&mix.path)?;
            if present.insert(name.to_lowercase()) {
                after.push(name.to_owned());
            }
            staged.insert(name.to_lowercase(), mix);
        }
        after.sort();
        let unsaved = pending.iter().map(|mix| Ok(file_name(&mix.path)?.to_lowercase())).collect::<Result<_, String>>()?;
        Ok(Self { root, before, after, staged, digests: RefCell::default(), unsaved })
    }

    fn is_unchanged(&self) -> bool {
        self.staged.values().all(|mix| mix.is_reused())
    }

    fn on_disk(&self, name: &str) -> Result<String, String> {
        let lower = name.to_lowercase();
        if let Some(digest) = self.digests.borrow().get(&lower) {
            return Ok(digest.clone());
        }
        let digest = sha256_hex(&read(self.root, name)?);
        self.digests.borrow_mut().insert(lower, digest.clone());
        Ok(digest)
    }

    /// Whether the file `was` now holds the same sound as the file `is` after the write.
    fn same_file(&self, was: &str, is: &str) -> Result<bool, String> {
        let staged = self.staged.get(&is.to_lowercase());
        if staged.is_none() && was.eq_ignore_ascii_case(is) {
            return Ok(true);
        }
        Ok(self.on_disk(was)? == staged.map_or_else(|| self.on_disk(is), |mix| Ok(mix.digest()))?)
    }

    fn same(&self, was: &Heard, is: &Heard) -> Result<bool, String> {
        if was.volume != is.volume || was.gain != is.gain {
            return Ok(false);
        }
        match (&was.sample, &is.sample) {
            (SampleIdentity::File(was), SampleIdentity::File(is)) => self.same_file(was, is),
            (was, is) => Ok(was == is),
        }
    }

    /// The first of `is` that has no partner in `was`, or else of `was` without one in `is`.
    fn first_change<'t, T>(&self, was: &'t [T], is: &'t [T], same: impl Fn(&T, &T) -> Result<bool, String>) -> Result<Option<&'t T>, String> {
        let mut left: VecDeque<&T> = was.iter().collect();
        for new in is {
            let mut partner = None;
            for (at, old) in left.iter().enumerate() {
                if same(old, new)? {
                    partner = Some(at);
                    break;
                }
            }
            match partner {
                Some(at) => left.remove(at),
                None => return Ok(Some(new)),
            };
        }
        Ok(left.pop_front())
    }

    /// Why the write stops: `sound` of `difficulty` changes at `ms`.
    fn refusal(&self, difficulty: &str, ms: f64, sound: Option<&SampleIdentity>) -> String {
        let staged = sound.and_then(|sound| match sound {
            SampleIdentity::File(name) => self.staged.get_key_value(&name.to_lowercase()).map(|(lower, mix)| (name, lower, mix)),
            SampleIdentity::Standard { .. } => None,
        });
        let place = format!("{difficulty} at {ms:.0} ms, outside the cycle range");
        match staged {
            Some((name, lower, _)) if self.unsaved.contains(lower) => {
                format!(
                    "{name} has a new sound that is not saved yet, and it would also change {place}. Save the open difficulty first, then export the cycle range. Nothing was written."
                )
            }
            Some((name, _, mix)) if mix.default_copy.is_some() => {
                format!("{name} would also change {place}. Leave it out under Default sound copies. Nothing was written.")
            }
            Some((name, ..)) => format!("{name} would also change {place}. Nothing was written."),
            None => {
                let sound = sound.map(|sound| format!(" ({})", lane_name(sound))).unwrap_or_default();
                format!("The export would change the sound{sound} of {place}. Nothing was written.")
            }
        }
    }

    /// Compares the sounds of one difficulty outside `range`, or all of them without one.
    fn check(&self, was: &OsuFile, is: &OsuFile, path: &Path, range: Option<Range>, storyboards: &[OsuFile]) -> Result<(), String> {
        let label = difficulty_label(was, path);
        self.check_timed(was, is, &label, range, storyboards)?;
        let (Some(old), Some(new)) = (hits_of(was, &self.before), hits_of(is, &self.after)) else {
            return self.check_names(was, is, &label);
        };
        let moved = |ms: f64| format!("The export would move a hit of {label} at {ms:.0} ms. Nothing was written.");
        if old.moments().len() != new.moments().len() || old.bodies().len() != new.bodies().len() {
            return Err(format!("The export would change the objects of {label}. Nothing was written."));
        }
        for (a, b) in old.moments().iter().zip(new.moments()) {
            let ms = a.time().ms();
            if ms != b.time().ms() {
                return Err(moved(ms));
            }
            if is_outside(range, ms)
                && let Some(sound) = self.first_change(&heard_at(&old, a), &heard_at(&new, b), |a, b| self.same(a, b))?
            {
                return Err(self.refusal(&label, ms, Some(&sound.sample)));
            }
        }
        for (a, b) in old.bodies().iter().zip(new.bodies()) {
            if (a.start(), a.end(), a.ticks()) != (b.start(), b.end(), b.ticks()) {
                return Err(moved(a.start().ms()));
            }
            for ((at, was, before), (_, is, after)) in a.tick_events().zip(b.tick_events()).filter(|((at, ..), _)| is_outside(range, at.ms())) {
                let sound = heard(&new, is, after);
                if !self.same(&heard(&old, was, before), &sound)? {
                    return Err(self.refusal(&label, at.ms(), Some(&sound.sample)));
                }
            }
        }
        let near = |a: f64, b: f64| (a - b).abs() <= EPS;
        let changed = self
            .first_change(&slides(&old, range), &slides(&new, range), |a, b| Ok(near(a.from, b.from) && near(a.to, b.to) && self.same(&a.sound, &b.sound)?))?
            .map(|slide| self.refusal(&label, slide.from, Some(&slide.sound.sample)));
        if let Some(error) = changed {
            return Err(error);
        }
        self.check_lazer(was, is, &label, range)
    }

    // Decompile follows Stable. Lazer can layer additions over a named circle and looks up
    // slider ticks differently, so compare its resolved samples independently.
    fn check_lazer(&self, was: &OsuFile, is: &OsuFile, label: &str, range: Option<Range>) -> Result<(), String> {
        let old = answer_for(was, &self.before, ClientRules::Lazer);
        let new = answer_for(is, &self.after, ClientRules::Lazer);
        let changed = || format!("The export would change the objects of {label}. Nothing was written.");
        let (Answer::Objects(old), Answer::Objects(new)) = (old, new) else { return Err(changed()) };
        if old.len() != new.len() {
            return Err(changed());
        }
        let check = |ms: f64, before: &[Sample], after: &[Sample]| {
            let sound = self.first_change(before, after, |a, b| {
                // Role and named-file status determine loudness at a given played volume.
                if a.played_volume != b.played_volume || a.lazer.name != b.lazer.name || a.lazer.filename.is_some() != b.lazer.filename.is_some() {
                    return Ok(false);
                }
                match (&a.plays, &b.plays) {
                    (Plays::BeatmapFile(a), Plays::BeatmapFile(b)) => self.same_file(a, b),
                    (a, b) => Ok(a == b),
                }
            })?;
            if let Some(sample) = sound {
                let file = match &sample.plays {
                    Plays::BeatmapFile(name) => Some(SampleIdentity::File(name.clone())),
                    Plays::Skin { .. } => None,
                };
                return Err(self.refusal(label, ms, file.as_ref()));
            }
            Ok(())
        };
        for (a, b) in old.iter().zip(&new) {
            if (a.kind, a.start_time, a.end_time) != (b.kind, b.start_time, b.end_time) {
                return Err(changed());
            }
            let end = a.end_time.unwrap_or(a.start_time);
            if let (Some(left), Some(right)) = (&a.slider, &b.slider) {
                if left.parts.len() != right.parts.len() {
                    return Err(changed());
                }
                for (x, y) in left.parts.iter().zip(&right.parts) {
                    if (x.kind, x.time) != (y.kind, y.time) {
                        return Err(changed());
                    }
                    if is_outside(range, x.time) {
                        check(x.time, &x.samples, &y.samples)?;
                    }
                }
                if is_outside(range, end) {
                    check(end, &left.tail_samples, &right.tail_samples)?;
                }
                if is_outside(range, a.start_time) {
                    check(a.start_time, &left.sliding_samples, &right.sliding_samples)?;
                } else if let Some((_, stop)) = range
                    && end > stop + EPS
                {
                    check(stop, &left.sliding_samples, &right.sliding_samples)?;
                }
            } else if is_outside(range, end) {
                check(end, &a.samples, &b.samples)?;
            }
        }
        Ok(())
    }

    /// Taiko and mania: no file that the difficulty can play may change.
    fn check_names(&self, was: &OsuFile, is: &OsuFile, label: &str) -> Result<(), String> {
        let (old, new) = (played::played(was, &self.before), played::played(is, &self.after));
        let written = |name: &&String| self.staged.get(&name.to_lowercase()).is_some_and(|mix| !mix.is_reused());
        match new.iter().find(written).or_else(|| old.symmetric_difference(&new).next()) {
            Some(name) => Err(format!("{name} would also change {label}, which is not part of this cycle export. Nothing was written.")),
            None => Ok(()),
        }
    }

    /// The timed sounds of the difficulty itself and of the storyboards that it shares.
    fn check_timed(&self, was: &OsuFile, is: &OsuFile, label: &str, range: Option<Range>, storyboards: &[OsuFile]) -> Result<(), String> {
        let shared: Vec<_> = storyboards.iter().flat_map(|storyboard| storyboard.storyboard_samples_after(was)).collect();
        let timed = |file: &OsuFile| -> Vec<StoryboardSample> {
            file.storyboard_samples().into_iter().chain(shared.iter().cloned()).filter(|event| is_outside(range, event.time)).collect()
        };
        let (old, new) = (timed(was), timed(is));
        if old.is_empty() && new.is_empty() {
            return Ok(());
        }
        let (before, after) = (FolderIndex::new(&self.before), FolderIndex::new(&self.after));
        let changed = self.first_change(&old, &new, |a, b| {
            if a.time != b.time || a.volume != b.volume || a.layer != b.layer {
                return Ok(false);
            }
            match (timed_file(&before, &a.path), timed_file(&after, &b.path)) {
                (Some(was), Some(is)) => self.same_file(was, is),
                (None, None) => Ok(a.path.eq_ignore_ascii_case(&b.path)),
                _ => Ok(false),
            }
        })?;
        changed.map_or(Ok(()), |event| {
            let sound = SampleIdentity::File(timed_file(&after, &event.path).unwrap_or(&event.path).to_owned());
            Err(self.refusal(label, event.time, Some(&sound)))
        })
    }
}

/// The file that a timed sound plays: osu! also finds it with another ending.
fn timed_file<'f>(folder: &FolderIndex<'f>, path: &str) -> Option<&'f str> {
    let stem = path.rsplit_once('.').filter(|(_, ending)| !ending.contains('/')).map_or(path, |(stem, _)| stem);
    folder.find(path).or_else(|| ["wav", "mp3", "ogg"].iter().find_map(|ending| folder.find(&format!("{stem}.{ending}"))))
}

impl WritePlan {
    /// Refuses a cycle Export that would change a sound outside its range or in a difficulty that
    /// it does not write. `held` are the default copies that the mapper can still choose: the plan
    /// must be safe without them and with them. Any other plan passes.
    pub(crate) fn verify_cycle(&self, held: &[StagedMix]) -> Result<(), String> {
        let Some(range) = self.cycle else { return Ok(()) };
        self.check_cycle(range, &[])?;
        if held.is_empty() { Ok(()) } else { self.check_cycle(range, held) }
    }

    fn check_cycle(&self, range: Range, held: &[StagedMix]) -> Result<(), String> {
        let folder = Folder::read(self, &self.pending, held)?;
        let storyboards = folder.before.iter().filter(|name| !name.contains('/') && name.to_ascii_lowercase().ends_with(".osb"));
        let storyboards = storyboards.map(|name| Ok(OsuFile::from_bytes(read(folder.root, name)?))).collect::<Result<Vec<_>, String>>()?;
        let mut written = BTreeSet::new();
        for planned in &self.files {
            let name = file_name(&planned.path)?;
            let expected = planned.expected.as_ref().ok_or("A cycle export writes only into difficulties that are there already.")?;
            if &read(folder.root, name)? != expected {
                return Err(format!("{name} changed since the last check. Try again."));
            }
            written.insert(name.to_lowercase());
            let (was, is) = (OsuFile::from_bytes(expected.clone()), OsuFile::from_bytes(planned.file.bytes_to_write()));
            folder.check(&was, &is, &planned.path, Some(range), &storyboards)?;
        }
        if folder.is_unchanged() {
            return Ok(());
        }
        let open = file_name(&self.source)?;
        for name in difficulties(&folder.before).filter(|name| !written.contains(&name.to_lowercase())) {
            let file = OsuFile::from_bytes(read(folder.root, name)?);
            let path = Path::new(name);
            if name.eq_ignore_ascii_case(open) && !self.pending.is_empty() {
                // Only pending replacements may change the saved source inside the cycle.
                folder.check(&file, &file, path, Some(range), &storyboards)?;
                if !self.mixes.is_empty() || !held.is_empty() {
                    Folder::read(self, &[], held)?.check(&file, &file, path, None, &storyboards)?;
                }
            } else {
                folder.check(&file, &file, path, None, &storyboards)?;
            }
        }
        Ok(())
    }
}

/// The sample numbers where a hit that must not change plays the skin, because its file is not in
/// the mapset. A new file with such a number would change that hit, so the cycle takes another one.
pub(super) fn taken_numbers(root: &Path, targets: &[PathBuf], range: Range) -> Result<BTreeSet<u32>, String> {
    let files = listing(root, &Pending::default())?;
    let targets = targets.iter().map(|path| Ok(file_name(path)?.to_lowercase())).collect::<Result<BTreeSet<_>, String>>()?;
    let mut taken = BTreeSet::new();
    for name in difficulties(&files) {
        let range = targets.contains(&name.to_lowercase()).then_some(range);
        let Some(hits) = hits_of(&OsuFile::from_bytes(read(root, name)?), &files) else { continue };
        for lane in hits.moments().iter().filter(|moment| is_outside(range, moment.time().ms())).flat_map(Moment::hits) {
            if let SampleIdentity::Standard { sound: Sound::Hit(_), index, .. } = lane
                && index.get() > 1
                && hits.lane(lane).is_some_and(|lane| lane.source == LaneSource::Skin)
            {
                taken.insert(index.get());
            }
        }
    }
    Ok(taken)
}

/// `original` without the numbers in `taken`: the mixer looks there for earlier files to use again.
pub(super) fn without_numbers(original: &OsuFile, taken: &BTreeSet<u32>) -> Vec<u8> {
    let is_taken = |index: i32| u32::try_from(index).is_ok_and(|index| taken.contains(&index));
    let mut file = original.clone();
    for object in original.hit_objects().iter().filter(|object| object.hit_sample().is_some_and(|sample| is_taken(sample.index))) {
        let _ = file.remove_hit_object(object.line());
    }
    for point in original.timing_points().iter().filter(|point| point.sample_index().is_some_and(is_taken)) {
        let _ = file.set_field(point.line(), 4, "0");
    }
    file.to_bytes()
}

/// The files, by lowercase name, that the hits of `planned` play in the range. A sound that crosses
/// a marker does not count: it keeps the file it has.
pub(super) fn files_inside(planned: &[PlannedFile], files: &[String], range: Range) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for hits in planned.iter().filter_map(|planned| hits_of(&planned.file, files)) {
        let moments = hits.moments().iter().filter(|moment| in_range(range, moment.time().ms())).flat_map(|moment| moment.hits().cloned());
        let bodies = hits.bodies().iter().filter(|body| body_in_range(range, body));
        let ticks = hits.bodies().iter().flat_map(|body| body.tick_events()).filter(|(at, ..)| in_range(range, at.ms())).map(|(_, lane, _)| lane.clone());
        for lane in moments.chain(bodies.flat_map(|body| body.playable_lanes())).chain(ticks) {
            if let Some(LaneSource::File(name)) = hits.lane(&lane).map(|lane| &lane.source) {
                names.insert(name.to_lowercase());
            }
        }
    }
    names
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/output/cycle/tests.rs"]
mod tests;
