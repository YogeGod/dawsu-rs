//! Tasks 13, 14 and 16 of the project file plan: what Export to osu! does to each difficulty and
//! sound, and a write that stops halfway. The window's own steps are in `open_project`.

use super::round_trip::wave;
use super::*;
use crate::project_file::to_osu::{self, Choices, Plan, Request, State};
use dawsu_osu_format::OsuFile;
use std::cell::Cell;

const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nSampleSet: Soft\nMode: 0\n\n[Metadata]\nTitle:Song\nArtist:Artist\nCreator:Mapper\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[Events]\nSample,1250,0,\"tick.wav\",70\n\n[TimingPoints]\n0,500,4,2,0,70,1,0\n\n[HitObjects]\n";
/// A circle with a clap of index 2, and a plain one.
const CLAP: &str = "256,192,1000,1,8,2:2:2:0:\n";
const PLAIN: &str = "256,192,1500,1,0,0:0:0:0:\n";

/// A project folder and the map in osu! it was made from.
struct Desk {
    scratch: Scratch,
    computer: Computer,
    origin: Origin,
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
        let imported = files.iter().map(|(name, bytes)| ((*name).to_owned(), dawsu_foundation::digest::sha256_hex(bytes))).collect();
        let origin = Origin { project_id: "01234567-89ab-4cde-8f01-23456789abcd".into(), imported, left_out_videos: Vec::new() };
        Self { scratch, computer, origin }
    }

    fn project(&self, name: &str) -> PathBuf {
        self.scratch.path("project").join(name)
    }

    fn osu(&self, name: &str) -> PathBuf {
        self.scratch.path("osu").join(name)
    }

    /// Changes a text file.
    fn edit(&self, path: &Path, from: &str, to: &str) {
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.contains(from), "{from:?} is in {text}");
        std::fs::write(path, text.replace(from, to)).unwrap();
    }

    fn with<T>(&self, run: impl FnOnce(&Request<'_>) -> T) -> T {
        let (project, folder) = (self.scratch.path("project").canonicalize().unwrap(), self.scratch.path("osu").canonicalize().unwrap());
        let defaults = self.scratch.path("defaults");
        run(&Request { project: &project, folder: &folder, origin: &self.origin, roots: self.computer.roots(), defaults: &defaults })
    }

    fn plan(&self, choices: &Choices) -> Plan {
        self.with(|request| to_osu::plan(request, choices, RUN, &mut |_, _| {})).unwrap()
    }

    fn write(&self, plan: &Plan, cancel: &dyn Fn() -> bool) -> Result<(), String> {
        self.with(|request| to_osu::write(request, plan, &self.scratch.path("data/backups"), cancel, &mut |_, _| {}))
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
    Choices { difficulties: BTreeMap::from([(difficulty.to_owned(), true)]), replace_sounds: false }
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
}

#[test]
fn hits_without_an_object_in_osu_are_counted() {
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
    desk.edit(&desk.osu("hard.osu"), "\"tick.wav\",70\n", "\"tick.wav\",70\nSample,1300,0,\"theirs.wav\",70\n");
    desk.edit(&desk.project("hard.osu"), "Sample,1250,0,\"tick.wav\",70\n", "Sample,1375,0,\"tick.wav\",40\n");
    for _ in 0..2 {
        desk.export();
        let hard = text(&desk.osu("hard.osu"));
        let events: Vec<&str> = hard.lines().filter(|line| line.starts_with("Sample,")).collect();
        assert_eq!(events.len(), 2, "{events:?}");
        assert!(events.iter().any(|line| line.starts_with("Sample,1300,0,\"theirs.wav\"")), "{events:?}");
        assert!(events.iter().any(|line| line.starts_with("Sample,1375,0,\"tick.wav\",40")), "{events:?}");
    }
}

// Task 14: sounds.

#[test]
fn a_missing_sound_is_added_and_an_own_one_replaced() {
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

    let plan = desk.plan(&Choices { replace_sounds: true, ..Choices::default() });
    assert!(plan.can_export());
    desk.write(&plan, RUN).unwrap();
    assert_eq!(std::fs::read(desk.osu("soft-hitclap2.wav")).unwrap(), wave(200));
    assert!(tree(&desk.scratch.path("data/backups")).values().any(|file| *file == wave(999)), "the other sound is in the backups");
    assert!(desk.plan(&Choices::default()).conflicts.is_empty());
}

#[test]
fn earlier_sounds_are_listed_and_never_deleted() {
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

// Task 16: an Export that stops.

#[test]
fn an_export_that_stops_halfway_puts_everything_back() {
    let desk = Desk::new("to-osu-stops");
    std::fs::remove_file(desk.osu("tick.wav")).unwrap();
    std::fs::write(desk.project("soft-hitclap2.wav"), wave(210)).unwrap();
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    desk.edit(&desk.project("easy.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    desk.computer.save_session(&desk.project("hard.osu"), |session| session.wave_gain = Some(2.0));
    let records = || ["projects", "project-links", "keysounds-projects", "export-manifests"].map(|name| tree(&desk.scratch.path("data").join(name)));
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
    std::fs::write(&links, b"a file where the folder should be").unwrap();
    assert!(desk.write(&plan, RUN).is_err());
    assert_eq!(tree(&desk.scratch.path("osu")), before);
    std::fs::remove_file(links).unwrap();

    desk.write(&plan, RUN).unwrap();
    assert_eq!(text(&desk.osu("hard.osu")), text(&desk.project("hard.osu")));
    assert_eq!(desk.computer.session(&desk.osu("hard.osu")).wave_gain, Some(2.0), "the session came along");
}

#[test]
fn a_file_that_osu_saved_after_the_check_is_never_overwritten() {
    let desk = Desk::new("to-osu-late");
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    let plan = desk.plan(&Choices::default());
    desk.edit(&desk.osu("hard.osu"), PLAIN, "300,192,1500,1,0,0:0:0:0:\n");
    let before = tree(&desk.scratch.path("osu"));
    let error = desk.write(&plan, RUN).unwrap_err();
    assert!(error.contains("hard.osu changed since the check"), "{error}");
    assert_eq!(tree(&desk.scratch.path("osu")), before);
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
