use crate::mapset_overview::PlaybackTarget;
use crate::tests::{SilentProcessor, until};
use crate::*;
use dawsu_test_support::Scratch;

fn lane(sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(0) }
}

fn diff(version: &str, objects: &str) -> String {
    format!(
        "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}"
    )
}

fn sorted(mut cues: Vec<drum_vst::DrumMidiCue>) -> Vec<drum_vst::DrumMidiCue> {
    cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
    cues
}

/// Clears the live schedule, runs `sync_audio` and reads back what it scheduled.
fn resync_and_read_back(app: &mut Application) -> Vec<drum_vst::DrumMidiCue> {
    let vst = app.plugins.drum_vst.as_ref().unwrap();
    vst.set_schedule(Vec::new());
    assert!(vst.scheduled_cues().is_empty());
    app.sync_audio();
    app.plugins.drum_vst.as_ref().unwrap().scheduled_cues()
}

#[test]
fn sync_audio_sends_the_playback_cues_to_the_drum_vst_schedule() {
    let scratch = Scratch::new("sync-audio-drum-vst-schedule");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let open = folder.join("Song (m) [Open].osu");
    let hard = folder.join("Song (m) [Hard].osu");
    std::fs::write(&open, diff("Open", "256,192,2000,1,0,0:0:0:0:\n256,192,1000,1,8,0:0:0:0:\n")).unwrap();
    std::fs::write(&hard, diff("Hard", "256,192,500,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n")).unwrap();

    let mut app = Application::headless();
    crate::tests::open(&mut app, open);
    let (mut handle, _source) =
        drum_vst::DrumVstLiveHandle::new("vst-test".into(), "Test Drum Kit".into(), "test-kit.vst3".into(), None, true, Box::new(SilentProcessor));
    handle.set_routed_notes(HashMap::from([(lane(Hitsound::Normal), 36), (lane(Hitsound::Clap), 38)]));
    app.plugins.drum_vst = Some(handle);
    let at = |cues: &[drum_vst::DrumMidiCue]| cues.iter().map(|c| (c.at_ms, c.note)).collect::<Vec<_>>();

    // The open difficulty is the playback target.
    let scheduled = resync_and_read_back(&mut app);
    assert_eq!(scheduled, sorted(app.playback_cues(app.document().unwrap()).1));
    assert_eq!(at(&scheduled), [(1000.0, 36), (1000.0, 38), (2000.0, 36)], "sorted by time");

    // A soloed closed difficulty is the playback target: its cues reach the schedule.
    app.request_mapset_overview(true, None);
    until(&mut app, "the overview rows", |a| !a.mapset_overview_in_flight() && a.mapset_overview().rows.len() == 2);
    let hard_row = app.mapset_overview().rows.iter().find(|r| r.version == "Hard").unwrap().path.clone();
    app.set_overview_solo(Some(hard_row.clone())).unwrap();
    until(&mut app, "the listen job", |a| !a.jobs.async_jobs.mapset_overview.playback.job_running());
    assert_eq!(app.playback_target(), PlaybackTarget::Soloed(hard_row));
    let scheduled = resync_and_read_back(&mut app);
    let (sounds, midi) = app.playback_cues(app.document().unwrap());
    assert!(sounds.is_empty(), "every lane is routed to the drum VST");
    assert_eq!(scheduled, sorted(midi));
    assert_eq!(at(&scheduled), [(500.0, 36), (1500.0, 36), (1500.0, 38)], "the soloed difficulty only");
}
