//! Default sound copies (R-EXPORT-DEFAULT-COPIES, owner 2026-12-06): sample files Export would
//! write into the mapset that hold only osu!'s default sounds (one, or a mix of them), such as
//! `soft-hitclap3.wav` made for a hit with a custom hitnormal at index 3 and a default soft clap.
//!
//! A sample mix is merged per role at one shared custom index (`compile::merge_roles`). A role
//! file whose every sound is from the skin (a default sound) at the hit's own volume is a default
//! copy: one default sound copied, or a mix of default sounds only, such as a soft and a drum clap
//! (owner 2026-12-06). Export never writes such a file unless the mapper chose
//! "Write the copy" for it in the review; the default is "Leave it out".
//!
//! **Leave it out (the fallback rule).** The file is not written and nothing else changes: the
//! hits keep their custom index, so every `.osu` and every other file stays byte-identical. osu!
//! finds no file for that sound at that index and plays the player's skin sound for the file's
//! slot (its sample set and hitsound), as for any missing custom sample (lazer 131fe72:
//! LegacyBeatmapSkin.cs:22, LegacySkin.cs:621-624). When the slot is the default sound itself, the
//! player hears the same sound; when the slot is another set (a drum finish in a `soft-hitfinish`
//! slot, as the set most additions use), the player hears the skin's sound of the slot instead.
//! An unnumbered `soft-hitclap.wav` in the mapset does not stand in: the beatmap skin's lookup
//! keeps only bank names with the index suffix, plus the bare hitsound name (`hitclap`)
//! (`lazer::samples::legacy_lookup_names`).
//!
//! The mapper's choices are kept by file name across preview reruns (`Choices`) until the map
//! Export clears its preview (`Slot::clear`: another map opens, a save lands or Export closes).

pub(crate) mod review;

use crate::mixes::StagedMix;
use crate::output::WritePlan;
use crate::{Application, OutputProblem};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::compile::{MixReason, mix_reason};
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, decompile};
use std::collections::BTreeSet;
use std::path::Path;

/// The mapper's default-copy choices for the Export session, and what the last write wrote.
#[derive(Default)]
pub(crate) struct Choices {
    /// File names chosen Write the copy; carried over to each new preview that offers them.
    pub(crate) write: BTreeSet<String>,
    /// The default copies the last Export write wrote; `None` when its preview had none.
    pub(crate) written: Option<Vec<String>>,
}

impl Application {
    /// Chooses Write the copy (`write`) or Leave it out for one default copy of the current
    /// preview, by file name, or for all of them (`None`). Export writes only the chosen ones.
    pub fn choose_default_copy(&mut self, file_name: Option<&str>, write: bool) {
        let Some(preview) = self.save_export.export.preview.as_mut() else { return };
        let names: Vec<String> =
            preview.default_copies.iter().map(|copy| copy.file_name.clone()).filter(|name| file_name.is_none_or(|chosen| chosen == name)).collect();
        for name in names {
            for set in [&mut preview.write_copies, &mut self.save_export.export.copies.write] {
                if write {
                    set.insert(name.clone())
                } else {
                    set.remove(&name)
                };
            }
        }
        self.bump_view_revision();
    }

    /// The default copies the last Export write wrote, by file name: empty when all were left
    /// out, `None` when its preview had none (or before the first write).
    pub fn export_default_copies_written(&self) -> Option<&[String]> {
        self.save_export.export.copies.written.as_deref()
    }
}

/// The earlier choices (`chosen`) that apply to a new preview's `copies`.
pub(crate) fn carried_over(chosen: &BTreeSet<String>, copies: &[DefaultCopy]) -> BTreeSet<String> {
    copies.iter().map(|copy| &copy.file_name).filter(|name| chosen.contains(*name)).cloned().collect()
}

/// What makes a staged file a default copy: the default sound in it, and why the hit needs a mix.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    /// The default sounds in the file, as the skin plays them: one, or more for a mix of default
    /// sounds only.
    pub(crate) sounds: Vec<SampleIdentity>,
    pub(crate) reason: Option<MixReason>,
    pub(crate) kind: Kind,
}

/// What plays a default copy (R-DEFAULT-COPY-MORE-CASES, owner 2026-12-06).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// A hit: a role file at a custom index, or a whole-hit file under a file name (a sample mix,
    /// or one sound passed through as it is).
    Hit,
    /// A slider tick Export renders (`normal-slidertickN`, Slider ticks: Render).
    Tick,
}

/// One default copy for the Export review.
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultCopy {
    /// The file name Export would write, such as `soft-hitclap3.wav`.
    pub file_name: String,
    /// The default sound in the file, in mapper words, such as "soft clap" (or "soft clap and
    /// drum clap" for a mix of default sounds).
    pub sound: String,
    /// Why osu! cannot play the hit without the file, in mapper words.
    pub reason: String,
    /// What the player hears at these hits when the copy is left out.
    pub left_out: String,
    /// Each hit that plays the file: difficulty name (`Version`) and time in ms, earliest first.
    pub moments: Vec<(String, f64)>,
}

/// Marks the role files just staged (`staged`, in the order of `files`, each file's sounds) that
/// hold only default sounds at the hit's `volume`. `lanes` are where the sounds' lanes are looked
/// up (source, then target); `moment` is the hit's whole mix plan, for the reason.
pub(crate) fn mark<'a>(
    staged: &mut [StagedMix],
    files: impl IntoIterator<Item = &'a [(SampleIdentity, i32)]>,
    volume: i32,
    lanes: [&Hitsounds; 2],
    moment: &[(SampleIdentity, i32)],
) {
    for (mix, layers) in staged.iter_mut().zip(files) {
        if let Some(sounds) = copied_sounds(layers, volume, lanes) {
            mix.default_copy = Some(Mark { sounds, reason: mix_reason(moment), kind: Kind::Hit });
        }
    }
}

/// `mix` marked as a default copy when its `layers` (the file's whole contents, each at its
/// volume) are default sounds only at full volume: a whole-hit file (`Kind::Hit`, a mix or one
/// sound passed through) or a rendered slider tick. Whole-hit files rendered with Auto-fix (which
/// trims and fixes the sound) or with the synthetic silent hitnormal are not passed here: their
/// bytes are not the default sounds (mixes.rs, `prepare_with_options`).
pub(crate) fn marked(mut mix: StagedMix, layers: &[(SampleIdentity, i32)], lanes: [&Hitsounds; 2], kind: Kind) -> StagedMix {
    if let Some(sounds) = copied_sounds(layers, 100, lanes) {
        mix.default_copy = Some(Mark { sounds, reason: mix_reason(layers), kind });
    }
    mix
}

/// Marks the slider tick file Export's tick render just pushed (the last of `mixes`), whose
/// `layers` are the source sounds at the tick, each relative to the tick's green-line volume.
pub(crate) fn mark_tick(mixes: &mut Vec<StagedMix>, layers: &[(SampleIdentity, i32)], source: &Hitsounds) {
    if let Some(tick) = mixes.pop() {
        mixes.push(marked(tick, layers, [source; 2], Kind::Tick));
    }
}

/// The default sounds a file holding `layers` copies, as the skin plays them: every sound's lane
/// is the skin's (a standard sound, or a file-name sample whose file is not in the mapset, which
/// plays the skin's normal hitnormal: `Lane::plays_as`) at the hit's `volume`. A file with a
/// custom sample, a file-name sample in the mapset or a sound at another volume is a new sound.
/// Such a file may be missing on disk when its index is reused (left out before).
fn copied_sounds(layers: &[(SampleIdentity, i32)], volume: i32, lanes: [&Hitsounds; 2]) -> Option<Vec<SampleIdentity>> {
    let skin =
        |id: &SampleIdentity| lanes.iter().find_map(|hits| hits.lane(id)).filter(|lane| matches!(lane.source, LaneSource::Skin)).map(|lane| lane.plays_as());
    if layers.is_empty() || layers.iter().any(|(_, v)| *v != volume) {
        return None;
    }
    layers.iter().map(|(sound, _)| skin(sound)).collect()
}

/// The difficulty name mappers know (`Version`), or the file name when the map has none.
fn difficulty_name(planned: &crate::output::PlannedFile) -> String {
    match planned.file.value("Metadata", "Version") {
        Some(version) if !version.trim().is_empty() => version,
        _ => planned.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// "soft clap", "soft clap and drum clap": the default sounds in a file, as mappers name them.
fn sounds_words(sounds: &[SampleIdentity]) -> String {
    sounds.iter().map(sound_words).collect::<Vec<_>>().join(" and ")
}

fn file_name(mix: &StagedMix) -> String {
    mix.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A marked file Export would write (files already on disk with the same bytes are not written).
pub(crate) fn is_held(mix: &StagedMix) -> bool {
    mix.default_copy.is_some() && !mix.is_reused()
}

/// Takes every default copy the plan would write out of it (the default, Leave it out) and
/// answers the review's list and the held files, which `put_back` returns on Write the copy.
/// Only the marked files are held; another file of the same name stays in the plan. Each copy
/// also goes into `problems` once, at its first hit, so the preview's problem list names it
/// (`timeline` is the source map).
pub(crate) fn hold_back(plan: &mut WritePlan, timeline: &Path, problems: &mut Vec<OutputProblem>) -> (Vec<DefaultCopy>, Vec<StagedMix>) {
    if !plan.mixes.iter().any(is_held) {
        return (Vec::new(), Vec::new());
    }
    let (held, kept): (Vec<StagedMix>, _) = std::mem::take(&mut plan.mixes).into_iter().partition(is_held);
    plan.mixes = kept;
    let marked: Vec<(String, Mark)> = held.iter().filter_map(|mix| Some((file_name(mix), mix.default_copy.clone()?))).collect();
    let listing = plan.folder_listing_after_writes();
    let hits: Vec<(String, &Path, Hitsounds)> = plan
        .files
        .iter()
        .filter_map(|planned| match decompile(&planned.file, &listing, &|| false, &mut |_, _| {}) {
            Decompiled::Done(hits) => Some((difficulty_name(planned), planned.path.as_path(), hits)),
            _ => None,
        })
        .collect();
    let mut seen = BTreeSet::new();
    let copies = marked
        .into_iter()
        .filter(|(name, _)| seen.insert(name.to_ascii_lowercase()))
        .map(|(name, mark)| {
            let slot = dawsu_hitsounding::rules::read_sample_file_name(&name);
            // The hits' sound: the indexed slot, or the file name a whole-hit file is played by.
            let played = slot.clone().unwrap_or_else(|| SampleIdentity::File(name.clone()));
            let mut moments: Vec<(String, &Path, f64)> = match mark.kind {
                Kind::Hit => hits
                    .iter()
                    .flat_map(|(difficulty, path, hits)| {
                        hits.moments().iter().filter(|m| m.hits().any(|h| *h == played)).map(move |m| (difficulty.clone(), *path, m.time().ms()))
                    })
                    .collect(),
                Kind::Tick => plan
                    .files
                    .iter()
                    .flat_map(|planned| {
                        let file = planned.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let writes = plan.tick_writes.get(&file).map_or(&[][..], Vec::as_slice);
                        writes
                            .iter()
                            .filter(|write| matches!(&slot, Some(SampleIdentity::Standard { index, .. }) if index.get() == write.custom_index))
                            .map(|write| (difficulty_name(planned), planned.path.as_path(), write.time_ms))
                            .collect::<Vec<_>>()
                    })
                    .collect(),
            };
            moments.sort_by(|a, b| a.2.total_cmp(&b.2));
            let copy = DefaultCopy {
                sound: sounds_words(&mark.sounds),
                reason: kind_reason_words(&mark).into(),
                left_out: left_out_words(&name, &mark, slot.as_ref()),
                file_name: name,
                moments: moments.iter().map(|(difficulty, _, ms)| (difficulty.clone(), *ms)).collect(),
            };
            if let Some((_, target, ms)) = moments.first() {
                problems.push(OutputProblem { target: target.to_path_buf(), timeline: timeline.into(), time: *ms, message: problem_words(&copy) });
            }
            copy
        })
        .collect();
    (copies, held)
}

/// The problem-list line for a default copy. It names the choice but not which one was made: the
/// list is built with the preview, before the mapper chooses.
pub(crate) fn problem_words(copy: &DefaultCopy) -> String {
    format!(
        "Default sound copy {}: holds only the default {}. {} Export writes it only when you choose Write the copy under Default sound copies.",
        copy.file_name, copy.sound, copy.reason
    )
}

/// Puts copies of the held files the mapper chose to write (`write`, file names) into the plan
/// and answers their names, in plan order. The held files stay with the preview, and copies put
/// back by an earlier call are taken out first, so a retry of the same preview (a failed
/// Hitsound-only write) applies the choices as they are then.
pub(crate) fn put_back(plan: &mut WritePlan, held_files: &[StagedMix], write: &BTreeSet<String>) -> Vec<String> {
    plan.mixes.retain(|mix| !is_held(mix));
    let mut names = Vec::new();
    for mix in held_files.iter().filter(|mix| write.contains(&file_name(mix))) {
        if !names.contains(&file_name(mix)) {
            names.push(file_name(mix));
        }
        plan.mixes.push(mix.clone());
    }
    names
}

/// "soft clap", "drum hitnormal": a sound as mappers name it.
pub fn sound_words(sound: &SampleIdentity) -> String {
    match sound {
        SampleIdentity::Standard { set, sound, .. } => {
            let set = match set {
                SampleSet::Normal => "normal",
                SampleSet::Soft => "soft",
                SampleSet::Drum => "drum",
            };
            let role = match sound {
                Sound::Hit(Hitsound::Normal) => "hitnormal",
                Sound::Hit(Hitsound::Whistle) => "whistle",
                Sound::Hit(Hitsound::Finish) => "finish",
                Sound::Hit(Hitsound::Clap) => "clap",
                Sound::Slider(dawsu_foundation::SliderSound::Tick) => "slider tick",
                _ => "slider sound",
            };
            format!("{set} {role}")
        }
        SampleIdentity::File(name) => name.clone(),
    }
}

/// Why a hit needs its sounds in one file, in mapper words. The review and the preview's problem
/// list (`problem_words`) both use it.
pub fn reason_words(reason: Option<MixReason>) -> &'static str {
    match reason {
        Some(MixReason::VolumesDiffer) => "This hit's sounds play at different volumes, and one hit has only one volume.",
        Some(MixReason::AdditionsDiffer) => {
            "This hit's additions use different sample sets or custom indexes, and one hit has only one addition set and one index."
        }
        Some(MixReason::NoHitnormal) => "This hit has additions but no hitnormal to carry them.",
        Some(MixReason::IndexesDiffer) => "This hit's hitnormal and its additions use different custom indexes, and one hit has only one index.",
        Some(MixReason::OtherSound) => "This hit has a sound that one hit cannot play next to the others.",
        None => "osu! cannot play this combination of sounds on one hit.",
    }
}

/// Why the copy is needed: the hit's mix reason, or what makes a slider tick need a file of its
/// own.
fn kind_reason_words(mark: &Mark) -> &'static str {
    match mark.kind {
        Kind::Tick => "Slider ticks play only a slider tick sound, so Export renders the sounds at this tick into a slider tick file.",
        Kind::Hit if mark.reason.is_none() && mark.sounds.len() == 1 => "osu! cannot play this sound on this hit without a file of its own.",
        Kind::Hit => reason_words(mark.reason),
    }
}

/// What players hear when the copy is left out. A missing indexed file plays the skin's sound of
/// its slot; a missing whole-hit file name plays the skin's normal hitnormal (`Lane::plays_as`,
/// lazer 131fe72 ConvertHitObjectParser.cs:691-700).
fn left_out_words(name: &str, mark: &Mark, slot: Option<&SampleIdentity>) -> String {
    let sounds = mark.sounds.as_slice();
    let same = |a: &SampleIdentity, b: &SampleIdentity| match (a, b) {
        (SampleIdentity::Standard { set: s1, sound: r1, .. }, SampleIdentity::Standard { set: s2, sound: r2, .. }) => s1 == s2 && r1 == r2,
        _ => false,
    };
    let file_name_slot = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(0) };
    let (kept, slot) = match (mark.kind, slot) {
        (Kind::Tick, Some(slot)) => ("These slider ticks keep their index", slot),
        (Kind::Hit, Some(slot)) => ("These hits keep their index", slot),
        (_, None) => ("These hits keep the file name", &file_name_slot),
    };
    match sounds {
        [sound] if same(slot, sound) => {
            format!("Left out: {name} is not written. {kept}, so players hear their skin's {} instead: the same default sound.", sound_words(sound))
        }
        [sound] => {
            format!("Left out: {name} is not written. {kept}, so players hear their skin's {} instead of the {}.", sound_words(slot), sound_words(sound))
        }
        _ => format!(
            "Left out: {name} is not written. {kept}, so players hear only their skin's {} instead of the {} together.",
            sound_words(slot),
            sounds_words(sounds)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Application;
    use dawsu_foundation::CustomIndex;
    use dawsu_hitsounding::copy::CopyOptions;
    use dawsu_test_support::Scratch;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:DIFF\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

    fn standard(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    /// A source whose hit at 1000 ms has a custom hitnormal at index 3 (`normal-hitnormal3.wav`),
    /// plus `extra` drawn on it, and a target with a circle at 1000 ms.
    fn mapset(name: &str, extra: SampleIdentity) -> (Scratch, Application, PathBuf) {
        mapset_at(name, extra, 100)
    }

    /// `mapset` with `extra` drawn at `volume` (the hit plays at 100).
    fn mapset_at(name: &str, extra: SampleIdentity, volume: i32) -> (Scratch, Application, PathBuf) {
        let (scratch, mut app, target) = mapset_with(name, "256,192,1000,1,0,1:0:3:100:", &["normal-hitnormal3.wav"], std::slice::from_ref(&extra));
        if volume != 100 {
            let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
            composer.apply("Hit volume", |hits| hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &extra, volume));
        }
        (scratch, app, target)
    }

    /// A source whose one hit is `hit` (at 1000 ms), with `files` (custom samples) in the
    /// mapset and `extras` drawn on the hit at 100, and a target with a circle at 1000 ms.
    fn mapset_with(name: &str, hit: &str, files: &[&str], extras: &[SampleIdentity]) -> (Scratch, Application, PathBuf) {
        let scratch = Scratch::new(name);
        std::fs::write(scratch.path("source.osu"), format!("{}{hit}\n", MAP.replace("DIFF", "Source"))).unwrap();
        std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        wav.extend([0x00, 0x20, 0x00, 0x20]);
        for file in files {
            std::fs::write(scratch.path(file), &wav).unwrap();
        }
        let source = scratch.path("source.osu").canonicalize().unwrap();
        let target = scratch.path("target.osu").canonicalize().unwrap();
        let mut app = Application::headless();
        let data = source.parent().unwrap().join("data");
        app.shell.data_root = data.clone();
        app.doc_session.project_root = Some(data.join("projects"));
        app.request_open(source);
        wait_main(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        for extra in extras {
            composer.add(1000.0, extra.clone(), 100, 1.0);
        }
        (scratch, app, target)
    }

    fn wait_main(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline, "main job did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn options(target: &Path) -> crate::ExportOptions {
        crate::ExportOptions {
            targets: vec![target.to_path_buf()],
            copy: CopyOptions { leniency: 5.0, ..CopyOptions::default() },
            ..crate::ExportOptions::default()
        }
    }

    fn preview(app: &mut Application, target: &Path) -> u64 {
        preview_with(app, options(target))
    }

    fn preview_with(app: &mut Application, options: crate::ExportOptions) -> u64 {
        let id = app.request_export_preview(options).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            app.poll();
            let status = app.export_status();
            if !status.running && !status.waiting {
                assert!(status.error.is_none(), "{:?}", status.error);
                return id;
            }
            assert!(Instant::now() < deadline, "preview did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn export(app: &mut Application, id: u64, scratch: &Scratch) -> BTreeMap<String, Vec<u8>> {
        app.run_export_in(id, scratch.path("backups")).unwrap();
        wait_main(app);
        assert!(app.export_status().write_error.is_none(), "{:?}", app.export_status().write_error);
        std::fs::read_dir(scratch.path(""))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| (entry.file_name().to_string_lossy().into_owned(), std::fs::read(entry.path()).unwrap()))
            .collect()
    }

    #[test]
    fn a_target_with_no_version_names_its_moments_after_the_file() {
        let (scratch, mut app, target) = mapset("default-copy-no-version", standard(SampleSet::Soft, Hitsound::Clap, 1));
        std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", ""))).unwrap();
        preview(&mut app, &target);
        let status = app.export_status();
        let copies = &status.preview.unwrap().default_copies;
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert_eq!(copies[0].moments, [("target".to_string(), 1000.0)], "the file stem when Version is empty");
    }

    #[test]
    fn a_custom_hitnormal_with_a_default_clap_at_another_index_makes_one_default_copy() {
        let (_scratch, mut app, target) = mapset("default-copy-classify", standard(SampleSet::Soft, Hitsound::Clap, 1));
        preview(&mut app, &target);
        let status = app.export_status();
        let copies = &status.preview.unwrap().default_copies;
        assert_eq!(copies.len(), 1, "{copies:?}");
        let copy = &copies[0];
        assert!(copy.file_name.starts_with("soft-hitclap") && copy.file_name.ends_with(".wav"), "{copy:?}");
        assert_eq!(copy.sound, "soft clap");
        assert_eq!(copy.reason, reason_words(Some(MixReason::IndexesDiffer)));
        assert_eq!(copy.moments, [("Target".to_string(), 1000.0)], "the difficulty's Version name");
        assert!(copy.left_out.contains("the same default sound"), "{}", copy.left_out);
        // The preview's problem list names the copy once, at its first hit, in the review's words.
        let named: Vec<_> = status.problems.iter().filter(|problem| problem.message.contains(&copy.file_name)).collect();
        assert_eq!(named.len(), 1, "{:?}", status.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
        assert_eq!(named[0].message, problem_words(copy));
        assert!(named[0].message.contains(&copy.reason) && named[0].message.contains("Write the copy"), "{}", named[0].message);
        assert_eq!((named[0].target.as_path(), named[0].time), (target.as_path(), 1000.0));
    }

    #[test]
    fn a_copy_on_two_hits_is_one_problem_at_its_earliest_hit() {
        // The copy plays at 2000 and 1000 ms in the target: one problem, at 1000 ms, not one per hit.
        let (scratch, mut app, _) = mapset_with(
            "default-copy-earliest",
            "256,192,1000,1,0,1:0:3:100:
256,192,2000,1,0,1:0:3:100:",
            &["normal-hitnormal3.wav"],
            &[],
        );
        let target = scratch.path("target.osu");
        std::fs::write(
            &target,
            format!(
                "{}100,100,1000,1,0,0:0:0:0:
100,100,2000,1,0,0:0:0:0:
",
                MAP.replace("DIFF", "Target")
            ),
        )
        .unwrap();
        let target = target.canonicalize().unwrap();
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        for time in [2000.0, 1000.0] {
            composer.add(time, standard(SampleSet::Soft, Hitsound::Clap, 1), 100, 1.0);
        }
        preview(&mut app, &target);
        let status = app.export_status();
        let copies = &status.preview.unwrap().default_copies;
        assert_eq!(copies.len(), 1, "{copies:?}");
        let copy = &copies[0];
        assert_eq!(copy.moments, [("Target".to_string(), 1000.0), ("Target".to_string(), 2000.0)]);
        let named: Vec<_> = status.problems.iter().filter(|problem| problem.message.contains(&copy.file_name)).collect();
        assert_eq!(named.len(), 1, "one problem per copy: {:?}", status.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
        assert_eq!((named[0].target.as_path(), named[0].time), (target.as_path(), 1000.0));
    }

    #[test]
    fn a_mix_of_default_sounds_with_one_layer_at_another_volume_is_not_a_default_copy() {
        // Soft clap at the hit's 100 plus drum clap at 60: a new sound, written without asking.
        let (_scratch, mut app, target) = mapset_with("default-copy-mixed-volume", "256,192,1000,1,0,1:0:3:100:", &["normal-hitnormal3.wav"], &[]);
        let (soft, drum) = (standard(SampleSet::Soft, Hitsound::Clap, 1), standard(SampleSet::Drum, Hitsound::Clap, 1));
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(1000.0, soft, 100, 1.0);
        composer.add(1000.0, drum.clone(), 100, 1.0);
        composer.apply("Hit volume", |hits| hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &drum, 60));
        preview(&mut app, &target);
        let preview = app.export_status().preview.unwrap();
        assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
    }

    #[test]
    fn a_custom_clap_mixed_with_a_default_clap_is_not_a_default_copy() {
        // The clap file holds the mapset's own normal-hitclap3.wav and the default soft clap.
        let (_scratch, mut app, target) = mapset_with(
            "default-copy-mixed",
            "256,192,1000,1,8,1:0:3:100:",
            &["normal-hitnormal3.wav", "normal-hitclap3.wav"],
            &[standard(SampleSet::Soft, Hitsound::Clap, 1)],
        );
        preview(&mut app, &target);
        let status = app.export_status();
        let preview = status.preview.unwrap();
        assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
        assert!(preview.plan.mix_paths().any(|path| path.to_string_lossy().contains("hitclap")), "the clap mix is written");
        assert!(status.problems.iter().all(|problem| !problem.message.starts_with("Default sound copy")));
    }

    #[test]
    fn a_custom_hitnormal_mixed_with_a_default_hitnormal_is_not_a_default_copy() {
        let (_scratch, mut app, target) = mapset("default-copy-mixed-normal", standard(SampleSet::Soft, Hitsound::Normal, 1));
        preview(&mut app, &target);
        let status = app.export_status();
        let preview = status.preview.unwrap();
        assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
        assert_eq!(preview.plan.mix_paths().count(), 1, "the mix of the two hitnormals is still written");
    }

    #[test]
    fn a_mix_of_two_default_claps_is_a_default_copy() {
        // Owner 2026-12-06: a file whose every sound is a default sound at the hit's volume counts.
        let (_scratch, mut app, target) = mapset_with(
            "default-copy-two-defaults",
            "256,192,1000,1,0,1:0:3:100:",
            &["normal-hitnormal3.wav"],
            &[standard(SampleSet::Soft, Hitsound::Clap, 1), standard(SampleSet::Drum, Hitsound::Clap, 1)],
        );
        preview(&mut app, &target);
        let preview = app.export_status().preview.unwrap();
        let copies = &preview.default_copies;
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert!(copies[0].file_name.contains("hitclap"), "{copies:?}");
        assert_eq!(copies[0].sound, "soft clap and drum clap");
        assert!(!copies[0].left_out.contains("the same default sound"), "a mix is not the skin's one sound: {}", copies[0].left_out);
        assert!(copies[0].left_out.contains("together"), "{}", copies[0].left_out);
        assert!(!preview.plan.mix_paths().any(|path| path.to_string_lossy().contains("hitclap")), "left out by default");
    }

    #[test]
    fn export_writes_a_default_copy_only_when_chosen_and_leaving_it_out_changes_no_other_file() {
        let clap = || standard(SampleSet::Soft, Hitsound::Clap, 1);
        // No choice: Leave it out.
        let (left_scratch, mut app, target) = mapset("default-copy-left-out", clap());
        let id = preview(&mut app, &target);
        let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
        let left = export(&mut app, id, &left_scratch);
        assert!(!left.contains_key(&name), "{:?}", left.keys());
        assert_eq!(app.export_default_copies_written(), Some(&[][..]));

        // Write the copy, then Leave it out again: still not written.
        let (again_scratch, mut app, target) = mapset("default-copy-chose-back", clap());
        let id = preview(&mut app, &target);
        app.choose_default_copy(None, true);
        app.choose_default_copy(Some(&name), false);
        assert!(!export(&mut app, id, &again_scratch).contains_key(&name));

        // Write the copy: only that file is added; every other file is byte-identical.
        let (written_scratch, mut app, target) = mapset("default-copy-written", clap());
        let id = preview(&mut app, &target);
        app.choose_default_copy(Some(&name), true);
        let mut written = export(&mut app, id, &written_scratch);
        assert_eq!(app.export_default_copies_written(), Some(&[name.clone()][..]));
        let copy = written.remove(&name).expect("the chosen copy is written");
        let default = std::fs::read(crate::default_sounds::path("soft-hitclap.wav").unwrap()).unwrap();
        assert_eq!(copy, default, "the copy is the default sound as it is");
        assert_eq!(written, left);
    }

    #[test]
    fn a_new_preview_keeps_the_choices_by_file_name() {
        let (scratch, mut app, target) = mapset("default-copy-rerun", standard(SampleSet::Soft, Hitsound::Clap, 1));
        preview(&mut app, &target);
        let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
        app.choose_default_copy(Some(&name), true);
        // Another option change runs the preview again: the choice stays.
        let id = preview_with(&mut app, crate::ExportOptions { slider_audio: true, ..options(&target) });
        assert!(app.export_status().preview.unwrap().write_copies.contains(&name));
        assert!(export(&mut app, id, &scratch).contains_key(&name));

        // Leave it out is carried over too, and closing Export forgets the choices.
        let (_scratch, mut app, target) = mapset("default-copy-rerun-left", standard(SampleSet::Soft, Hitsound::Clap, 1));
        preview(&mut app, &target);
        app.choose_default_copy(None, true);
        app.choose_default_copy(None, false);
        preview(&mut app, &target);
        assert!(app.export_status().preview.unwrap().write_copies.is_empty());
        app.choose_default_copy(None, true);
        app.cancel_export_preview();
        preview(&mut app, &target);
        assert!(app.export_status().preview.unwrap().write_copies.is_empty(), "a new Export session starts at Leave it out");
    }

    #[test]
    fn a_hitsound_only_retry_writes_the_copies_chosen_then() {
        let (scratch, mut app, target) = mapset("default-copy-hs-retry", standard(SampleSet::Soft, Hitsound::Clap, 1));
        let destination = Scratch::new("default-copy-hs-retry-out");
        let blocker = destination.path("target.osu");
        std::fs::write(&blocker, b"other contents").unwrap();
        let hs = crate::ExportOptions {
            write_mode: crate::export_manifest::ExportWriteMode::HitsoundOnly,
            hitsound_only_dir: Some(destination.dir().to_path_buf()),
            ..options(&target)
        };
        let id = preview_with(&mut app, hs);
        let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
        // Left out on the first try, which fails on the file already there.
        app.run_export_in(id, scratch.path("backups")).unwrap();
        wait_main(&mut app);
        assert!(app.export_status().write_error.is_some());
        assert_eq!(app.export_status().preview.unwrap().id, id, "the same preview is kept for a retry");
        // Write the copy, then retry the same preview.
        app.choose_default_copy(Some(&name), true);
        std::fs::remove_file(&blocker).unwrap();
        export(&mut app, id, &scratch);
        assert!(destination.path(&name).is_file(), "the copy chosen before the retry is written");
        assert_eq!(app.export_default_copies_written(), Some(&[name.clone()][..]));

        // The other way: Write the copy on the failing try, Leave it out on the retry.
        let (scratch, mut app, target) = mapset("default-copy-hs-retry-left", standard(SampleSet::Soft, Hitsound::Clap, 1));
        let destination = Scratch::new("default-copy-hs-retry-left-out");
        let blocker = destination.path("target.osu");
        std::fs::write(&blocker, b"other contents").unwrap();
        let hs = crate::ExportOptions {
            write_mode: crate::export_manifest::ExportWriteMode::HitsoundOnly,
            hitsound_only_dir: Some(destination.dir().to_path_buf()),
            ..options(&target)
        };
        let id = preview_with(&mut app, hs);
        app.choose_default_copy(Some(&name), true);
        app.run_export_in(id, scratch.path("backups")).unwrap();
        wait_main(&mut app);
        assert!(app.export_status().write_error.is_some());
        app.choose_default_copy(Some(&name), false);
        std::fs::remove_file(&blocker).unwrap();
        export(&mut app, id, &scratch);
        assert!(!destination.path(&name).exists(), "the copy left out before the retry is not written");
        assert_eq!(app.export_default_copies_written(), Some(&[][..]));
    }

    #[test]
    fn exporting_twice_with_the_copy_left_out_offers_it_again_and_leaves_no_extra_file() {
        // A second export moves the mix to a new index whether or not the copy was written (the
        // index churn is older than this change); this checks that Leave it out adds nothing to it.
        let (scratch, mut app, target) = mapset("default-copy-twice", standard(SampleSet::Soft, Hitsound::Clap, 1));
        let id = preview(&mut app, &target);
        let first = export(&mut app, id, &scratch);
        let id = preview(&mut app, &target);
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        assert_eq!(copies.len(), 1, "the copy is offered again: {copies:?}");
        let second = export(&mut app, id, &scratch);
        assert!(!second.keys().any(|name| name.starts_with("soft-hitclap")), "{:?}", second.keys());
        assert_eq!(second.len(), first.len(), "no file piles up: {:?}", second.keys());
    }

    #[test]
    fn a_2_4_0_mix_with_the_copy_left_out_is_kept_on_the_next_export() {
        let extras = [standard(SampleSet::Normal, Hitsound::Normal, 4), standard(SampleSet::Soft, Hitsound::Clap, 1)];
        let files = ["normal-hitnormal3.wav", "normal-hitnormal4.wav"];
        let (scratch, mut app, target) = mapset_with("default-copy-2-4-0", "256,192,1000,1,0,1:0:3:100:", &files, &extras);
        for file in files {
            let late = [vec![0.0; 960], vec![0.2; 4_800]].concat();
            std::fs::write(scratch.path(file), dawsu_export::mixdown::encode_wav16(&late).unwrap()).unwrap();
        }
        let before = export_names(&scratch);
        let id = preview(&mut app, &target);
        let mut first = export(&mut app, id, &scratch);
        let mix = first.keys().find(|name| name.contains("hitnormal") && !before.contains(*name)).expect("a merged hitnormal").clone();
        // 2.4.0 wrote the same file with 24 silent frames first.
        let samples = dawsu_audio::decode(&scratch.path(&mix)).unwrap().samples.to_vec();
        assert!(samples[0] != 0.0, "made anew: starts at the hit");
        let old = dawsu_export::mixdown::encode_wav16(&[vec![0.0; 48], samples].concat()).unwrap();
        std::fs::write(scratch.path(&mix), &old).unwrap();
        first.insert(mix, old);

        let id = preview(&mut app, &target);
        let second = export(&mut app, id, &scratch);
        assert!(second == first, "same files, same index: {:?}", second.keys());
    }

    fn export_names(scratch: &Scratch) -> std::collections::BTreeSet<String> {
        std::fs::read_dir(scratch.path("")).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn generate_base_with_paired_samples_holds_back_one_default_copy() {
        let (scratch, mut app, _target) = mapset("default-copy-base", standard(SampleSet::Soft, Hitsound::Clap, 1));
        app.set_export_settings(crate::ExportSettings { pair_samples: true, ..crate::ExportSettings::default() }).unwrap();
        let id = preview_with(&mut app, crate::ExportOptions { targets: Vec::new(), base: true, ..crate::ExportOptions::default() });
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert!(copies[0].file_name.starts_with("soft-hitclap"), "{copies:?}");
        assert!(!export(&mut app, id, &scratch).contains_key(&copies[0].file_name), "left out by default");
    }

    /// Exports `case` twice, the copy left out and then written, and checks that writing it only
    /// adds the copy: every other exported file is byte-identical. Answers the copy, whether the
    /// written copy is still on disk after the write, and whether writing it added a file to
    /// `data/removed-samples` (a sweep right after the write moved it there).
    fn left_out_changes_no_other_file(case: impl Fn(&str) -> (Scratch, Application, crate::ExportOptions)) -> (DefaultCopy, bool, bool) {
        let (left_scratch, mut app, options) = case("left");
        let id = preview_with(&mut app, options);
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        assert_eq!(copies.len(), 1, "{copies:?}");
        let left = export(&mut app, id, &left_scratch);
        assert!(!left.contains_key(&copies[0].file_name), "left out by default: {:?}", left.keys());
        let (written_scratch, mut app, options) = case("written");
        let id = preview_with(&mut app, options);
        app.choose_default_copy(Some(&copies[0].file_name), true);
        let mut written = export(&mut app, id, &written_scratch);
        assert_eq!(app.export_default_copies_written(), Some(&[copies[0].file_name.clone()][..]), "the chosen copy is written");
        let on_disk = written.remove(&copies[0].file_name).is_some();
        assert_eq!(written, left, "Leave it out changes no other file");
        let swept = removed_samples(&written_scratch) > removed_samples(&left_scratch);
        (copies[0].clone(), on_disk, swept)
    }

    /// The sample files under the scratch map's `data/removed-samples` folder.
    fn removed_samples(scratch: &Scratch) -> usize {
        fn count(dir: &Path) -> usize {
            std::fs::read_dir(dir).map_or(0, |entries| {
                entries
                    .flatten()
                    .map(|entry| match entry.file_type() {
                        Ok(kind) if kind.is_dir() => count(&entry.path()),
                        Ok(kind) if kind.is_file() && entry.path().extension().is_some_and(|ext| ext != "lock") => 1,
                        _ => 0,
                    })
                    .sum()
            })
        }
        count(&scratch.path("data").join("removed-samples"))
    }

    /// A source whose one hit (`hit`, at `time`) plays only `sound` (its hitnormal taken off).
    fn only_at(name: &str, hit: &str, time: f64, sound: SampleIdentity) -> (Scratch, Application, PathBuf) {
        let (scratch, mut app, target) = mapset_with(name, hit, &[], &[]);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(time, sound, 100, 1.0);
        let normal = composer.hitsounds().moments()[0]
            .hits()
            .find(|hit| matches!(hit, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }))
            .cloned()
            .unwrap();
        composer.apply("Remove", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(0), &normal));
        (scratch, app, target)
    }

    /// A source whose hit at 1000 ms plays only `sound`, and a target with a circle there.
    fn only(name: &str, sound: SampleIdentity) -> (Scratch, Application, crate::ExportOptions) {
        let (scratch, app, target) = only_at(name, "256,192,1000,1,0,0:0:0:0:", 1000.0, sound);
        (scratch, app, options(&target))
    }

    #[test]
    fn a_file_name_sample_missing_from_the_mapset_is_a_default_sound() {
        // missing.wav is not in the mapset: the hit plays the skin's normal hitnormal. Two claps
        // of other sets make the hit a mix, so its hitnormal file holds only that default sound.
        let clap = |set| standard(set, Hitsound::Clap, 1);
        let case = |run: &str| {
            let (scratch, app, target) = mapset_with(
                &format!("default-copy-file-name-{run}"),
                "256,192,1000,1,0,0:0:0:0:missing.wav",
                &[],
                &[clap(SampleSet::Soft), clap(SampleSet::Drum)],
            );
            (scratch, app, options(&target))
        };
        let (_scratch, mut app, options) = case("classify");
        preview_with(&mut app, options);
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        let normal = copies.iter().find(|copy| copy.file_name.contains("hitnormal")).expect("the hitnormal file is a copy");
        assert_eq!(normal.sound, "normal hitnormal", "the file-name sample as the skin plays it: {normal:?}");
        // The file is the object's soft hitnormal slot: left out, the skin's soft hitnormal plays.
        assert!(normal.left_out.contains("instead of the normal hitnormal"), "{}", normal.left_out);
        assert_eq!(normal.moments, [("Target".to_string(), 1000.0)]);
    }

    #[test]
    fn one_default_sound_passed_through_as_a_file_of_its_own_is_a_default_copy() {
        // A soft slider tick alone on a circle needs a file of its own; Export passes the skin's
        // file through as it is (Single sample format: Source).
        let tick = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(dawsu_foundation::SliderSound::Tick), index: CustomIndex::new(1) };
        let (copy, on_disk, _) = left_out_changes_no_other_file(|run| only(&format!("default-copy-single-{run}"), tick.clone()));
        assert!(on_disk, "Write the copy writes it");
        assert!(rules_name(&copy.file_name).is_none(), "a file name, not an indexed slot: {copy:?}");
        assert_eq!(copy.sound, "soft slider tick");
        assert_eq!(copy.reason, reason_words(Some(MixReason::OtherSound)));
        assert!(
            copy.left_out.contains("keep the file name") && copy.left_out.contains("normal hitnormal instead of the soft slider tick"),
            "{}",
            copy.left_out
        );
        assert_eq!(copy.moments, [("Target".to_string(), 1000.0)]);
    }

    fn rules_name(name: &str) -> Option<SampleIdentity> {
        dawsu_hitsounding::rules::read_sample_file_name(name)
    }

    #[test]
    fn a_slider_tick_rendered_from_a_default_sound_is_a_default_copy() {
        // The source hit at 1500 ms plays the default soft clap; the target's slider has a tick there.
        let case = |run: &str| {
            let clap = standard(SampleSet::Soft, Hitsound::Clap, 1);
            let (scratch, app, target) = only_at(&format!("default-copy-tick-{run}"), "256,192,1500,1,0,0:0:0:0:", 1500.0, clap);
            // The target's 2-beat slider from 1000 ms has its tick at 1500 ms.
            let slider = "100,192,1000,2,0,L|380:192,1,280,0|0,0:0|0:0,0:0:0:0:\n";
            let target_map = MAP.replace("DIFF", "Target").replace("[TimingPoints]", "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]");
            std::fs::write(&target, format!("{target_map}{slider}")).unwrap();
            let options = crate::ExportOptions { tick_policy: dawsu_hitsounding::tick_render::TickPolicy::Render, ..options(&target) };
            (scratch, app, options)
        };
        // A rendered tick file is moved to data/removed-samples right after the write, even when
        // it is not a default copy and with stale-sample cleanup off (PL-FINDING-63). So Write the
        // copy shows as one more removed sample than Leave it out: the file was written.
        let (copy, on_disk, swept) = left_out_changes_no_other_file(case);
        assert!(on_disk || swept, "Write the copy writes the tick file");
        assert!(copy.file_name.starts_with("normal-slidertick"), "{copy:?}");
        assert_eq!(copy.sound, "soft clap");
        assert!(copy.reason.starts_with("Slider ticks play only"), "{}", copy.reason);
        assert!(
            copy.left_out.contains("These slider ticks keep their index, so players hear their skin's normal slider tick instead of the soft clap"),
            "{}",
            copy.left_out
        );
        assert_eq!(copy.moments, [("Target".to_string(), 1500.0)]);
    }

    #[test]
    fn a_timed_slider_sound_of_a_default_sound_is_written_without_asking() {
        // The source circle on the slider's tick at 1500 ms plays a file-name sample not in the
        // mapset (a default sound); Copy puts it on the drum target's tick as a timed storyboard
        // sample. What players hear without that file is not checked against lazer yet, so it is
        // not offered as a default copy (open point, R-DEFAULT-COPY-MORE-CASES): it is written.
        let slider = "100,100,1000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:
";
        let hits = format!("{slider}256,192,1500,1,0,0:0:0:0:missing.wav");
        let (scratch, mut app, target) = mapset_with("default-copy-timed", &hits, &[], &[]);
        let drum = MAP.replace("DIFF", "Target").replace("0,500,4,1,0,100,1,0", "0,500,4,3,0,100,1,0");
        std::fs::write(&target, format!("{drum}{slider}")).unwrap();
        let copy =
            CopyOptions { mode: dawsu_hitsounding::copy::CopyMode::OverwriteOnlyDefined, copy_to_slider_ticks: true, leniency: 5.0, ..CopyOptions::default() };
        let id = preview_with(&mut app, crate::ExportOptions { copy, ..options(&target) });
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        assert!(copies.is_empty(), "{copies:?}");
        let written = export(&mut app, id, &scratch);
        let map = dawsu_osu_format::OsuFile::read(written["target.osu"].clone()).file;
        let events = map.storyboard_samples();
        assert_eq!(events.iter().map(|event| event.time).collect::<Vec<_>>(), [1500.0], "{events:?}");
        assert!(written.contains_key(&events[0].path), "the timed sample's file is written: {:?}", written.keys());
    }

    #[test]
    fn a_default_clap_at_another_volume_is_a_new_sound_and_is_written_without_asking() {
        let (_scratch, mut app, target) = mapset_at("default-copy-quiet", standard(SampleSet::Soft, Hitsound::Clap, 1), 60);
        preview(&mut app, &target);
        let preview = app.export_status().preview.unwrap();
        assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
        assert!(preview.plan.mix_paths().any(|path| path.to_string_lossy().contains("hitclap")), "the quieter clap is written");
    }

    #[test]
    fn a_whole_hit_file_or_tick_below_full_volume_is_not_marked() {
        let clap = standard(SampleSet::Soft, Hitsound::Clap, 1);
        let (scratch, app, _) = mapset("default-copy-marked-volume", clap.clone());
        let hits = app.doc_session.document.as_ref().unwrap().composer.hitsounds().clone();
        let mix = || StagedMix::indexed_bytes(&scratch.path(""), "normal-hitnormal5.wav", 5, vec![1]);
        for kind in [Kind::Hit, Kind::Tick] {
            assert_eq!(marked(mix(), &[(clap.clone(), 80)], [&hits; 2], kind).default_copy, None, "{kind:?} at 80");
            assert_eq!(marked(mix(), &[(clap.clone(), 100), (clap.clone(), 99)], [&hits; 2], kind).default_copy, None, "{kind:?} with a layer at 99");
            let full = marked(mix(), &[(clap.clone(), 100)], [&hits; 2], kind).default_copy.expect("at 100 it is a copy");
            assert_eq!((full.kind, full.sounds.len()), (kind, 1));
        }
    }

    #[test]
    fn a_single_sound_rendered_with_auto_fix_is_written_without_asking() {
        // Auto-fix trims and fixes the rendered file, so its bytes are not the default sound.
        let tick = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Slider(dawsu_foundation::SliderSound::Tick), index: CustomIndex::new(1) };
        let (_scratch, mut app, options) = only("default-copy-auto-fix", tick);
        preview_with(&mut app, crate::ExportOptions { auto_fix_staged_mixes: true, ..options });
        let preview = app.export_status().preview.unwrap();
        assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
        assert!(preview.plan.mix_paths().next().is_some(), "the rendered file is written");
    }

    #[test]
    fn a_mix_with_the_silent_hitnormal_is_written_without_asking() {
        // The whistle and the clap are the mapper's own files of two sets, so the hit needs files
        // at a new index and a silent hitnormal beside them. The source's other hit takes Export's
        // start index (100) with no file. None of it is a default copy.
        let own = ["soft-hitwhistle.wav", "drum-hitclap.wav"];
        let (scratch, mut app, target) = mapset_with("default-copy-silent", "256,192,500,1,0,1:0:100:100:\n256,192,1000,1,0,0:0:0:0:", &own, &[]);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(1000.0, standard(SampleSet::Soft, Hitsound::Whistle, 1), 100, 1.0);
        composer.add(1000.0, standard(SampleSet::Drum, Hitsound::Clap, 1), 100, 1.0);
        let at = composer.hitsounds().moments().iter().position(|m| m.time().ms() == 1000.0).unwrap();
        let normal = composer.hitsounds().moments()[at]
            .hits()
            .find(|hit| matches!(hit, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }))
            .cloned()
            .unwrap();
        composer.apply("Remove", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(at), &normal));
        let options = crate::ExportOptions { addition_only_normal: dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent, ..options(&target) };
        let id = preview_with(&mut app, options);
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        assert!(copies.is_empty(), "{copies:?}");
        let written = export(&mut app, id, &scratch);
        for role in ["-hitwhistle", "-hitclap"] {
            assert!(written.keys().any(|name| name.contains(role) && !own.contains(&name.as_str())), "{role} is written: {:?}", written.keys());
        }
        assert!(written.iter().any(|(name, bytes)| name.contains("-hitnormal") && bytes.as_slice() == crate::STANDARD_SILENT_WAV), "{:?}", written.keys());
    }

    #[test]
    fn a_slider_head_mix_of_default_sounds_is_a_default_copy_at_its_hit() {
        // The source hit at 1000 ms plays a soft and a drum hitnormal (default sounds); the
        // target's slider head there gets them in one indexed file.
        let case = |run: &str| {
            let (scratch, app, target) =
                mapset_with(&format!("default-copy-slider-node-{run}"), "256,192,1000,1,0,2:0:0:100:", &[], &[standard(SampleSet::Drum, Hitsound::Normal, 1)]);
            let slider = "100,192,1000,2,0,L|380:192,1,280,0|0,0:0|0:0,0:0:0:0:\n";
            let target_map = MAP.replace("DIFF", "Target").replace("[TimingPoints]", "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]");
            std::fs::write(&target, format!("{target_map}{slider}")).unwrap();
            (scratch, app, options(&target))
        };
        let (_scratch, mut app, options) = case("classify");
        preview_with(&mut app, options);
        let status = app.export_status();
        let copies = &status.preview.unwrap().default_copies;
        assert_eq!(copies.len(), 1, "{copies:?}");
        let copy = &copies[0];
        assert!(copy.file_name.starts_with("normal-hitnormal"), "an indexed slider-head file: {copy:?}");
        assert_eq!(copy.sound, "soft hitnormal and drum hitnormal");
        assert_eq!(copy.moments, [("Target".to_string(), 1000.0)]);
        assert_eq!(
            copy.left_out,
            format!(
                "Left out: {} is not written. These hits keep their index, so players hear only their skin's normal hitnormal instead of the soft hitnormal and drum hitnormal together.",
                copy.file_name
            )
        );
        // Listed with its problem line, at its hit.
        let named: Vec<_> = status.problems.iter().filter(|problem| problem.message == problem_words(copy)).collect();
        assert_eq!(named.len(), 1, "{:?}", status.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
        assert_eq!(named[0].time, 1000.0);
        let (_, on_disk, _) = left_out_changes_no_other_file(case);
        assert!(on_disk, "Write the copy writes it");
    }

    #[test]
    fn export_packing_keeps_default_hitnormal_separate_from_other_sets_custom_hitnormal() {
        let (scratch, mut app, _) = mapset_with(
            "default-copy-hitnormal-pack-guard",
            "256,192,1000,1,0,1:0:0:100:\n256,192,2000,1,0,2:0:4:100:",
            &["soft-hitclap3.wav", "soft-hitnormal4.wav", "soft-hitfinish3.wav"],
            &[],
        );
        let target = scratch.path("target.osu");
        std::fs::write(&target, format!("{}100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
        let target = target.canonicalize().unwrap();
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        // 1000 ms: default normal-hitnormal (skin) + custom soft-hitclap3 (IndexesDiffer -> per-role merge).
        composer.add(1000.0, standard(SampleSet::Soft, Hitsound::Clap, 3), 100, 1.0);
        // 2000 ms: custom soft-hitnormal4 + custom soft-hitfinish3 (IndexesDiffer -> per-role merge).
        composer.add(2000.0, standard(SampleSet::Soft, Hitsound::Finish, 3), 100, 1.0);

        let id = preview_with(&mut app, options(&target));
        let copies = app.export_status().preview.unwrap().default_copies.clone();
        assert_eq!(copies.len(), 1, "only 1000 ms default normal-hitnormal should be offered: {copies:?}");
        assert!(copies[0].file_name.starts_with("normal-hitnormal"), "{copies:?}");

        // Export leaving default copies out (hold_back strips 1000 ms normal-hitnormal).
        let _written = export(&mut app, id, &scratch);
        let folder_files: Vec<String> =
            std::fs::read_dir(target.parent().unwrap()).unwrap().filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).collect();
        let exported = dawsu_osu_format::OsuFile::read(std::fs::read(&target).unwrap()).file;
        let Decompiled::Done(hits) = decompile(&exported, &folder_files, &|| false, &mut |_, _| {}) else {
            panic!("exported target failed to decompile");
        };
        let m1000 = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() <= 1.0).unwrap();
        let m2000 = hits.moments().iter().find(|m| (m.time().ms() - 2000.0).abs() <= 1.0).unwrap();
        let norm1 = m1000.hits().find(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap();
        let norm2 = m2000.hits().find(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })).unwrap();
        let idx1 = match norm1 {
            SampleIdentity::Standard { index, .. } => index.get(),
            _ => unreachable!(),
        };
        let idx2 = match norm2 {
            SampleIdentity::Standard { index, .. } => index.get(),
            _ => unreachable!(),
        };
        assert_ne!(idx1, idx2, "1000 ms and 2000 ms must use separate custom indexes so leaving out normal-hitnormal never exposes soft-hitnormal");
        assert!(matches!(hits.lane(norm1).unwrap().source, LaneSource::Skin), "1000 ms hitnormal must fall back to skin, got {:?}", hits.lane(norm1));
        assert!(matches!(hits.lane(norm2).unwrap().source, LaneSource::File(_)), "2000 ms hitnormal must play custom file, got {:?}", hits.lane(norm2));
    }
}
