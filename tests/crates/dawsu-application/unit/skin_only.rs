use crate::app_playback::cue_schedule::build_cues;
use crate::tests::wait;
use crate::*;
use dawsu_audio::ScheduledSound;
use dawsu_foundation::CustomIndex;
use dawsu_test_support::Scratch;

/// Soft sampleset on custom index 2; one circle with a clap (hitnormal plays too).
const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,2,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";

fn wave(frames: u16) -> Vec<u8> {
    let samples: Vec<i16> = (0..frames).map(|i| (i % 300) as i16 * 100).collect();
    dawsu_test_support::wav16(48_000, 1, &samples)
}

fn soft(sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

/// A map with `soft-hitclap2.wav` (100 frames) in its folder and a default sounds folder with
/// `soft-hitclap.wav` (300 frames) and `soft-hitnormal.wav` (500 frames).
fn open(scratch: &Scratch) -> Application {
    open_in(scratch, "map")
}

fn open_in(scratch: &Scratch, name: &str) -> Application {
    let folder = scratch.path(name);
    let defaults = scratch.path("defaults");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&defaults).unwrap();
    std::fs::write(folder.join("soft-hitclap2.wav"), wave(100)).unwrap();
    std::fs::write(defaults.join("soft-hitclap.wav"), wave(300)).unwrap();
    std::fs::write(defaults.join("soft-hitnormal.wav"), wave(500)).unwrap();
    let map = folder.join("Map.osu");
    std::fs::write(&map, MAP).unwrap();
    let mut app = Application::headless();
    app.shell.preferences.default_samples = defaults;
    crate::tests::open(&mut app, map);
    app
}

fn frames(clip: Option<&Arc<AudioClip>>) -> Option<usize> {
    clip.map(|c| c.samples.len() / c.channels)
}

/// The frame counts of the sounds playback schedules, as the WIRE'd closure gives them.
fn played_frames(app: &Application) -> Vec<usize> {
    let hits = app.document().unwrap().composer.hitsounds();
    let (sounds, _) = build_cues(app, hits, &[], |id| app.playback_clip(hits, id));
    let mut frames: Vec<usize> = sounds.iter().map(|s: &ScheduledSound| s.clip.samples.len() / s.clip.channels).collect();
    frames.sort_unstable();
    frames
}

#[test]
fn a_custom_index_clap_plays_the_skin_clap_only_while_skin_sounds_only_is_on() {
    let scratch = Scratch::new("skin-only-clap");
    let mut app = open(&scratch);
    let hits = app.document().unwrap().composer.hitsounds().clone();
    let clap2 = hits.lane(&soft(Hitsound::Clap, 2)).expect("soft clap 2 lane");
    assert_eq!(clap2.source, LaneSource::File("soft-hitclap2.wav".into()));
    // A map whose lanes never play the skin clap has none loaded: the flag's own clip plays.
    app.playback.samples.remove(&soft(Hitsound::Clap, 0));

    assert!(!app.skin_sounds_only());
    assert_eq!(played_frames(&app), [100, 500], "off: the mapset clap and the skin hitnormal");

    let revision = app.editor_view.view_revision;
    app.set_skin_sounds_only(true);
    assert!(app.skin_sounds_only());
    assert_ne!(app.editor_view.view_revision, revision, "the switch is a UI-visible change");
    assert_eq!(played_frames(&app), [300, 500], "on: the default soft-hitclap; hitnormal still plays");
    assert_eq!(skin_only::skin_identity(clap2), soft(Hitsound::Clap, 0));

    app.set_skin_sounds_only(false);
    assert_eq!(played_frames(&app), [100, 500], "off again: the mapset clap");
}

#[test]
fn skin_sounds_only_leaves_the_document_and_its_clips_alone() {
    let scratch = Scratch::new("skin-only-untouched");
    let mut app = open(&scratch);
    let hits_before = app.document().unwrap().composer.hitsounds().clone();
    let version = app.document().unwrap().composer.history.version();
    let clips_before: Vec<(SampleIdentity, Arc<AudioClip>)> = app.playback.samples.iter().map(|(id, clip)| (id.clone(), clip.clone())).collect();
    app.set_skin_sounds_only(true);
    let _ = played_frames(&app);
    // Save and Export read the document and `samples`; neither changed.
    assert_eq!(app.document().unwrap().composer.hitsounds(), &hits_before);
    assert_eq!(app.document().unwrap().composer.history.version(), version);
    assert_eq!(app.playback.samples.len(), clips_before.len());
    for (id, clip) in clips_before {
        assert!(Arc::ptr_eq(&app.playback.samples[&id], &clip), "{id:?} kept its clip");
    }
    let map = std::fs::read(scratch.path("map").join("Map.osu")).unwrap();
    assert_eq!(map, MAP, "nothing is written to disk");
}

/// Lane audition and the media preview (`listen_clip_for_lane`, their wiring lines).
#[test]
fn a_lane_audition_plays_the_skin_sound_only_while_skin_sounds_only_is_on() {
    let scratch = Scratch::new("skin-only-audition");
    let mut app = open(&scratch);
    let clap2 = soft(Hitsound::Clap, 2);
    assert_eq!(frames(app.listen_clip_for_lane(&clap2)), Some(100), "off: the mapset clap");
    assert!(Arc::ptr_eq(app.listen_clip_for_lane(&clap2).unwrap(), app.clip_for_lane(&clap2).unwrap()));
    app.set_skin_sounds_only(true);
    assert_eq!(frames(app.listen_clip_for_lane(&clap2)), Some(300), "on: the default soft-hitclap");
    assert_eq!(frames(app.listen_clip_for_lane(&soft(Hitsound::Normal, 2))), Some(500), "a skin lane is unchanged");
    assert_eq!(frames(app.clip_for_lane(&clap2)), Some(100), "sound grouping still reads the mapset clap");
    app.set_skin_sounds_only(false);
    assert_eq!(frames(app.listen_clip_for_lane(&clap2)), Some(100), "off again");
}

/// The Overview's soloed closed difficulty plays its own hits and clips (`listen_clip` with
/// those, its wiring line); the skin's sound comes from the flag's clips when it lacks one.
#[test]
fn a_closed_difficulty_plays_the_skin_sound_only_while_skin_sounds_only_is_on() {
    let scratch = Scratch::new("skin-only-closed");
    let mut app = open(&scratch);
    let hits = app.document().unwrap().composer.hitsounds().clone();
    let file = SampleIdentity::File("soft-hitclap2.wav".into());
    let closed: HashMap<SampleIdentity, Arc<AudioClip>> = HashMap::from([(file.clone(), app.playback.samples[&file].clone())]);
    assert_eq!(frames(app.listen_clip(&hits, &closed, &file)), Some(100), "off: its mapset clap");
    app.set_skin_sounds_only(true);
    assert_eq!(frames(app.listen_clip(&hits, &closed, &file)), Some(300), "on: the default soft-hitclap");
    let (sounds, _) = build_cues(&app, &hits, &[], |id| app.listen_clip(&hits, &closed, id).cloned());
    assert!(sounds.iter().any(|s| s.clip.samples.len() == 300), "the closed difficulty's cue plays the skin clap");
}

/// Save writes the same bytes with the flag on or off: the same edit is saved in two copies
/// of the map, one with Skin sounds only on.
#[test]
fn save_writes_the_same_bytes_with_skin_sounds_only_on_or_off() {
    let scratch = Scratch::new("skin-only-save");
    let mut saved = Vec::new();
    for (name, on) in [("off", false), ("on", true)] {
        let mut app = open_in(&scratch, name);
        app.set_skin_sounds_only(on);
        // A first open starts in Grid snap: snap to the object so the edit lands on it.
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Objects);
        let rows = app.document().unwrap().composer.lanes.len();
        let placed = (0..rows).find(|&row| app.paint_hits_on_lane(row, 900.0, 1100.0) > 0);
        assert!(placed.is_some(), "an edit to save");
        app.save();
        wait(&mut app);
        if app.save_review_pending() {
            app.answer_save_review(true);
            wait(&mut app);
        }
        assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
        assert_eq!(app.skin_sounds_only(), on);
        let folder = scratch.path(name);
        let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&path).unwrap()))
            .collect();
        files.sort();
        saved.push(files);
    }
    assert_ne!(saved[0].iter().find(|(n, _)| n == "Map.osu").unwrap().1, MAP, "the edit was saved");
    assert_eq!(saved[0], saved[1], "the mapset folder is byte-identical with the flag on or off");
}
