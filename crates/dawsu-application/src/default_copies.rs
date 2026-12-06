//! Default sound copies (R-EXPORT-DEFAULT-COPIES, owner 2026-12-06): sample files Export would
//! write into the mapset that hold only one of osu!'s default sounds, such as
//! `soft-hitclap3.wav` made for a hit with a custom hitnormal at index 3 and a default soft clap.
//!
//! A sample mix is merged per role at one shared custom index (`compile::merge_roles`). A role
//! file with one sound, that sound from the skin (a default sound) at the hit's own volume, is
//! that default sound copied. Export never writes such a file unless the mapper chose
//! "Write the copy" for it in the review; the default is "Leave it out".
//!
//! **Leave it out (the fallback rule).** The file is not written and nothing else changes: the
//! hits keep their custom index, so every `.osu` and every other file stays byte-identical. osu!
//! finds no file for that sound at that index and plays the player's skin sound for the file's
//! slot (its sample set and hitsound), as for any missing custom sample (lazer 131fe72:
//! LegacyBeatmapSkin.cs:22, LegacySkin.cs:621-624). When the slot is the default sound itself, the
//! player hears the same sound; when the slot is another set (a drum finish in a `soft-hitfinish`
//! slot, as the set most additions use), the player hears the skin's sound of the slot instead.
//! osu!lazer may play the mapset's own unnumbered file (`soft-hitclap.wav`) for that slot when
//! the mapset has one.

use crate::mixes::StagedMix;
use crate::output::WritePlan;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::compile::{MixReason, mix_reason};
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, decompile};
use std::collections::BTreeSet;

/// What makes a staged file a default copy: the default sound in it, and why the hit needs a mix.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub(crate) sound: SampleIdentity,
    pub(crate) reason: Option<MixReason>,
}

/// One default copy for the Export review.
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultCopy {
    /// The file name Export would write, such as `soft-hitclap3.wav`.
    pub file_name: String,
    /// The default sound in the file, in mapper words, such as "soft clap".
    pub sound: String,
    /// Why osu! cannot play the hit without the file, in mapper words.
    pub reason: String,
    /// What the player hears at these hits when the copy is left out.
    pub left_out: String,
    /// Each hit that plays the file: difficulty name and time in ms, earliest first.
    pub moments: Vec<(String, f64)>,
}

/// Marks the role files just staged (`staged`, in the order of `files`, each file's sounds) that
/// hold one default sound at the hit's `volume`. `lanes` are where the sounds' lanes are looked
/// up (source, then target); `moment` is the hit's whole mix plan, for the reason.
pub(crate) fn mark<'a>(
    staged: &mut [StagedMix],
    files: impl IntoIterator<Item = &'a [(SampleIdentity, i32)]>,
    volume: i32,
    lanes: [&Hitsounds; 2],
    moment: &[(SampleIdentity, i32)],
) {
    let skin = |id: &SampleIdentity| {
        lanes.iter().find_map(|hits| hits.lane(id)).is_some_and(|lane| matches!(lane.source, LaneSource::Skin))
    };
    for (mix, layers) in staged.iter_mut().zip(files) {
        if let [(sound, v)] = layers
            && *v == volume
            && skin(sound)
        {
            mix.default_copy = Some(Mark { sound: sound.clone(), reason: mix_reason(moment) });
        }
    }
}

fn difficulty_name(path: &std::path::Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn file_name(mix: &StagedMix) -> String {
    mix.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Takes every default copy the plan would write out of it (the default, Leave it out) and
/// answers the review's list and the held files, which `put_back` returns on Write the copy.
pub(crate) fn hold_back(plan: &mut WritePlan) -> (Vec<DefaultCopy>, Vec<StagedMix>) {
    let marked: Vec<(String, Mark)> = plan
        .mixes
        .iter()
        .filter(|mix| !mix.is_reused())
        .filter_map(|mix| Some((file_name(mix), mix.default_copy.clone()?)))
        .collect();
    if marked.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let names: BTreeSet<String> = marked.iter().map(|(name, _)| name.to_ascii_lowercase()).collect();
    let (held, kept) = std::mem::take(&mut plan.mixes)
        .into_iter()
        .partition(|mix| names.contains(&file_name(mix).to_ascii_lowercase()));
    plan.mixes = kept;
    let listing = plan.folder_listing_after_writes();
    let hits: Vec<(String, Hitsounds)> = plan
        .files
        .iter()
        .filter_map(|planned| match decompile(&planned.file, &listing, &|| false, &mut |_, _| {}) {
            Decompiled::Done(hits) => Some((difficulty_name(&planned.path), hits)),
            _ => None,
        })
        .collect();
    let mut seen = BTreeSet::new();
    let copies = marked
        .into_iter()
        .filter(|(name, _)| seen.insert(name.to_ascii_lowercase()))
        .map(|(name, mark)| {
            let slot = dawsu_hitsounding::rules::read_sample_file_name(&name);
            let mut moments: Vec<(String, f64)> = hits
                .iter()
                .flat_map(|(difficulty, hits)| {
                    hits.moments()
                        .iter()
                        .filter(|m| slot.as_ref().is_some_and(|slot| m.hits().any(|h| h == slot)))
                        .map(move |m| (difficulty.clone(), m.time().ms()))
                })
                .collect();
            moments.sort_by(|a, b| a.1.total_cmp(&b.1));
            DefaultCopy {
                sound: sound_words(&mark.sound),
                reason: reason_words(mark.reason).into(),
                left_out: left_out_words(&name, &mark.sound, slot.as_ref()),
                file_name: name,
                moments,
            }
        })
        .collect();
    (copies, held)
}

/// Puts the held copies the mapper chose to write (`write`, file names) back into the plan and
/// answers their names, in plan order.
pub(crate) fn put_back(plan: &mut WritePlan, held: Vec<StagedMix>, write: &BTreeSet<String>) -> Vec<String> {
    let mut names = Vec::new();
    for mix in held.into_iter().filter(|mix| write.contains(&file_name(mix))) {
        if !names.contains(&file_name(&mix)) {
            names.push(file_name(&mix));
        }
        plan.mixes.push(mix);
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
                _ => "slider sound",
            };
            format!("{set} {role}")
        }
        SampleIdentity::File(name) => name.clone(),
    }
}

/// Why a hit needs its sounds in one file, in mapper words. Also the open-map problem wording.
pub fn reason_words(reason: Option<MixReason>) -> &'static str {
    match reason {
        Some(MixReason::VolumesDiffer) => "Its sounds play at different volumes, and one hit has only one volume.",
        Some(MixReason::AdditionsDiffer) => {
            "Its additions use different sample sets or custom indexes, and one hit has only one addition set and one index."
        }
        Some(MixReason::NoHitnormal) => "It has additions but no hitnormal to carry them.",
        Some(MixReason::IndexesDiffer) => {
            "Its hitnormal and its additions use different custom indexes, and one hit has only one index."
        }
        Some(MixReason::OtherSound) => "It has a sound one hit cannot play next to the others.",
        None => "osu! cannot play this combination of sounds on one hit.",
    }
}

fn left_out_words(name: &str, sound: &SampleIdentity, slot: Option<&SampleIdentity>) -> String {
    let same = |a: &SampleIdentity, b: &SampleIdentity| match (a, b) {
        (SampleIdentity::Standard { set: s1, sound: r1, .. }, SampleIdentity::Standard { set: s2, sound: r2, .. }) => s1 == s2 && r1 == r2,
        _ => false,
    };
    match slot {
        Some(slot) if same(slot, sound) => format!(
            "Left out: {name} is not written. These hits keep their index, so players hear their skin's {} instead: the same default sound.",
            sound_words(sound)
        ),
        Some(slot) => format!(
            "Left out: {name} is not written. These hits keep their index, so players hear their skin's {} instead of the {}.",
            sound_words(slot),
            sound_words(sound)
        ),
        None => format!("Left out: {name} is not written. Players hear their skin's sound at these hits instead."),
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

    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:DIFF\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

    fn standard(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    /// A source whose hit at 1000 ms has a custom hitnormal at index 3 (`normal-hitnormal3.wav`),
    /// plus `extra` drawn on it, and a target with a circle at 1000 ms.
    fn mapset(name: &str, extra: SampleIdentity) -> (Scratch, Application, PathBuf) {
        let scratch = Scratch::new(name);
        std::fs::write(scratch.path("source.osu"), format!("{}256,192,1000,1,0,1:0:3:100:\n", MAP.replace("DIFF", "Source"))).unwrap();
        std::fs::write(scratch.path("target.osu"), format!("{}100,100,1000,1,0,0:0:0:0:\n", MAP.replace("DIFF", "Target"))).unwrap();
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        wav.extend([0x00, 0x20, 0x00, 0x20]);
        std::fs::write(scratch.path("normal-hitnormal3.wav"), wav).unwrap();
        let source = scratch.path("source.osu").canonicalize().unwrap();
        let target = scratch.path("target.osu").canonicalize().unwrap();
        let mut app = Application::headless();
        let data = source.parent().unwrap().join("data");
        app.data_root = data.clone();
        app.project_root = Some(data.join("projects"));
        app.request_open(source);
        wait_main(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        app.document.as_mut().unwrap().composer.add(1000.0, extra, 100, 1.0);
        (scratch, app, target)
    }

    fn wait_main(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "main job did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn preview(app: &mut Application, target: &Path) -> u64 {
        let options = crate::ExportOptions {
            targets: vec![target.to_path_buf()],
            copy: CopyOptions { leniency: 5.0, ..CopyOptions::default() },
            ..crate::ExportOptions::default()
        };
        let id = app.request_export_preview(options).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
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
        std::fs::read_dir(scratch.path("")).unwrap().flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| (entry.file_name().to_string_lossy().into_owned(), std::fs::read(entry.path()).unwrap()))
            .collect()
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
        assert_eq!(copy.moments, [("target".to_string(), 1000.0)]);
        assert!(copy.left_out.contains("the same default sound"), "{}", copy.left_out);
    }

    #[test]
    fn a_custom_sample_mixed_with_a_default_is_not_a_default_copy() {
        let (_scratch, mut app, target) = mapset("default-copy-mixed", standard(SampleSet::Soft, Hitsound::Normal, 1));
        preview(&mut app, &target);
        let status = app.export_status();
        let preview = status.preview.unwrap();
        assert!(preview.default_copies.is_empty(), "{:?}", preview.default_copies);
        assert_eq!(preview.plan.mix_paths().count(), 1, "the mix of the two hitnormals is still written");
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
}
