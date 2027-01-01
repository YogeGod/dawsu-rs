use super::{open, open_text, save_through_summary};
use crate::{
    Application,
    app_playback::cue_schedule::build_cues,
    drum_view::{DrumMapAction, DrumView},
    fill_accents::{Draft, Gesture, preview_gain},
};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_test_support::{Scratch, wav16};
use std::fs;

mod listen_drums;

#[test]
fn preview_uses_the_played_file_fader_and_the_logical_lane_loudness() {
    let s = Scratch::new("fill-fader");
    fs::write(s.path("soft-hitclap2.wav"), wav16(44100, 1, &[900; 128])).unwrap();
    let (mut app, _) =
        open_text(&s, "Backed.osu", "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,2,2,55,1,0\n[HitObjects]\n256,192,1000,1,8,2:2:2:55:\n");
    let file = SampleIdentity::File("soft-hitclap2.wav".into());
    app.set_lane_gain(file.clone(), 0.45);
    let hits = app.document().unwrap().composer.hitsounds();
    let lane = hits.moments()[0].hits().find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })).unwrap();
    assert_eq!(hits.lane(lane).unwrap().plays_as(), file);
    let (sounds, _) = build_cues(&app, hits, &[], |id| if id == &file { app.playback_clip(hits, id) } else { None });
    assert_eq!(sounds.len(), 1);
    assert_eq!(preview_gain(&app, lane, 55).unwrap(), sounds[0].gain);
}

const ROWS: [&str; 4] = ["snare.wav", "tom.wav", "floor.wav", "crash.wav"];
const LEVELS: [i32; 6] = [80, 55, 72, 48, 66, 85];
const TIMES: [i32; 6] = [42000, 42250, 42625, 42875, 43000, 43375];
fn file(i: usize) -> SampleIdentity {
    SampleIdentity::File(ROWS[i].into())
}

fn fixture(s: &Scratch) -> (Application, DrumView) {
    let mut map = String::from(
        "osu file format v14\n[General]\nMode:0\n[Metadata]\nTitle:Practice\nArtist:Example\nCreator:Mapper\nVersion:Drums\n[Difficulty]\nCircleSize:4\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n",
    );
    for (time, level) in TIMES.into_iter().zip(LEVELS) {
        map.push_str(&format!("64,192,{time},1,0,0:0:0:{level}:snare.wav\n"));
    }
    for (i, name) in ROWS.iter().enumerate() {
        fs::write(s.path(name), wav16(44100, 1, &[500 + 100 * i as i16; 128])).unwrap();
        map.push_str(&format!("192,192,{},1,0,0:0:0:80:{name}\n", 45000 + 250 * i));
    }
    fs::write(s.path("Second.osu"), map.replace("Version:Drums", "Version:Second")).unwrap();
    let (mut app, _) = open_text(s, "First.osu", &map);
    let path = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.ensure_initialized(&mut app, &path).unwrap();
    drums.apply_action_and_sync(&mut app, &path, DrumMapAction::NewMap).unwrap();
    let lanes = ROWS.iter().enumerate().map(|(i, name)| (i, Some(format!("BeatmapFile|{name}")))).collect();
    drums.apply_action_and_sync(&mut app, &path, DrumMapAction::AssignRows { lanes }).unwrap();
    let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == file(0)).unwrap();
    app.select_box(42000., 44000., &[row], false, Some(row));
    assert_eq!(app.document().unwrap().composer.selected.len(), 6);
    (app, drums)
}
fn choose(app: &Application, drums: &DrumView) -> Draft {
    let mut d = Draft::start(app, drums, Gesture::Fill).unwrap();
    for i in [Some(1), Some(1), None, Some(2), Some(2), Some(3)] {
        d.choose(app, drums, i).unwrap();
    }
    d
}
fn check(app: &Application, rows: [usize; 6]) {
    let hits = app.document().unwrap().composer.hitsounds();
    for (i, row) in rows.iter().enumerate() {
        let m = hits.moments().iter().find(|m| m.time().ms() == f64::from(TIMES[i])).unwrap();
        assert!(m.has_hit(&file(*row)), "hit {}: {:?}", i + 1, m.hits().collect::<Vec<_>>());
        assert_eq!(m.hit_volume(&file(*row)), LEVELS[i]);
    }
}
#[test]
fn six_hits_follow_history_and_reopen_on_the_correct_difficulty() {
    let s = Scratch::new("fill-reopen");
    let (mut app, drums) = fixture(&s);
    let c = &mut app.doc_session.document.as_mut().unwrap().composer;
    let pos = c.history.position();
    c.listen_muted = vec![c.selection_in_time_order()[1].clone()];
    let before = c.selected.snapshot();
    let draft = choose(&app, &drums);
    check(&app, [0; 6]);
    draft.apply(&mut app, &drums).unwrap();
    let rows = [1, 1, 0, 2, 2, 3];
    check(&app, rows);
    app.go_to_history(pos);
    let c = &app.document().unwrap().composer;
    assert_eq!(c.selected.snapshot(), before);
    assert_eq!(c.listen_muted[0].lane, file(0));
    app.go_to_history(pos + 1);
    assert_eq!(app.document().unwrap().composer.listen_muted[0].lane, file(1));
    check(&app, rows);
    save_through_summary(&mut app, s.path("backups"));
    drop(app);
    let mut new = Application::headless_with_projects(s.path("data"));
    open(&mut new, s.path("Second.osu"));
    check(&new, [0; 6]);
    open(&mut new, s.path("First.osu"));
    check(&new, rows);
}
#[test]
fn a_fill_that_is_skipped_or_out_of_date_changes_no_hit() {
    let s = Scratch::new("fill-skip");
    let (mut app, drums) = fixture(&s);
    let version = app.document().unwrap().composer.history.version();
    let dirty = app.is_dirty();
    let mut draft = Draft::start(&app, &drums, Gesture::Fill).unwrap();
    draft.choose(&app, &drums, Some(1)).unwrap();
    draft.back();
    assert_eq!(draft.progress(), 0);
    assert!(draft.apply(&mut app, &drums).is_err());
    for _ in TIMES {
        draft.choose(&app, &drums, None).unwrap();
    }
    draft.apply(&mut app, &drums).unwrap();
    drop(choose(&app, &drums));
    assert_eq!(app.document().unwrap().composer.history.version(), version);
    assert_eq!(app.is_dirty(), dirty);
    check(&app, [0; 6]);

    // A fill for another kit, selection or difficulty is refused.
    {
        let s = Scratch::new("fill-stale");
        let (mut app, mut drums) = fixture(&s);
        let draft = choose(&app, &drums);
        let path = app.document().unwrap().path.clone();
        drums.apply_action_and_sync(&mut app, &path, DrumMapAction::RenameRow { row_index: 1, name: "High".into() }).unwrap();
        assert!(draft.apply(&mut app, &drums).is_err());
        check(&app, [0; 6]);
        let draft = choose(&app, &drums);
        app.select_box(0., 0., &[], false, None);
        assert!(draft.apply(&mut app, &drums).is_err());
        check(&app, [0; 6]);
        app.request_open(s.path("Second.osu"));
        if app.has_pending_open() {
            app.discard_and_open();
        }
        super::wait(&mut app);
        assert!(app.document().unwrap().path.ends_with("Second.osu"));
        assert!(draft.apply(&mut app, &drums).is_err());
        check(&app, [0; 6]);
    }
}
