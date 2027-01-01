//! Only the hitsounds of a project's difficulty, on the difficulty as osu! has it.

use super::plan::Folder;
use super::{CANCELLED, Cancel};
use crate::mixes::StagedMix;
use crate::output::{self, CopyTarget, Source};
use crate::tick_sounds::{put_tick_sound, tick_times};
use dawsu_hitsounding::copy::own_changes::OwnChanges;
use dawsu_hitsounding::copy::{CopyMode, CopyOptions};
use dawsu_hitsounding::index_packing::AdditionOnlyNormal;
use dawsu_hitsounding::tick_render::{TickSound, remove_tick_pair, tick_pairs_at};
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::{OsuFile, StoryboardSample};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

pub(super) struct Copied {
    pub(super) file: OsuFile,
    pub(super) no_object: usize,
    pub(super) left_out: usize,
    /// Timed sounds that only osu! has.
    pub(super) timed_in_osu: usize,
    /// Timed sounds of the project that stay away.
    pub(super) timed_deleted: usize,
    /// Hits changed in osu! that stay.
    pub(super) kept: usize,
    /// Which hits are the mapper's own in osu!, for the next Export.
    pub(super) own: OwnChanges,
    /// The new mixed sounds of this and the earlier difficulties.
    pub(super) mixes: Vec<StagedMix>,
}

/// The timed sounds of `file`, each as one text that is the same after it was written and read.
pub(crate) fn timed(file: &OsuFile) -> BTreeSet<String> {
    file.storyboard_samples().iter().map(timed_key).collect()
}

fn timed_key(sample: &StoryboardSample) -> String {
    format!("{:.3},{},{},{:.3}", sample.time, sample.layer, sample.path.to_lowercase(), sample.volume)
}

/// The timed sounds of `last` that the project still has and the mapper took away in osu!. One that
/// changed there is gone, too, and the changed one is the mapper's.
pub(super) fn deleted(last: &BTreeSet<String>, theirs: &OsuFile, ours: &OsuFile) -> BTreeSet<String> {
    let (theirs, ours) = (timed(theirs), timed(ours));
    last.iter().filter(|sample| ours.contains(*sample) && !theirs.contains(*sample)).cloned().collect()
}

fn read(file: &OsuFile, names: &[String], cancel: Cancel<'_>) -> Result<Hitsounds, String> {
    match decompile(file, names, cancel, &mut |_, _| {}) {
        Decompiled::Done(hits) => Ok(hits),
        Decompiled::UnsupportedMode { .. } => Err("It changed in osu!, and dawsu! can copy hitsounds alone only in osu! standard.".into()),
        Decompiled::Cancelled => Err(CANCELLED.into()),
    }
}

/// `last` are the timed sounds of the project that the last Export wrote: they go, and the
/// project's come, without those `deleted` in osu!. Any other one is the mapper's own, and stays. So do the hits `own`. `both` are
/// the files of both folders: a sample number can have its file only in osu!.
#[allow(clippy::too_many_arguments)]
pub(super) fn hitsounds(
    project: &Folder,
    defaults: &Path,
    (name, ours): (&str, &OsuFile),
    path: PathBuf,
    theirs: Vec<u8>,
    (last, deleted): (&BTreeSet<String>, &BTreeSet<String>),
    own: OwnChanges,
    both: &[String],
    mixes: Vec<StagedMix>,
    cancel: Cancel<'_>,
) -> Result<Copied, String> {
    // The sounds of slider ticks are green lines of their own, which Copy does not know. They go
    // back in afterwards.
    let mut file = ours.clone();
    for sample in file.storyboard_samples().iter().filter(|sample| deleted.contains(&timed_key(sample))) {
        let _ = file.remove_storyboard_sample(sample.line);
    }
    let our_ticks = take_ticks(&mut file, &project.names, cancel)?;
    let source = Source {
        hits: read(&file, &project.names, cancel)?,
        file,
        path: project.path(name),
        folder_files: both.to_vec(),
        version: 0,
        pending: Default::default(),
        export_index_schema: Default::default(),
        exported_mixes: Vec::new(),
    };
    let mut target = CopyTarget::read(path, theirs);
    let (our_timed, our_samples) = (timed(ours), ours.storyboard_samples());
    for sample in target.file.storyboard_samples() {
        let key = timed_key(&sample);
        // Copy leaves one alone that is there already, so an older one of the project goes first.
        let same = || our_samples.iter().any(|ours| ours.time == sample.time && ours.volume == sample.volume && timed_key(ours) == key);
        if (last.contains(&key) || our_timed.contains(&key)) && !same() {
            let _ = target.file.remove_storyboard_sample(sample.line);
        }
    }
    let their_ticks = take_ticks(&mut target.file, both, cancel)?;
    // An object that the project does not know keeps its sound.
    let options = CopyOptions {
        mode: CopyMode::OverwriteOnlyDefined,
        always_preserve_5_volume: false,
        copy_storyboarded_samples: true,
        ignore_hitsound_satisfied_samples: false,
        addition_only_normal: AdditionOnlyNormal::Difficulty,
        leave_out: true,
        own_changes: vec![own],
        ..CopyOptions::default()
    };
    let mut plan = output::copy_onto(&source, defaults, target, &options, mixes, cancel)?;
    if let Some(skipped) = plan.skipped.first() {
        return Err(skipped.reason.clone());
    }
    let checked = plan.verify_with_files(&source, &HashMap::new(), false, both);
    if !checked.passed {
        return Err(checked.first_error.unwrap_or_else(|| "The result did not pass its check.".into()));
    }
    let counts = plan.hit_counts().first().map(|(_, counts)| *counts).unwrap_or_default();
    let hits = plan.own.pop().unwrap_or_default();
    let mut file = plan.files.pop().ok_or("Nothing was copied.")?.file;
    let ticks_without_object = put_ticks(&mut file, &our_ticks, &their_ticks, both, cancel)?;
    let timed_in_osu = timed(&file).difference(&our_timed).count();
    Ok(Copied {
        file,
        no_object: counts.no_object + ticks_without_object,
        left_out: counts.left_out + counts.others_left_out,
        timed_in_osu,
        timed_deleted: deleted.len(),
        kept: hits.kept.len(),
        own: hits.changes,
        mixes: plan.mixes,
    })
}

/// Every slider tick of a difficulty, and the sound dawsu! gave it.
type Ticks = Vec<(f64, Option<TickSound>)>;

/// How far apart, in ms, two times of one tick can be.
const SAME_TICK: f64 = 2.0;

fn take_ticks(file: &mut OsuFile, names: &[String], cancel: Cancel<'_>) -> Result<Ticks, String> {
    let times = tick_times(&read(file, names, cancel)?);
    let with_sound: Vec<f64> = tick_pairs_at(file, &times).into_iter().map(|(time, _)| time).collect();
    Ok(times.into_iter().map(|time| (time, with_sound.contains(&time).then(|| remove_tick_pair(file, time)).flatten())).collect())
}

/// Gives every tick the project's sound. One that the project does not know keeps what it had.
/// Answers how many sounds of the project found no place.
fn put_ticks(file: &mut OsuFile, ours: &Ticks, theirs: &Ticks, names: &[String], cancel: Cancel<'_>) -> Result<usize, String> {
    let wanted = ours.iter().filter(|(_, sound)| sound.is_some()).count();
    if wanted == 0 && theirs.iter().all(|(_, sound)| sound.is_none()) {
        return Ok(0);
    }
    let before = read(file, names, cancel)?;
    let near = |ticks: &Ticks, time: f64| ticks.iter().find(|(at, _)| (at - time).abs() <= SAME_TICK).map(|(_, sound)| *sound);
    let (mut with_ticks, mut placed) = (file.clone(), 0);
    for time in tick_times(&before) {
        let ours = near(ours, time);
        if let Some(sound) = ours.or_else(|| near(theirs, time)).flatten() {
            put_tick_sound(&mut with_ticks, time, Some(sound));
            placed += usize::from(ours.is_some());
        }
    }
    // A hit right next to a tick would change with it. The hits come first.
    if read(&with_ticks, names, cancel)?.moments() != before.moments() {
        return Ok(wanted);
    }
    *file = with_ticks;
    Ok(wanted.saturating_sub(placed))
}
