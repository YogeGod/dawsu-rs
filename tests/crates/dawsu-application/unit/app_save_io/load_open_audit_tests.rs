use crate::Application;
use crate::tests::open;

const MAP: &str = "osu file format v14\n[General]\nAudioFilename: SONG\nMode:0\n[Metadata]\nVersion:VERSION\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

#[test]
fn opening_warns_about_sample_set_0_and_mp3_hitsounds_and_changes_no_file() {
    // Sample set 0 plays Soft, as in osu!stable.
    let scratch = dawsu_test_support::Scratch::new("open-zero-bank");
    let path = scratch.path("Test [Normal].osu");
    let source = MAP.replace("4,1,0,100", "4,0,0,100");
    std::fs::write(&path, &source).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, path.clone());
    assert!(app.warnings().iter().any(|w| w.contains("Soft in osu!stable")), "{:?}", app.warnings());
    let hits = app.document().unwrap().composer.hitsounds();
    let cues = dawsu_hitsounding::cue_list(hits, &[], &[]);
    assert!(matches!(cues[0].sample(), dawsu_foundation::SampleIdentity::Standard { set: dawsu_foundation::SampleSet::Soft, .. }));
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);

    // An MP3 hitsound gets a warning, the song of a difficulty never.
    let scratch = dawsu_test_support::Scratch::new("open-audit-mp3");
    let normal = scratch.path("Artist - Song (Mapper) [Normal].osu");
    std::fs::write(&normal, MAP.replace("SONG", "song_a.mp3").replace("VERSION", "Normal")).unwrap();
    let hard = scratch.path("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(&hard, MAP.replace("SONG", "song_b.mp3").replace("VERSION", "Hard")).unwrap();
    for name in ["song_a.mp3", "song_b.mp3", "soft-hitclap.mp3"] {
        std::fs::write(scratch.path(name), b"not real mp3 data").unwrap();
    }
    let before = std::fs::read(scratch.path("soft-hitclap.mp3")).unwrap();

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, normal);

    let mp3 = |w: &&String| w.contains("is an MP3");
    assert!(app.warnings().iter().filter(mp3).any(|w| w.contains("soft-hitclap.mp3") && w.contains("WAV or OGG")), "{:?}", app.warnings());
    assert!(!app.warnings().iter().filter(mp3).any(|w| w.contains("song_a.mp3") || w.contains("song_b.mp3")), "{:?}", app.warnings());
    assert_eq!(std::fs::read(scratch.path("soft-hitclap.mp3")).unwrap(), before, "open never edits files");
}
