use super::*;

#[test]
fn sample_file_names_round_trip() {
    for (set, sound, index, name) in [
        (SampleSet::Soft, Sound::Hit(Hitsound::Clap), 1, "soft-hitclap.wav"),
        (SampleSet::Drum, Sound::Hit(Hitsound::Finish), 3, "drum-hitfinish3.wav"),
        (SampleSet::Normal, Sound::Slider(SliderSound::Tick), 2, "normal-slidertick2.wav"),
    ] {
        assert_eq!(sample_file_name(set, sound, CustomIndex::new(index)).as_deref(), Some(name));
        assert_eq!(read_sample_file_name(name), Some(SampleIdentity::Standard { set, sound, index: CustomIndex::new(index) }));
    }
    assert_eq!(sample_file_name(SampleSet::Soft, Sound::Hit(Hitsound::Clap), CustomIndex::new(0)), None);
    assert_eq!(read_sample_file_name("hitclap.wav"), None, "a bare name has no set");
    assert_eq!(read_sample_file_name("soft-hitclap1.wav"), None, "index 1 has no number");
    assert!(read_sample_file_name("SOFT-HITCLAP2.OGG").is_some());
}

#[test]
fn played_and_saved_volumes() {
    assert_eq!(played_volume(0), 5);
    assert_eq!(played_volume(150), 100);
    assert_eq!(saved_volume(2), 5);
    assert_eq!(saved_volume(40), 40);
}

fn sample(name: &str, bank: &str, index: i32) -> LegacySample {
    LegacySample::legacy(name, Some(bank), 50, false, index, false)
}

#[test]
fn index_0_plays_the_skin_even_when_the_file_exists() {
    let files = vec!["soft-hitclap.wav".to_string()];
    assert!(matches!(resolve_one(&sample("hitclap", "soft", 0), &files).plays, Plays::Skin { .. }));
}

#[test]
fn index_1_finds_the_file_then_the_bare_name() {
    let files = vec!["Soft-HitClap.WAV".to_string()];
    assert_eq!(resolve_one(&sample("hitclap", "soft", 1), &files).plays, Plays::BeatmapFile("Soft-HitClap.WAV".into()));
    let bare = vec!["hitclap.ogg".to_string()];
    assert_eq!(resolve_one(&sample("hitclap", "soft", 1), &bare).plays, Plays::BeatmapFile("hitclap.ogg".into()));
}

#[test]
fn index_2_never_plays_the_index_1_file() {
    let files = vec!["soft-hitclap.wav".to_string()];
    assert!(matches!(resolve_one(&sample("hitclap", "soft", 2), &files).plays, Plays::Skin { .. }));
    let files = vec!["soft-hitclap.wav".to_string(), "soft-hitclap2.mp3".to_string()];
    assert_eq!(resolve_one(&sample("hitclap", "soft", 2), &files).plays, Plays::BeatmapFile("soft-hitclap2.mp3".into()));
    let bare = vec!["hitclap.wav".to_string()];
    assert_eq!(resolve_one(&sample("hitclap", "soft", 2), &bare).plays, Plays::BeatmapFile("hitclap.wav".into()));
}

#[test]
fn the_extension_order_is_wav_mp3_ogg() {
    let files = vec!["soft-hitclap.ogg".to_string(), "soft-hitclap.mp3".to_string(), "soft-hitclap.wav".to_string()];
    assert_eq!(resolve_one(&sample("hitclap", "soft", 1), &files).plays, Plays::BeatmapFile("soft-hitclap.wav".into()));
    let files = vec!["soft-hitclap.ogg".to_string(), "soft-hitclap.mp3".to_string()];
    assert_eq!(resolve_one(&sample("hitclap", "soft", 1), &files).plays, Plays::BeatmapFile("soft-hitclap.mp3".into()));
}

#[test]
fn a_custom_file_plays_from_the_folder() {
    let files = vec!["dir/sub sample.ogg".to_string()];
    let s = LegacySample::file("dir/sub sample.ogg", 40);
    assert_eq!(resolve_one(&s, &files).plays, Plays::BeatmapFile("dir/sub sample.ogg".into()));
}

#[test]
fn other_modes_are_unsupported() {
    let read = OsuFile::read(b"osu file format v14\r\n\r\n[General]\r\nMode: 3\r\n".to_vec());
    assert_eq!(answer(&read.file, &[]), Answer::UnsupportedMode { mode: 3 });
}

#[test]
fn lane_name_project_key_identity_and_slot_name_round_trip() {
    let skin = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let idx1 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let idx3 = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Slider(SliderSound::Tick), index: CustomIndex::new(3) };
    let custom = SampleIdentity::File("sub/kick.wav".into());

    assert_eq!(slot_name(SampleSet::Normal, Hitsound::Normal), "normal-hitnormal");
    assert_eq!(slot_name(SampleSet::Soft, Hitsound::Clap), "soft-hitclap");
    assert_eq!(slot_name(SampleSet::Drum, Hitsound::Finish), "drum-hitfinish");

    assert_eq!(lane_name(&skin), "soft-hitclap");
    assert_eq!(lane_name(&idx1), "soft-hitclap");
    assert_eq!(lane_name(&idx3), "drum-slidertick3");
    assert_eq!(lane_name(&custom), "sub/kick.wav");

    assert_eq!(project_lane_key(&skin), "Skin|soft-hitclap");
    assert_eq!(project_lane_key(&idx1), "Standard|soft-hitclap.wav");
    assert_eq!(project_lane_key(&idx3), "Standard|drum-slidertick3.wav");
    assert_eq!(project_lane_key(&custom), "File|sub/kick.wav");

    assert_eq!(lane_identity("Skin|soft-hitclap"), Some(skin.clone()));
    assert_eq!(lane_identity("Standard|soft-hitclap.wav"), Some(idx1.clone()));
    assert_eq!(lane_identity("Standard|drum-slidertick3.wav"), Some(idx3.clone()));
    assert_eq!(lane_identity("File|sub/kick.wav"), Some(custom.clone()));
    assert_eq!(lane_identity("BeatmapFile|soft-hitclap.wav"), Some(idx1));
    assert_eq!(lane_identity("BeatmapFile|sub/kick.wav"), Some(custom));

    // Rejects unsafe paths and unsupported legacy prefixes.
    assert_eq!(lane_identity("File|../escape.wav"), None);
    assert_eq!(lane_identity("BeatmapFile|/abs.wav"), None);
    assert_eq!(lane_identity("Standard|../normal-hitnormal2.wav"), None);
    assert_eq!(lane_identity("StoryboardFile|kick.wav"), None);
    assert_eq!(lane_identity("NoPipe"), None);
}

#[test]
fn played_beatmap_files_collects_circle_and_slider_samples() {
    let raw = concat!(
        "osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n",
        "[TimingPoints]\n0,500,4,2,2,100,1,0\n[HitObjects]\n",
        "256,192,1000,1,8,0:0:2:0:\n",
        "100,100,2000,2,2,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\n",
    );
    let file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let folder = vec!["soft-hitclap2.wav".into(), "soft-sliderslide2.wav".into(), "unused.wav".into()];
    let played = played_beatmap_files(&file, &folder);
    assert!(played.contains("soft-hitclap2.wav"));
    assert!(played.contains("soft-sliderslide2.wav"));
    assert!(!played.contains("unused.wav"));
}
