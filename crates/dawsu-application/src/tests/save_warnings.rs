//! The warnings of the last Save come back with the difficulty it saved, and only with that one.

use super::*;
use dawsu_export::mixdown::encode_wav16;
use dawsu_hitsounding::MomentId;

struct Set {
    scratch: Scratch,
    app: Application,
}

/// A sound whose loudest part starts 12 ms in, after a quiet start that is not silence.
fn late(level: f32) -> Vec<u8> {
    let mut pcm = vec![0.01; 576 * 2];
    pcm.extend((0..4800 * 2).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()));
    encode_wav16(&pcm).unwrap()
}

fn normal(set: SampleSet, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(index) }
}

fn text(version: &str) -> String {
    let circles: String = [1000, 2000, 3000, 4000].map(|time| format!("256,192,{time},1,0,0:0:0:0:\n")).concat();
    format!(
        "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:{version}\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n{circles}256,192,5000,1,0,0:0:0:0:\n"
    )
}

/// [Aleph-1] with four late mixes on its first four circles, and [Normal] of the same mapset.
fn set(name: &str) -> Set {
    let scratch = Scratch::new(name);
    std::fs::create_dir(scratch.path("mapset")).unwrap();
    for version in ["Aleph-1", "Normal"] {
        std::fs::write(scratch.path(&format!("mapset/Song [{version}].osu")), text(version)).unwrap();
    }
    for (name, level) in [("kick.wav", 0.5), ("snare.wav", 0.2), ("normal-hitnormal3.wav", 0.6), ("soft-hitnormal3.wav", 0.2), ("soft-hitnormal4.wav", 0.3)] {
        std::fs::write(scratch.path(&format!("mapset/{name}")), late(level)).unwrap();
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, scratch.path("mapset/Song [Aleph-1].osu"));
    let file = |name: &str| SampleIdentity::File(name.into());
    let layers = [
        [normal(SampleSet::Soft, 4), normal(SampleSet::Normal, 3)],
        [file("kick.wav"), file("snare.wav")],
        [normal(SampleSet::Normal, 3), normal(SampleSet::Soft, 3)],
        [file("kick.wav"), normal(SampleSet::Soft, 3)],
    ];
    app.doc_session.document.as_mut().unwrap().composer.apply("Hits", |hits| {
        for (i, layers) in layers.iter().enumerate() {
            hits.set_moment_state(MomentId(i), 70, layers.iter().map(|lane| (lane.clone(), 70)));
        }
    });
    Set { scratch, app }
}

impl Set {
    fn path(&self, version: &str) -> PathBuf {
        self.scratch.path(&format!("mapset/Song [{version}].osu"))
    }

    fn open(&mut self, version: &str) {
        let path = self.path(version);
        open(&mut self.app, path);
    }

    fn there_and_back(&mut self) {
        self.open("Normal");
        assert_eq!(self.listed(), [], "another difficulty never shows them");
        self.open("Aleph-1");
    }

    #[track_caller]
    fn save(&mut self) {
        self.app.save();
        wait(&mut self.app);
        assert_eq!(self.app.error(), None);
        assert!(!self.app.is_dirty());
    }

    fn quieter(&mut self) {
        self.app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(MomentId(4), 40));
    }

    fn listed(&self) -> Vec<(f64, String)> {
        self.app.output_problems().into_iter().map(|p| (p.time, p.message)).collect()
    }

    #[track_caller]
    fn saved(name: &str) -> (Self, Vec<(f64, String)>) {
        let mut set = set(name);
        set.save();
        let listed = set.listed();
        assert_eq!(listed.iter().map(|p| p.0).collect::<Vec<_>>(), [1000.0, 2000.0, 3000.0, 4000.0], "{listed:?}");
        (set, listed)
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.path("Aleph-1")).unwrap()
    }
}

#[test]
fn a_mix_reused_on_a_circle_first_plays_on_the_slider_head() {
    let scratch = Scratch::new("save-warning-first-slider-head");
    let map = scratch.path("mapset/Aleph.osu");
    std::fs::create_dir(map.parent().unwrap()).unwrap();
    let contents = sample_osu("Aleph", &["100,100,1000,2,0,L|200:100,1,140", "256,192,3000,1,0,0:0:0:0:"]);
    std::fs::write(&map, contents).unwrap();
    std::fs::write(map.with_file_name("kick.wav"), late(0.5)).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map);
    app.doc_session.document.as_mut().unwrap().composer.apply("Add kick", |hits| {
        for id in [MomentId(0), MomentId(2)] {
            hits.add_hit_with_volume(id, SampleIdentity::File("kick.wav".into()), 100);
        }
    });
    let mut set = Set { scratch, app };
    set.save();
    let warnings = set.listed();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].0, 1000.0, "F8 should visit the first hit that plays the mix");
}

#[test]
fn the_warnings_come_back_with_the_difficulty_and_stay_after_an_unchanged_save() {
    let (mut set, listed) = Set::saved("save-warnings-back");
    let bytes = set.bytes();
    set.save();
    assert_eq!(set.listed(), listed, "an unchanged Save makes nothing new, so the warnings still hold");
    for _ in 0..2 {
        set.there_and_back();
        assert_eq!(set.listed(), listed);
        assert!(!set.app.is_dirty() && !set.app.save_problem_review() && set.app.shown_problem().is_none());
        set.save();
        assert_eq!(set.listed(), listed);
    }
    assert_eq!(set.bytes(), bytes);
}

#[test]
fn f8_goes_through_the_returned_warnings_in_time_order() {
    let (mut set, _) = Set::saved("save-warnings-f8");
    set.there_and_back();
    let mut at = Vec::new();
    for command in ["nextProblem", "nextProblem", "nextProblem", "nextProblem", "nextProblem", "previousProblem"] {
        set.app.command(command);
        at.push(set.app.position_ms());
    }
    assert_eq!(at, [1000.0, 2000.0, 3000.0, 4000.0, 1000.0, 4000.0]);
}

#[test]
fn an_edit_hides_the_warnings_until_the_saved_difficulty_is_open_again() {
    let (mut set, listed) = Set::saved("save-warnings-edit");
    set.there_and_back();
    set.quieter();
    assert_eq!(set.listed(), []);
    let other = set.path("Normal");
    set.app.request_open(other);
    set.app.discard_and_open();
    wait(&mut set.app);
    assert_eq!(set.listed(), []);
    set.open("Aleph-1");
    assert_eq!(set.listed(), listed);
}

#[test]
fn a_later_save_replaces_the_warnings() {
    let (mut set, _) = Set::saved("save-warnings-superseded");
    set.quieter();
    set.save();
    let own = set.listed();
    assert_eq!(own, [], "this Save made no mix");
    set.there_and_back();
    assert_eq!(set.listed(), own);
}

#[test]
fn a_failed_save_leaves_the_warnings_of_the_last_one() {
    let (mut set, listed) = Set::saved("save-warnings-failed");
    set.quieter();
    let saved = set.bytes();
    // Another program changed the file, so Save refuses.
    std::fs::write(set.path("Aleph-1"), [saved.as_slice(), b"\n"].concat()).unwrap();
    set.app.save();
    wait(&mut set.app);
    assert!(set.app.error().is_some());
    set.app.clear_error();
    std::fs::write(set.path("Aleph-1"), &saved).unwrap();
    let other = set.path("Normal");
    set.app.request_open(other);
    set.app.discard_and_open();
    wait(&mut set.app);
    set.open("Aleph-1");
    assert_eq!(set.listed(), listed);
}

#[test]
fn a_difficulty_or_mix_changed_outside_shows_no_warnings() {
    let (mut set, _) = Set::saved("save-warnings-outside-map");
    let bytes = set.bytes();
    set.open("Normal");
    std::fs::write(set.path("Aleph-1"), [bytes.as_slice(), b"\n"].concat()).unwrap();
    set.open("Aleph-1");
    assert_eq!(set.listed(), []);

    let (mut set, listed) = Set::saved("save-warnings-outside-mix");
    let mix = listed[0].1.split(": ").next().unwrap().to_owned();
    set.open("Normal");
    std::fs::write(set.scratch.path(&format!("mapset/{mix}")), late(0.4).repeat(2)).unwrap();
    set.open("Aleph-1");
    assert_eq!(set.listed(), []);
}

#[test]
fn a_replaced_mix_with_the_same_length_and_timestamp_drops_its_old_warning() {
    let (mut set, listed) = Set::saved("save-warnings-same-stamp");
    let mix = listed[0].1.split(": ").next().unwrap();
    let path = set.scratch.path(&format!("mapset/{mix}"));
    set.open("Normal");
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let last = bytes.last_mut().unwrap();
    *last ^= 1;
    std::fs::write(&path, bytes).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
    set.open("Aleph-1");
    assert!(set.listed().is_empty(), "a replacement is not the file that triggered the warning");
}

#[test]
fn another_hs_mode_shows_no_warnings() {
    let (mut set, _) = Set::saved("save-warnings-hs");
    set.app.set_hs_mode(true);
    assert_eq!(set.listed(), []);
    set.there_and_back();
    assert!(set.app.document().unwrap().hs_mode);
    assert_eq!(set.listed(), []);
}

/// Without the project the layers do not come back, so nothing shows that the hits are the saved ones.
#[test]
fn unverified_warnings_say_that_they_are_of_the_last_save() {
    let (mut set, listed) = Set::saved("save-warnings-old");
    set.open("Normal");
    set.app.doc_session.project_root = Some(set.scratch.path("elsewhere"));
    set.open("Aleph-1");
    let old: Vec<_> = listed.into_iter().map(|(time, message)| (time, format!("From the last Save: {message}"))).collect();
    assert_eq!(set.listed(), old);
    set.save();
    assert_eq!(set.listed(), old, "said once");
}

#[test]
fn an_export_leaves_the_warnings_of_the_save() {
    let (mut set, listed) = Set::saved("save-warnings-export");
    let options = crate::ExportChoices::default().options(set.app.export_targets());
    let preview = set.app.request_export_preview(options).unwrap();
    until(&mut set.app, "the preview", |app| app.export_status().preview.is_some());
    set.app.run_export(preview).unwrap();
    wait(&mut set.app);
    assert_eq!(set.app.error(), None);
    assert_ne!(std::fs::read_to_string(set.path("Normal")).unwrap(), text("Normal"), "the export wrote it");
    assert_eq!(set.listed(), listed);
    set.there_and_back();
    assert_eq!(set.listed(), listed);
}
