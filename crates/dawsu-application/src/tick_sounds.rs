//! Custom slider-tick sounds outside the editor: Save's compiles keep their restore lines right,
//! and a recovery copy keeps the tick sounds the last Save wrote and the ones changed since.
//!
//! Tick sounds live as green lines in `Document::file` and `Document::compile_base` (the file as
//! opened, plus the tick sounds changed since), not in the hits, so a recovery copy stores them
//! as the changes from the file as opened.

use crate::{Document, Pass};
use dawsu_foundation::SampleSet;
use dawsu_hitsounding::tick_render::{
    TickSound, TickWrite, apply_tick_greenlines, compile_keeping_tick_sounds, find_tick_pair, remove_tick_pair, tick_pairs_at,
};
use dawsu_hitsounding::{Compiled, Hitsounds, Placement, compile};
use dawsu_osu_format::{LineId, OsuFile, TimingPoint};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn render(
    planned: &mut crate::output::PlannedFile,
    history: &dawsu_hitsounding::tick_render::SliderEditHistory,
    diff: &str,
    restored: &Hitsounds,
    writes: &[TickWrite],
) -> usize {
    if let Some(mut expected) = planned.expected_hitsounds().cloned() {
        history.expect_ticks(diff, &mut expected, restored, writes);
        planned.set_verify_hitsounds(expected);
    }
    let (patched, applied) = apply_tick_greenlines(&planned.file, writes);
    planned.replace_file(patched);
    applied
}

/// Puts the tick sound at `time_ms` in `file` to `sound`: removes dawsu!'s own tick lines there
/// (never a mapper's) and writes `sound`'s, if any.
pub(crate) fn put_tick_sound(file: &mut OsuFile, time_ms: f64, sound: Option<TickSound>) {
    remove_tick_pair(file, time_ms);
    if let Some(TickSound { sample_set, custom_index, volume }) = sound {
        let (patched, _) = apply_tick_greenlines(file, &[TickWrite { time_ms, sample_set, custom_index, volume }]);
        *file = patched;
    }
}

pub(crate) fn tick_times(hits: &Hitsounds) -> Vec<f64> {
    hits.bodies().iter().flat_map(|body| body.ticks().iter().map(|t| t.ms())).collect()
}

/// Save's first compile ([`crate::document::compile_once`]) with the tick sounds' restore lines
/// put right (`compile_keeping_tick_sounds`).
pub(crate) fn compile_pass(
    file: &OsuFile,
    hits: &Hitsounds,
    hs: bool,
    owned: &BTreeSet<LineId>,
    loose_hits_saved_in_project: bool,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Pass, String> {
    let once = |base: &OsuFile| crate::document::compile_once(base, hits, hs, owned, loose_hits_saved_in_project, cancel, progress);
    compile_keeping_tick_sounds(file, &tick_times(hits), once, |pass| Some(&mut pass.out))
}

/// The sample-mix compile Save and recovery run on the first pass, with the tick sounds' restore
/// lines put right.
pub(crate) fn compile_mix(file: &OsuFile, target: &Hitsounds, placement: Placement, cancel: &dyn Fn() -> bool) -> Compiled {
    let once = |base: &OsuFile| Ok::<_, std::convert::Infallible>(compile(base, target, placement, cancel, &mut |_, _| {}));
    fn done(compiled: &mut Compiled) -> Option<&mut OsuFile> {
        match compiled {
            Compiled::Done { file, .. } => Some(file),
            Compiled::Cancelled => None,
        }
    }
    compile_keeping_tick_sounds(file, &tick_times(target), once, done).unwrap_or_else(|never| match never {})
}

/// One tick sound changed since the file was opened: the tick's time and its sound now (none when
/// it was cleared).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct TickChange {
    // The regular JSON float reader can round a fractional millisecond differently.
    time_bits: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sound: Option<SavedSound>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct SavedSound {
    /// osu!'s sample set number: 1 normal, 2 soft, 3 drum.
    set: u8,
    index: u32,
    volume: i32,
}

impl From<TickSound> for SavedSound {
    fn from(sound: TickSound) -> Self {
        let set = match sound.sample_set {
            SampleSet::Normal => 1,
            SampleSet::Soft => 2,
            SampleSet::Drum => 3,
        };
        Self { set, index: sound.custom_index, volume: sound.volume }
    }
}

impl From<SavedSound> for TickSound {
    fn from(sound: SavedSound) -> Self {
        let sample_set = match sound.set {
            2 => SampleSet::Soft,
            3 => SampleSet::Drum,
            _ => SampleSet::Normal,
        };
        Self { sample_set, custom_index: sound.index, volume: sound.volume }
    }
}

impl TickChange {
    fn time_ms(&self) -> f64 {
        f64::from_bits(self.time_bits)
    }
}

/// Drops the changes of ticks that `hits` does not have, and gives when those play.
pub(crate) fn retain_for_hits(changes: &mut Vec<TickChange>, hits: &Hitsounds) -> Vec<f64> {
    if changes.is_empty() {
        return Vec::new();
    }
    let mut times = tick_times(hits);
    times.sort_by(f64::total_cmp);
    let mut dropped = Vec::new();
    changes.retain(|change| {
        let t = change.time_ms();
        let i = times.partition_point(|&time| time < t - 1.0);
        let found = times.get(i).is_some_and(|&time| time <= t + 1.0);
        dropped.extend((!found).then_some(t));
        found
    });
    dropped
}

/// The tick sounds `document.compile_base` changed since the file it holds was opened.
pub(crate) fn tick_changes(document: &Document) -> Vec<TickChange> {
    let base = &document.compile_base;
    if base.to_bytes() == base.original_bytes() {
        return Vec::new();
    }
    let opened = OsuFile::from_bytes(base.original_bytes().to_vec());
    let (now, then) = (base.timing_points(), opened.timing_points());
    // Both read the same bytes, so a line keeps its id unless a tick sound change added or removed it.
    // Only ticks near such a line are looked at: this runs on every recorded edit.
    let ids = |points: &[TimingPoint]| points.iter().map(TimingPoint::line).collect::<BTreeSet<LineId>>();
    let (now_ids, then_ids) = (ids(&now), ids(&then));
    let changed: Vec<f64> =
        now.iter().filter(|tp| !then_ids.contains(&tp.line())).chain(then.iter().filter(|tp| !now_ids.contains(&tp.line()))).map(TimingPoint::time).collect();
    let offset = dawsu_hitsounding::lazer::control_points::offset_for(base.format_version());
    let mut changes = Vec::new();
    for t in tick_times(document.composer.hitsounds()) {
        let raw = t - offset;
        if !changed.iter().any(|&c| c >= raw - 2.0 && c <= raw + 8.0) {
            continue;
        }
        let sound = find_tick_pair(base, t).map(|pair| pair.sound);
        if sound != find_tick_pair(&opened, t).map(|pair| pair.sound) {
            changes.push(TickChange { time_bits: t.to_bits(), sound: sound.map(SavedSound::from) });
        }
    }
    changes
}

/// The tick sounds `document.file` changed since its last opened or saved bytes on disk.
/// Uses `tick_pairs_at` instead of `LineId` diffs because `OsuFile::as_written()` preserves
/// pre-Save `LineId`s on `Document::file`.
pub(crate) fn unsaved_tick_changes(document: &Document) -> Vec<TickChange> {
    let file = &document.file;
    if file.to_bytes() == file.original_bytes() {
        return Vec::new();
    }
    let disk = OsuFile::from_bytes(file.original_bytes().to_vec());
    let times = tick_times(document.composer.hitsounds());
    let now: BTreeMap<u64, TickSound> = tick_pairs_at(file, &times).into_iter().map(|(t, pair)| (t.to_bits(), pair.sound)).collect();
    let then: BTreeMap<u64, TickSound> = tick_pairs_at(&disk, &times).into_iter().map(|(t, pair)| (t.to_bits(), pair.sound)).collect();
    let mut all_bits: BTreeSet<u64> = now.keys().copied().collect();
    all_bits.extend(then.keys().copied());
    all_bits
        .into_iter()
        .filter_map(|bits| {
            let sound = now.get(&bits).copied();
            (sound != then.get(&bits).copied()).then(|| TickChange { time_bits: bits, sound: sound.map(SavedSound::from) })
        })
        .collect()
}

/// Writes `changes` into `file`, as the editor made them.
pub(crate) fn replay(file: &mut OsuFile, changes: &[TickChange]) {
    for change in changes {
        put_tick_sound(file, change.time_ms(), change.sound.map(TickSound::from));
    }
}

/// After a recovery copy restored: the compile base becomes `opened` with the tick sounds the
/// session had changed (`working`), and the difficulty gets the same tick sounds wherever the
/// last Save (`saved`) or the session changed one.
pub(crate) fn restore(document: &mut Document, opened: OsuFile, saved: &[TickChange], working: &[TickChange]) -> Vec<crate::slider_body::TickOverrideStep> {
    let mut changes = Vec::new();
    document.compile_base = opened;
    replay(&mut document.compile_base, working);
    for t in saved.iter().chain(working).map(TickChange::time_ms) {
        let sound = find_tick_pair(&document.compile_base, t).map(|pair| pair.sound);
        let before = find_tick_pair(&document.file, t).map(|pair| pair.sound);
        if before != sound {
            changes.push(crate::slider_body::TickOverrideStep { time_ms: t, before, after: sound });
            put_tick_sound(&mut document.file, t, sound);
        }
    }
    changes
}
