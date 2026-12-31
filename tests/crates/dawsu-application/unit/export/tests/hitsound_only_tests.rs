//! The Hitsound-only folder has every sound that its difficulties play.

use super::*;
use dawsu_foundation::safe_write::write_new;
use dawsu_hitsounding::rules::{ClientRules, object_samples_for};
use dawsu_osu_format::OsuFile;

/// Everything plays from number 5 of the drum set.
const DRUM: &str = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nVersion:DIFF\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[Variables]\n$sfx=sb/laser.wav\n\n[Events]\nSample,5000,0,\"sb/boom.wav\",80\n\n[TimingPoints]\n0,500,4,3,5,100,1,0\n\n[HitObjects]\n";
/// A clap, a clap of the soft set, a slider with a whistle and a tick, a sound of its own, a spinner.
const OBJECTS: &str = "256,192,1000,1,8,0:0:0:0:\n256,192,1500,1,8,0:2:0:0:\n100,100,2000,2,2,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\n256,192,4000,1,0,0:0:0:0:voice.wav\n256,192,4500,12,0,4900,0:0:0:0:\n";
const PLAIN: &str = "256,192,1000,1,0,0:0:0:0:\n";

struct Set {
    scratch: Scratch,
    app: Application,
}

impl Set {
    /// Source and Target with these objects, and `sounds` in the mapset.
    fn new(name: &str, [source, target]: [&str; 2], sounds: &[&str]) -> Self {
        let scratch = Scratch::new(name);
        let mapset = scratch.path("set");
        std::fs::create_dir_all(mapset.join("sb")).unwrap();
        for (difficulty, objects) in [("Source", source), ("Target", target)] {
            write_new(&mapset.join(format!("{difficulty}.osu")), (DRUM.replace("DIFF", difficulty) + objects).as_bytes()).unwrap();
        }
        for (n, sound) in sounds.iter().enumerate() {
            write_new(&mapset.join(sound), &wave(n)).unwrap();
        }
        let mut app = Application::headless();
        app.shell.data_root = scratch.path("data");
        app.doc_session.project_root = Some(scratch.path("data/projects"));
        app.request_open(mapset.join("Source.osu").canonicalize().unwrap());
        wait_main(&mut app);
        assert_eq!(app.shell.error, None);
        Self { scratch, app }
    }

    fn check(&mut self) -> u64 {
        let options = ExportOptions {
            targets: vec![self.scratch.path("set/Target.osu").canonicalize().unwrap()],
            write_mode: ExportWriteMode::HitsoundOnly,
            hitsound_only_dir: Some(self.scratch.path("out")),
            ..ExportOptions::default()
        };
        let id = self.app.request_export_preview(options).unwrap();
        wait_preview(&mut self.app);
        assert_eq!(self.app.export_status().error, None);
        id
    }

    fn write(&mut self, id: u64) {
        self.app.run_export(id).unwrap();
        wait_main(&mut self.app);
        assert_eq!((self.app.error(), self.app.export_status().write_error), (None, None));
    }

    fn export(&mut self) -> Vec<String> {
        let id = self.check();
        self.write(id);
        listing(&self.scratch.path("out"))
    }
}

/// The files in `folder`, sorted.
fn listing(folder: &std::path::Path) -> Vec<String> {
    crate::pending::listing(folder, &Default::default()).unwrap()
}

/// Sounds that differ from each other.
fn wave(n: usize) -> Vec<u8> {
    dawsu_export::mixdown::encode_wav16(&[0.1 + 0.02 * n as f32; 4096]).unwrap()
}

#[test]
fn every_sound_the_difficulties_play_arrives_and_no_other() {
    let sounds = [
        "Drum-HitClap5.WAV",
        "combobreak.wav",
        "drum-sliderslide5.wav",
        "drum-slidertick5.wav",
        "drum-sliderwhistle5.wav",
        "hitclap.wav",
        "sb/Boom.ogg",
        "spinnerspin.wav",
        "voice.wav",
    ];
    let mut set = Set::new("hitsound-only-every-sound", [OBJECTS; 2], &sounds);
    let mapset = set.scratch.path("set");
    for unused in ["drum-hitclap6.wav", "sb/unused.wav", "count1.png", "menu-background.jpg", "bg.png"] {
        write_new(&mapset.join(unused), b"unused").unwrap();
    }
    let out = set.export();
    let mut expected: Vec<&str> = sounds.to_vec();
    expected.push("Target.osu");
    expected.sort_unstable();
    assert_eq!(out, expected);
    for name in sounds {
        assert_eq!(std::fs::read(set.scratch.path("out").join(name)).unwrap(), std::fs::read(mapset.join(name)).unwrap(), "{name}");
    }

    let target = OsuFile::read(std::fs::read(set.scratch.path("out/Target.osu")).unwrap()).file;
    let there = listing(&mapset);
    for client in [ClientRules::Stable, ClientRules::Lazer] {
        let plays = |names: &[String]| object_samples_for(&target, names, client).into_iter().map(|sample| sample.plays).collect::<Vec<_>>();
        assert_eq!(plays(&out), plays(&there), "{client:?}");
    }
}

#[test]
fn a_storyboard_comes_along_only_when_it_plays_a_sound() {
    let mut set = Set::new("hitsound-only-storyboard", [PLAIN; 2], &["sb/laser.wav", "sb/boom.wav"]);
    let mapset = set.scratch.path("set");
    write_new(&mapset.join("sounds.osb"), b"[Events]\nSample,1000,0,\"$sfx\",80\n").unwrap();
    write_new(&mapset.join("pictures.osb"), b"[Events]\nSprite,Foreground,Centre,\"sb/a.png\",320,240\n").unwrap();
    assert_eq!(set.export(), ["Target.osu", "sb/boom.wav", "sb/laser.wav", "sounds.osb"], "the name of the sound is a variable of the difficulty");
}

#[test]
fn an_earlier_folder_gets_the_sounds_it_misses() {
    let mut set = Set::new("hitsound-only-again", [OBJECTS; 2], &["drum-hitclap5.wav"]);
    set.export();
    let clap = set.scratch.path("out/drum-hitclap5.wav");
    std::fs::remove_file(&clap).unwrap();
    set.export();
    assert_eq!(std::fs::read(clap).unwrap(), wave(0));
}

#[test]
fn a_new_sound_of_dawsu_goes_before_one_of_that_name_in_the_mapset() {
    // Source plays two sounds at once, which Export mixes into a new file.
    let two = "256,192,1000,1,0,1:0:3:0:\n300,192,1000,1,0,2:0:4:0:\n";
    let mut set = Set::new("hitsound-only-new-sound", [two, PLAIN], &["normal-hitnormal3.wav", "soft-hitnormal4.wav"]);
    let id = set.check();
    let plan = &set.app.export_status().preview.unwrap().plan;
    let new: Vec<(String, Vec<u8>)> = plan
        .mixes
        .iter()
        .filter(|mix| !mix.is_reused())
        .map(|mix| (mix.path.file_name().unwrap().to_str().unwrap().to_owned(), mix.wav_bytes().to_vec()))
        .collect();
    assert!(!new.is_empty(), "Export makes a sample file for this map");
    for (name, _) in &new {
        write_new(&set.scratch.path("set").join(name.to_uppercase()), b"another sound").unwrap();
    }
    set.write(id);
    let out = listing(&set.scratch.path("out"));
    for (name, bytes) in &new {
        assert_eq!(out.iter().filter(|there| there.eq_ignore_ascii_case(name)).collect::<Vec<_>>(), [name]);
        assert_eq!(std::fs::read(set.scratch.path("out").join(name)).unwrap(), *bytes);
    }
}
