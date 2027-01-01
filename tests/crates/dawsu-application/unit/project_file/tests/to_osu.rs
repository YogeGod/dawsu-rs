//! Tasks 13, 14 and 16 of the project file plan: what Export to osu! does to each difficulty and
//! sound, and a write that stops halfway. The window's own steps are in `open_project`.

use super::no_paths::use_every_path;
use super::*;
use crate::export::{last_export, transaction::settle::Clear};
use crate::export_manifest::{ExportOwnershipManifest, save_manifest};
use crate::original_snapshot;
use crate::pending::{Pending, PendingSample};
use crate::project_file::to_osu::{self, Affected, Choices, Plan, Request, State};
use crate::tests::cut_off::{COMPLETE, Stopped, UNSTARTED, look};
use crate::tests::{keysounds_elsewhere, wave};
use crate::tick_sounds::put_tick_sound;
use dawsu_foundation::{SampleSet, digest::sha256_hex};
use dawsu_hitsounding::tick_render::{TickSound, tick_pairs_at};
use dawsu_osu_format::OsuFile;
use std::cell::Cell;

mod newer;

const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nSampleSet: Soft\nMode: 0\n\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[Events]\nSample,1250,0,\"tick.wav\",70\n\n[TimingPoints]\n0,500,4,2,0,70,1,0\n\n[HitObjects]\n";
/// A circle with a clap of index 2, and a plain one.
const CLAP: &str = "256,192,1000,1,8,2:2:2:0:\n";
const PLAIN: &str = "256,192,1500,1,0,0:0:0:0:\n";

/// A project folder and the map in osu! it was made from.
struct Desk {
    scratch: Scratch,
    computer: Computer,
    origin: Origin,
    /// The folder in osu! that the Export goes to.
    target: &'static str,
    /// Where the keysounds of the Hard are, when it is open and they are not in dawsu!'s own place.
    keysounds: Option<PathBuf>,
}

impl Desk {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let computer = Computer::new(&scratch, "data");
        let files: [(&str, Vec<u8>); 6] = [
            ("hard.osu", format!("{HEAD}{CLAP}{PLAIN}").into_bytes()),
            ("easy.osu", format!("{HEAD}{PLAIN}").replace("Version:Hard", "Version:Easy").into_bytes()),
            ("audio.mp3", b"song".to_vec()),
            ("tick.wav", wave(100)),
            ("soft-hitclap2.wav", wave(200)),
            ("unused.wav", wave(300)),
        ];
        for folder in ["project", "osu"] {
            std::fs::create_dir_all(scratch.path(folder)).unwrap();
            for (name, bytes) in &files {
                std::fs::write(scratch.path(folder).join(name), bytes).unwrap();
            }
        }
        let imported = files.iter().map(|(name, bytes)| ((*name).to_owned(), sha256_hex(bytes))).collect();
        let origin = Origin { project_id: "01234567-89ab-4cde-8f01-23456789abcd".into(), imported, left_out_videos: Vec::new() };
        let made = to_osu::made_from(&scratch.path("osu"), &scratch.path("project"), &origin).unwrap();
        links::remember_export(&computer.data, &origin.project_id, made).unwrap();
        Self { scratch, computer, origin, target: "osu", keysounds: None }
    }

    fn project(&self, name: &str) -> PathBuf {
        self.scratch.path("project").join(name)
    }

    fn osu(&self, name: &str) -> PathBuf {
        self.scratch.path(self.target).join(name)
    }

    /// The folder in osu! as dawsu!'s own lists name it.
    fn folder(&self) -> PathBuf {
        self.scratch.path(self.target).canonicalize().unwrap()
    }

    /// Changes a text file.
    fn edit(&self, path: &Path, from: &str, to: &str) {
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.contains(from), "{from:?} is in {text}");
        std::fs::write(path, text.replace(from, to)).unwrap();
    }

    fn with<T>(&self, run: impl FnOnce(&Request<'_>) -> T) -> T {
        let (project, folder) = (self.scratch.path("project").canonicalize().unwrap(), self.folder());
        let defaults = self.scratch.path("defaults");
        let open_keysounds = self.keysounds.as_deref().map(|path| ("hard.osu", path));
        run(&Request { project: &project, folder: &folder, origin: &self.origin, roots: self.computer.roots(), defaults: &defaults, open_keysounds })
    }

    fn plan(&self, choices: &Choices) -> Plan {
        self.with(|request| to_osu::plan(request, choices, RUN, &mut |_, _| {})).unwrap()
    }

    fn write(&self, plan: &Plan, cancel: &dyn Fn() -> bool) -> Result<(), String> {
        self.with(|request| to_osu::write(request, plan, &self.scratch.path("data/backups"), cancel, &mut |_, _| {}))
    }

    /// What Export to other difficulties would have written down for `map`.
    fn save_last_export(&self, map: &Path, wrote: &str) {
        let record = last_export::encode(wrote.as_bytes(), &Default::default()).unwrap();
        last_export::save(&self.computer.data, &map.canonicalize().unwrap(), &record).unwrap();
    }

    fn last_export(&self, map: &Path) -> Option<Vec<u8>> {
        std::fs::read(last_export::path(&self.computer.data, &map.canonicalize().unwrap()).unwrap()).ok()
    }

    /// The usual Export, with every choice as it comes.
    fn export(&self) -> Plan {
        let plan = self.plan(&Choices::default());
        self.write(&plan, RUN).unwrap();
        plan
    }
}

fn states(plan: &Plan) -> Vec<(&str, State, bool)> {
    plan.difficulties.iter().map(|row| (row.name.as_str(), row.state, row.chosen)).collect()
}

fn on(difficulty: &str) -> Choices {
    Choices { difficulties: BTreeMap::from([(difficulty.to_owned(), true)]), ..Choices::default() }
}

/// The mapper agrees to everything that `plan` names.
fn agreed(plan: &Plan) -> Choices {
    Choices { agreed: plan.to_agree(), ..Choices::default() }
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

// Task 13: difficulties.

#[test]
fn a_map_that_osu_did_not_change_gets_the_whole_file_every_time() {
    let desk = Desk::new("to-osu-whole");
    let start = desk.plan(&Choices::default());
    assert_eq!(states(&start), [("Easy", State::Same, true), ("Hard", State::Same, true)]);
    assert_eq!(start.changed_difficulties(), 0, "nothing was changed yet");

    for volume in ["50", "60", "70"] {
        std::fs::write(desk.project("hard.osu"), format!("{HEAD}{CLAP}{PLAIN}").replace(":0:\n", &format!(":{volume}:\n"))).unwrap();
        let plan = desk.plan(&Choices::default());
        assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Same, true)]);
        assert_eq!(plan.changed_difficulties(), 1, "only the changed one");
        desk.write(&plan, RUN).unwrap();
        assert_eq!(text(&desk.osu("hard.osu")), text(&desk.project("hard.osu")));
        assert_eq!(desk.plan(&Choices::default()).changed_difficulties(), 0);
    }
    assert!(tree(&desk.scratch.path("data/backups")).values().any(|file| *file == format!("{HEAD}{CLAP}{PLAIN}").into_bytes()), "a backup");

    // Also after a difficulty sat out one Export.
    let desk = Desk::new("to-osu-sits-out");
    let clapped = "256,192,1500,1,8,2:2:2:0:\n";
    desk.edit(&desk.project("hard.osu"), PLAIN, clapped);
    desk.export();
    let hard = text(&desk.osu("hard.osu"));
    desk.edit(&desk.project("hard.osu"), "Sample,1250,", "Sample,1260,");
    desk.edit(&desk.project("easy.osu"), PLAIN, clapped);
    let without = Choices { difficulties: BTreeMap::from([("hard.osu".to_owned(), false)]), ..Choices::default() };
    desk.write(&desk.plan(&without), RUN).unwrap();
    assert_eq!(text(&desk.osu("hard.osu")), hard, "it stays as it is");
    let plan = desk.export();
    assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Same, true)], "it is still known");
    assert_eq!(text(&desk.osu("hard.osu")), text(&desk.project("hard.osu")));
}

#[test]
fn a_difficulty_changed_in_osu_keeps_its_circles_and_takes_the_hitsounds() {
    let desk = Desk::new("to-osu-hitsounds");
    let added = "100,100,2000,1,4,0:0:0:0:\n";
    let theirs = text(&desk.osu("hard.osu")) + added;
    std::fs::write(desk.osu("hard.osu"), &theirs).unwrap();
    // The second circle claps, too, and the first one stops: three Exports in a row.
    for (first, second) in [("1,8,2:2:2:0:", "1,8,2:2:2:0:"), ("1,0,0:0:0:0:", "1,8,2:2:2:0:"), ("1,8,2:2:2:0:", "1,0,0:0:0:0:")] {
        std::fs::write(desk.project("hard.osu"), format!("{HEAD}256,192,1000,{first}\n256,192,1500,{second}\n")).unwrap();
        let plan = desk.export();
        assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Changed, true)], "still only the hitsounds");
        let hard = &plan.difficulties[1];
        assert_eq!((hard.no_object, hard.left_out, &hard.problem), (0, 0, &None));
        let map = OsuFile::read(std::fs::read(desk.osu("hard.osu")).unwrap()).file;
        let claps: Vec<bool> = map.hit_objects().iter().map(|object| object.hitsound() & 8 != 0).collect();
        assert_eq!(claps, [first.starts_with("1,8"), second.starts_with("1,8"), false]);
        assert!(text(&desk.osu("hard.osu")).contains(added), "the new circle and its whistle stay");
        assert_eq!(desk.plan(&Choices::default()).changed_difficulties(), 0, "a second Export has nothing to do");
    }

    // A hit whose circle moved away is counted.
    let desk = Desk::new("to-osu-no-object");
    desk.edit(&desk.osu("hard.osu"), "192,1000", "192,1100");
    let plan = desk.plan(&Choices::default());
    let hard = &plan.difficulties[1];
    assert_eq!((hard.state, hard.no_object), (State::Changed, 1));
}

#[test]
fn new_missing_and_renamed_difficulties() {
    let desk = Desk::new("to-osu-names");
    // osu! renamed the file, because the artist changed.
    std::fs::rename(desk.osu("hard.osu"), desk.osu("other - Song (Mapper) [Hard].osu")).unwrap();
    desk.edit(&desk.osu("other - Song (Mapper) [Hard].osu"), "Artist:Artist", "Artist:Other");
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    std::fs::remove_file(desk.osu("easy.osu")).unwrap();
    std::fs::write(desk.osu("extra.osu"), format!("{HEAD}{PLAIN}").replace("Version:Hard", "Version:Extra")).unwrap();
    let extra = text(&desk.osu("extra.osu"));

    let plan = desk.export();
    assert_eq!(states(&plan), [("Easy", State::Missing, false), ("Hard", State::Changed, true), ("Extra", State::OnlyInOsu, false)]);
    assert!(!desk.osu("easy.osu").exists() && !desk.osu("hard.osu").exists(), "nothing comes back by itself");
    let renamed = text(&desk.osu("other - Song (Mapper) [Hard].osu"));
    assert!(renamed.contains("Artist:Other") && renamed.contains("256,192,1500,1,8,"), "{renamed}");
    assert_eq!(text(&desk.osu("extra.osu")), extra);

    desk.write(&desk.plan(&on("easy.osu")), RUN).unwrap();
    assert_eq!(text(&desk.osu("easy.osu")), text(&desk.project("easy.osu")), "it does when it is chosen");
}

#[test]
fn timed_sounds_of_the_project_follow_and_those_of_osu_stay() {
    let desk = Desk::new("to-osu-timed");
    std::fs::write(desk.osu("theirs.wav"), wave(900)).unwrap();
    // In osu!, the mapper added two: one with an own sound, and one with a sound of the project.
    let added = "\"tick.wav\",70\nSample,1300,0,\"theirs.wav\",70\nSample,1310,0,\"tick.wav\",70\n";
    desk.edit(&desk.osu("hard.osu"), "\"tick.wav\",70\n", added);
    let mut ours = "Sample,1250,0,\"tick.wav\",70\n".to_owned();
    for moved in ["Sample,1375,0,\"tick.wav\",40\n", "Sample,1400.5,0,\"tick.wav\",40\n", "Sample,1400.5,0,\"tick.wav\",40\n"] {
        if ours != moved {
            desk.edit(&desk.project("hard.osu"), &ours, moved);
        }
        let plan = desk.export();
        assert_eq!(plan.difficulties[1].timed_in_osu, 2, "the mapper sees that two stay");
        let hard = text(&desk.osu("hard.osu"));
        let mut events: Vec<&str> = hard.lines().filter(|line| line.starts_with("Sample,")).collect();
        events.sort_unstable();
        assert_eq!(events, ["Sample,1300,0,\"theirs.wav\",70", "Sample,1310,0,\"tick.wav\",70", moved.trim_end()]);
        assert_eq!(desk.plan(&Choices::default()).changed_difficulties(), 0);
        ours = moved.to_owned();
    }
}

#[test]
fn sliders_kiai_and_tick_sounds_go_with_only_the_hitsounds() {
    let desk = Desk::new("to-osu-sliders");
    // One second long, with a tick in the middle.
    let slider = "100,100,2000,2,0,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n";
    let map = format!("{HEAD}{PLAIN}{slider}");
    std::fs::write(desk.osu("hard.osu"), map.replace("0,500,4,2,0,70,1,0\n", "0,500,4,2,0,70,1,0\n1800,-100,4,2,0,70,0,1\n")).unwrap();
    let sound = TickSound { sample_set: SampleSet::Soft, custom_index: 2, volume: 60 };
    let project = |edges: &str, tick: Option<TickSound>| {
        let mut file = OsuFile::read(map.replace("280,0|0,0:0|0:0", edges).into_bytes()).file;
        put_tick_sound(&mut file, 2500.0, tick);
        std::fs::write(desk.project("hard.osu"), file.to_bytes()).unwrap();
    };
    std::fs::write(desk.project("soft-slidertick2.wav"), wave(400)).unwrap();
    for (edges, claps, tick) in [("280,8|0,2:2|0:0", true, Some(sound)), ("280,0|0,0:0|0:0", false, None), ("280,8|0,2:2|0:0", true, Some(sound))] {
        project(edges, tick);
        let plan = desk.export();
        let hard = &plan.difficulties[1];
        assert_eq!((hard.state, hard.no_object, hard.left_out, &hard.problem), (State::Changed, 0, 0, &None));
        let file = OsuFile::read(std::fs::read(desk.osu("hard.osu")).unwrap()).file;
        let ticks: Vec<TickSound> = tick_pairs_at(&file, &[2500.0]).into_iter().map(|(_, pair)| pair.sound).collect();
        assert_eq!(ticks, Vec::from_iter(tick));
        let hard = text(&desk.osu("hard.osu"));
        assert_eq!(hard.contains("L|380:100,1,280,8|0,"), claps, "{hard}");
        assert!(hard.contains("1800,-100,4,2,0,70,0,1"), "the kiai of osu! stays: {hard}");
        assert_eq!(desk.plan(&Choices::default()).changed_difficulties(), 0, "a second Export has nothing to do");
    }
    assert!(desk.osu("soft-slidertick2.wav").exists());
}

#[test]
fn a_second_folder_and_back_never_overwrites_a_whole_difficulty() {
    let mut desk = Desk::new("to-osu-two-folders");
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    desk.export();
    std::fs::create_dir_all(desk.scratch.path("second")).unwrap();
    for (name, bytes) in tree(&desk.scratch.path("osu")) {
        std::fs::write(desk.scratch.path("second").join(name), bytes).unwrap();
    }
    desk.target = "second";
    desk.edit(&desk.project("hard.osu"), "1500,1,8,", "1500,1,4,");
    desk.export();
    desk.target = "osu";
    let plan = desk.export();
    assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Changed, true)], "what is there is not known any more");
    assert!(text(&desk.osu("hard.osu")).contains("256,192,1500,1,4,"), "the hitsounds still arrive");
}

#[test]
fn a_folder_of_another_map_starts_with_nothing_chosen() {
    let mut desk = Desk::new("to-osu-other-map");
    desk.target = "other";
    std::fs::create_dir_all(desk.scratch.path("other")).unwrap();
    std::fs::write(desk.osu("Other - Map (Mapper) [Hard].osu"), format!("{HEAD}{PLAIN}")).unwrap();
    std::fs::write(desk.osu("audio.mp3"), b"another song").unwrap();
    let plan = desk.plan(&Choices::default());
    assert!(plan.unknown_map && !plan.can_export());
    assert_eq!(states(&plan), [("Easy", State::Missing, false), ("Hard", State::Changed, false)]);
    assert!(desk.plan(&on("hard.osu")).can_export(), "the mapper can know better");
    // Two maps can have the same song or sound.
    std::fs::write(desk.osu("audio.mp3"), b"song").unwrap();
    std::fs::write(desk.osu("soft-hitclap2.wav"), wave(200)).unwrap();
    assert!(desk.plan(&Choices::default()).unknown_map);
    std::fs::rename(desk.osu("Other - Map (Mapper) [Hard].osu"), desk.osu("hard.osu")).unwrap();
    let plan = desk.plan(&Choices::default());
    assert!(!plan.unknown_map && plan.difficulties[1].chosen);
}

// Task 14: sounds.

#[test]
fn a_missing_sound_is_added_an_own_one_replaced_and_an_earlier_one_never_deleted() {
    let desk = Desk::new("to-osu-sounds");
    std::fs::remove_file(desk.osu("tick.wav")).unwrap();
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    let plan = desk.export();
    assert_eq!((plan.added.as_slice(), plan.replaced.as_slice()), (["tick.wav".to_owned()].as_slice(), ["soft-hitclap2.wav".to_owned()].as_slice()));
    assert!(plan.conflicts.is_empty() && plan.leftovers.is_empty() && plan.still_play.is_empty(), "{plan:?}");
    assert_eq!(std::fs::read(desk.osu("tick.wav")).unwrap(), wave(100));
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(210));

    std::fs::write(desk.project("soft-hitclap2.wav"), wave(220)).unwrap();
    assert_eq!(desk.export().replaced, ["soft-hitclap2.wav"], "the version of the last Export is the project's own");
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(220));

    // Earlier sounds are only listed.
    let desk = Desk::new("to-osu-leftovers");
    std::fs::remove_file(desk.project("unused.wav")).unwrap();
    // The project has another ending now, but osu! takes the .wav first.
    std::fs::rename(desk.project("soft-hitclap2.wav"), desk.project("soft-hitclap2.ogg")).unwrap();
    std::fs::write(desk.osu("theirs.wav"), wave(900)).unwrap();
    let plan = desk.export();
    assert_eq!(plan.added, ["soft-hitclap2.ogg"]);
    assert_eq!(plan.still_play, ["soft-hitclap2.wav"], "it plays in osu! and not in the project");
    assert_eq!(plan.leftovers, ["unused.wav"], "a sound that is not the project's is not named");
    assert!(desk.osu("unused.wav").exists() && desk.osu("soft-hitclap2.wav").exists());
}

#[test]
fn another_sound_in_osu_stops_the_export_until_the_mapper_replaces_it() {
    let desk = Desk::new("to-osu-conflict");
    std::fs::write(desk.osu("soft-hitclap2.wav"), wave(999)).unwrap();
    let before = tree(&desk.scratch.path("osu"));
    let plan = desk.plan(&Choices::default());
    assert_eq!(plan.conflicts, ["soft-hitclap2.wav"]);
    assert!(plan.blocked() && !plan.can_export());
    assert!(desk.write(&plan, RUN).is_err());
    assert_eq!(tree(&desk.scratch.path("osu")), before);

    let agreed = agreed(&plan);
    std::fs::write(desk.osu("tick.wav"), wave(998)).unwrap();
    assert!(desk.plan(&agreed).blocked(), "the mapper did not see this one yet");
    std::fs::write(desk.osu("tick.wav"), wave(100)).unwrap();
    let plan = desk.plan(&agreed);
    assert!(plan.can_export());
    desk.write(&plan, RUN).unwrap();
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(200));
    assert!(tree(&desk.scratch.path("data/backups")).values().any(|file| *file == wave(999)), "the other sound is in the backups");
    assert!(desk.plan(&Choices::default()).conflicts.is_empty());
}

#[test]
fn a_difficulty_that_stays_is_named_before_it_sounds_different() {
    let desk = Desk::new("to-osu-guest");
    std::fs::write(desk.osu("guest.osu"), format!("{HEAD}{CLAP}").replace("Version:Hard", "Version:Guest")).unwrap();
    std::fs::write(desk.osu("story.osb"), "[Events]\nSample,500,0,\"soft-hitclap2.wav\",70\n").unwrap();
    assert!(desk.plan(&Choices::default()).can_export(), "the same sounds change nothing in it");
    // Its clap changes, and under it plays a hitnormal that was osu!'s own before.
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    std::fs::write(desk.project("soft-hitnormal2.wav"), wave(211)).unwrap();
    let plan = desk.plan(&Choices::default());
    let sounds = vec!["soft-hitclap2.wav".to_owned(), "soft-hitnormal2.wav".to_owned()];
    let story = || Affected { difficulty: "story.osb".into(), sounds: vec!["soft-hitclap2.wav".into()] };
    assert_eq!(plan.affected, [Affected { difficulty: "Guest".into(), sounds: sounds.clone() }, story()]);
    assert!(plan.blocked() && plan.conflicts.is_empty());
    assert!(desk.write(&plan, RUN).is_err());
    assert!(!desk.osu("soft-hitnormal2.wav").exists());

    // The same for a difficulty of the project that is switched off.
    desk.edit(&desk.project("easy.osu"), PLAIN, CLAP);
    let mut without = Choices { difficulties: BTreeMap::from([("hard.osu".to_owned(), false)]), ..Choices::default() };
    let plan = desk.plan(&without);
    let [hard, guest] = ["Hard", "Guest"].map(|name| Affected { difficulty: name.into(), sounds: sounds.clone() });
    assert_eq!(plan.affected, [hard, guest, story()]);
    without.agreed = plan.to_agree();
    let guest = text(&desk.osu("guest.osu"));
    let plan = desk.plan(&without);
    // The mapper saves the guest difficulty in osu! before the click, so it can sound different now.
    std::fs::write(desk.osu("guest.osu"), format!("{guest}{PLAIN}")).unwrap();
    let error = desk.write(&plan, RUN).unwrap_err();
    assert!(error.contains("guest.osu changed since the check"), "{error}");
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(200));
    std::fs::write(desk.osu("guest.osu"), &guest).unwrap();
    desk.write(&plan, RUN).unwrap();
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(210));
    assert_eq!(text(&desk.osu("guest.osu")), guest);
}

#[test]
fn the_keysounds_come_along_and_a_place_that_works_is_never_lost() {
    let mut desk = Desk::new("to-osu-keysounds");
    desk.keysounds = Some(keysounds_elsewhere(&desk.scratch));
    desk.export();
    let there = |desk: &Desk| stores::keysounds_path(&desk.computer.roots(), &desk.folder().join("hard.osu"));
    assert!(text(&there(&desk)).contains("Elsewhere"), "also when they are not in dawsu!'s own place");
    assert!(!stores::keysounds_path(&desk.computer.roots(), &desk.folder().join("easy.osu")).exists(), "and only for the open difficulty");

    // The map in osu! plays plug-ins and files that the project can only name.
    std::fs::remove_file(there(&desk)).unwrap();
    use_every_path(&desk.computer, &desk.osu("hard.osu"), &desk.scratch.path("Grand Piano.sf2"), &desk.scratch.path("drums.ogg"));
    let (session, saved) = (desk.computer.session(&desk.osu("hard.osu")), text(&there(&desk)));
    let working = desk.project("hard.osu").canonicalize().unwrap();
    use_every_path(&desk.computer, &working, &desk.scratch.path("Grand Piano.sf2"), &desk.scratch.path("drums.ogg"));
    desk.computer.save_session(&working, |settings| {
        crate::project_file::session_without_paths(settings);
        settings.wave_gain = Some(2.0);
    });
    let ours = stores::keysounds_path(&desk.computer.roots(), &working);
    let named = crate::project_file::keysounds_without_paths(&std::fs::read(&ours).unwrap()).unwrap();
    std::fs::write(&ours, named).unwrap();
    desk.keysounds = None;
    desk.export();
    let after = desk.computer.session(&desk.osu("hard.osu"));
    assert_eq!(after.wave_gain, Some(2.0), "the rest of the session comes along");
    assert_eq!((after.drum_vst, after.mixer_fx, after.drum_stem_path), (session.drum_vst, session.mixer_fx, session.drum_stem_path));
    assert_eq!(text(&there(&desk)), saved);

    // Keysounds of a newer dawsu! stop the Export.
    {
        const FUTURE: &[u8] = br#"{"version": 99, "tracks": "somewhere else"}"#;
        let mut desk = Desk::new("to-osu-newer-keysounds");
        desk.keysounds = Some(keysounds_elsewhere(&desk.scratch));
        let theirs = stores::keysounds_path(&desk.computer.roots(), &desk.folder().join("hard.osu"));
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(&theirs, FUTURE).unwrap();
        desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
        let before = tree(&desk.scratch.path("osu"));
        let error = desk.write(&desk.plan(&Choices::default()), RUN).unwrap_err();
        assert!(error.contains("newer dawsu!"), "{error}");
        assert_eq!(std::fs::read(&theirs).unwrap(), FUTURE);
        assert_eq!(tree(&desk.scratch.path("osu")), before);
    }
}

/// Else a later Export between the difficulties in osu! would keep the project's hits as changes of
/// the mapper.
#[test]
fn what_export_to_other_difficulties_remembers_follows_the_difficulties() {
    let desk = Desk::new("to-osu-last-exports");
    for name in ["easy.osu", "hard.osu"] {
        desk.save_last_export(&desk.osu(name), "in osu!");
        desk.edit(&desk.project(name), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    }
    desk.save_last_export(&desk.project("easy.osu"), "in the project");
    desk.save_last_export(&desk.project("hard.osu"), "in the project");
    // The Hard gets only the hitsounds.
    desk.edit(&desk.osu("hard.osu"), "192,1000", "200,1000");
    let plan = desk.export();
    assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Changed, true)]);
    let ours = desk.last_export(&desk.project("easy.osu"));
    assert!(ours.is_some());
    assert_eq!(desk.last_export(&desk.osu("easy.osu")), ours, "it comes along");
    assert_eq!(desk.last_export(&desk.osu("hard.osu")), None, "the mapper is asked there first");

    // A project that never exported to its other difficulties.
    std::fs::remove_file(last_export::path(&desk.computer.data, &desk.project("easy.osu").canonicalize().unwrap()).unwrap()).unwrap();
    desk.export();
    assert_eq!(desk.last_export(&desk.osu("easy.osu")), ours, "nothing changed in osu!, so what is known there stays");
    desk.edit(&desk.project("easy.osu"), "1500,1,8,", "1500,1,4,");
    desk.export();
    assert_eq!(desk.last_export(&desk.osu("easy.osu")), None);
}

// Task 16: an Export that stops.

#[test]
fn an_export_that_stops_halfway_puts_everything_back() {
    let desk = Desk::new("to-osu-stops");
    std::fs::remove_file(desk.osu("tick.wav")).unwrap();
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    desk.edit(&desk.project("easy.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    desk.computer.save_session(&desk.project("hard.osu"), |session| session.wave_gain = Some(2.0));
    desk.save_last_export(&desk.project("hard.osu"), "in the project");
    desk.save_last_export(&desk.osu("easy.osu"), "in osu!");
    let made = PendingSample { name: "soft-hitclap2.wav".into(), sha256: sha256_hex(&wave(200)) };
    Pending::for_mapset(&desk.computer.data, &desk.folder()).ledger().unwrap().add(&[made]).unwrap();
    let records =
        || ["projects", "project-links", "keysounds-projects", "export-manifests", "created-samples"].map(|name| tree(&desk.scratch.path("data").join(name)));
    let (before, records_before) = (tree(&desk.scratch.path("osu")), records());
    let plan = desk.plan(&Choices::default());
    for stop in 1..=4 {
        let asked = Cell::new(0);
        let result = desk.write(&plan, &|| {
            asked.set(asked.get() + 1);
            // What a crash here would leave: the journal, and each file as it was.
            let locks = desk.scratch.path("data/mapset-locks");
            let paths: Vec<PathBuf> = std::fs::read_dir(locks).unwrap().map(|entry| entry.unwrap().path()).collect();
            assert!(paths.iter().any(|path| path.extension().is_some_and(|e| e == "journal")), "{paths:?}");
            let kept = tree(paths.iter().find(|path| path.is_dir()).unwrap());
            for name in ["hard.osu", "easy.osu", "soft-hitclap2.wav"] {
                assert!(kept.values().any(|file| *file == before[name]), "{name} can be put back");
            }
            asked.get() == stop
        });
        assert!(result.is_err(), "stopped before file {stop}");
        assert_eq!(tree(&desk.scratch.path("osu")), before, "stopped before file {stop}");
        assert_eq!(records(), records_before);
    }
    // A record that cannot be written stops it, too, after all the files.
    let links = desk.scratch.path("data/project-links");
    std::fs::remove_dir_all(&links).unwrap();
    std::fs::write(&links, b"a file where the folder should be").unwrap();
    assert!(desk.write(&plan, RUN).is_err());
    assert_eq!(tree(&desk.scratch.path("osu")), before);
    let after = records();
    assert_eq!((&after[0], &after[2..]), (&records_before[0], &records_before[2..]));
    std::fs::remove_file(links).unwrap();

    desk.write(&plan, RUN).unwrap();
    assert_eq!(text(&desk.osu("hard.osu")), text(&desk.project("hard.osu")));
    assert_eq!(desk.computer.session(&desk.osu("hard.osu")).wave_gain, Some(2.0), "the session came along");
}

#[test]
fn a_file_that_osu_saves_after_the_check_or_during_the_export_stays_and_the_rest_goes_back() {
    let desk = Desk::new("to-osu-late");
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    let plan = desk.plan(&Choices::default());
    desk.edit(&desk.osu("hard.osu"), PLAIN, "300,192,1500,1,0,0:0:0:0:\n");
    let before = tree(&desk.scratch.path("osu"));
    let error = desk.write(&plan, RUN).unwrap_err();
    assert!(error.contains("hard.osu changed since the check"), "{error}");
    assert_eq!(tree(&desk.scratch.path("osu")), before);

    let desk = Desk::new("to-osu-meanwhile");
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    for name in ["easy.osu", "hard.osu"] {
        desk.edit(&desk.project(name), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    }
    let mut before = tree(&desk.scratch.path("osu"));
    let (plan, asked) = (desk.plan(&Choices::default()), Cell::new(0));
    // The sound, the Easy, and then the Hard.
    let error = desk
        .write(&plan, &|| {
            asked.set(asked.get() + 1);
            if asked.get() == 3 {
                desk.edit(&desk.osu("hard.osu"), PLAIN, "300,192,1500,1,0,0:0:0:0:\n");
            }
            false
        })
        .unwrap_err();
    assert_eq!(asked.get(), 3);
    assert!(error.contains("hard.osu changed since the check") && !error.contains("Recovery required"), "{error}");
    before.insert("hard.osu".into(), format!("{HEAD}{CLAP}300,192,1500,1,0,0:0:0:0:\n").into_bytes());
    assert_eq!(tree(&desk.scratch.path("osu")), before, "what osu! saved stays, and the rest is as it was");
    let plan = desk.export();
    assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Changed, true)]);
}

#[test]
fn revert_to_original_and_its_undo_still_work_after_an_export() {
    let desk = Desk::new("to-osu-revert");
    let (data, folder) = (desk.computer.data.clone(), desk.folder());
    original_snapshot::capture_once(&data, &folder).unwrap();
    // dawsu! made the clap when the map was open there, before it was a project.
    let made = PendingSample { name: "soft-hitclap2.wav".into(), sha256: sha256_hex(&wave(200)) };
    let both = ExportOwnershipManifest { owned_samples: BTreeMap::from([(made.name.clone(), made.sha256.clone())]), ..Default::default() };
    save_manifest(&data, &folder, &both).unwrap();
    Pending::for_mapset(&data, &folder).ledger().unwrap().add(&[made]).unwrap();
    let original = text(&desk.osu("hard.osu"));
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    desk.export();
    let exported = tree(&folder);

    original_snapshot::restore(&data, &folder).unwrap();
    assert_eq!(text(&desk.osu("hard.osu")), original);
    original_snapshot::undo_revert(&data, &folder).unwrap();
    assert_eq!(tree(&folder), exported);

    // An Export of only a sound comes between the two.
    original_snapshot::restore(&data, &folder).unwrap();
    std::fs::write(desk.project("hard.osu"), &original).unwrap();
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(220)).unwrap();
    assert_eq!(desk.export().changed_difficulties(), 0);
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(220));
    original_snapshot::undo_revert(&data, &folder).unwrap();
    assert_eq!(tree(&folder), exported);
}

#[test]
fn only_a_map_outside_the_data_folder_can_be_the_target() {
    let desk = Desk::new("to-osu-folder");
    let data = desk.scratch.path("data");
    assert!(to_osu::check_folder(&data, &desk.scratch.path("osu")).is_ok());
    std::fs::create_dir_all(data.join("imports/1")).unwrap();
    std::fs::write(data.join("imports/1/hard.osu"), HEAD).unwrap();
    for (folder, says) in [(data.join("imports/1"), "own folders"), (desk.scratch.path("gone"), "not there")] {
        let error = to_osu::check_folder(&data, &folder).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    for name in ["hard.osu", "easy.osu"] {
        std::fs::remove_file(desk.osu(name)).unwrap();
    }
    let error = desk.with(|request| to_osu::plan(request, &Choices::default(), RUN, &mut |_, _| {})).unwrap_err();
    assert!(error.contains("no difficulty"), "{error}");
}

/// An Export of a sound that dawsu! made there earlier and of both difficulties, which ran to its end.
fn cut_off(name: &str) -> (Desk, Stopped) {
    let desk = Desk::new(name);
    let (data, folder) = (desk.computer.data.clone(), desk.folder());
    original_snapshot::capture_once(&data, &folder).unwrap();
    let made = PendingSample { name: "soft-hitclap2.wav".into(), sha256: sha256_hex(&wave(200)) };
    let both = ExportOwnershipManifest { owned_samples: BTreeMap::from([(made.name.clone(), made.sha256.clone())]), ..Default::default() };
    save_manifest(&data, &folder, &both).unwrap();
    Pending::for_mapset(&data, &folder).ledger().unwrap().add(&[made]).unwrap();
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    for name in ["easy.osu", "hard.osu"] {
        desk.edit(&desk.project(name), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    }
    let plan = desk.plan(&Choices::default());
    let export = Stopped::record(&data, &folder, |cancel| desk.write(&plan, cancel).unwrap());
    assert_eq!(export.changed(), [folder.join("soft-hitclap2.wav"), folder.join("easy.osu"), folder.join("hard.osu")]);
    (desk, export)
}

#[test]
fn an_export_that_was_cut_off_is_cleared_or_asks_and_never_blocks_the_next_one() {
    let (desk, export) = cut_off("to-osu-cut-off");
    let (data, folder) = (desk.computer.data.clone(), desk.folder());
    let complete = format!("{COMPLETE} The next Export can list its hits as your changes.");
    for (files, answer) in [
        (0, UNSTARTED),
        (1, r#"OnlySounds new ["soft-hitclap2.wav"] old ["easy.osu", "hard.osu"] changed []"#),
        (2, r#"Half new ["soft-hitclap2.wav", "easy.osu"] old ["hard.osu"] changed []"#),
        (3, complete.as_str()),
    ] {
        export.after(files);
        assert_eq!(look(&data, &folder, Clear::OnOpen), answer, "after {files} files");
    }

    let (desk, export) = cut_off("to-osu-cut-off-end");
    export.after(3);
    let plan = desk.plan(&Choices::default());
    assert_eq!(states(&plan), [("Easy", State::Same, true), ("Hard", State::Same, true)]);
    // dawsu!'s lists know what the sound holds now.
    original_snapshot::restore(&desk.computer.data, &desk.folder()).unwrap();
    // The write looks, too.
    export.after(0);
    let plan = desk.plan(&Choices::default());
    export.after(0);
    desk.write(&plan, RUN).unwrap();
}
