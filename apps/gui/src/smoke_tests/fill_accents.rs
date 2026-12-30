use super::*;
use dawsu_application::drum_view::DrumMapAction;
use dawsu_foundation::SampleIdentity;
use egui::{Key, accesskit::Role};

type H = Harness<'static, Native>;
fn click(h: &mut H, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}
const ROWS: [&str; 4] = ["Snare", "High tom", "Floor tom", "Crash"];
fn setup(s: &Scratch, levels: &[i32]) -> H {
    let mut map = String::from(
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:Studio practice\nArtist:Example\nCreator:Mapper\nVersion:Drums\n\n[Difficulty]\nCircleSize:4\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n",
    );
    let mut names = ROWS;
    if levels.len() == 8 {
        names[0] = "Closed Hat";
    }
    for (i, v) in levels.iter().enumerate() {
        let ms = 42000 + if levels.len() == 8 { i * 250 } else { [0, 250, 625, 875, 1000, 1375][i] };
        map.push_str(&format!("64,192,{ms},1,0,0:0:0:{v}:{}.wav\n", names[0]));
        if i == 2 && levels.len() == 6 {
            fs::write(s.path("Kick.wav"), dawsu_test_support::wav16(44100, 1, &[900; 128])).unwrap();
            map.push_str("192,192,42625,1,0,0:0:0:90:Kick.wav\n");
        }
    }
    for (i, name) in names.iter().enumerate() {
        fs::write(s.path(&format!("{name}.wav")), dawsu_test_support::wav16(44100, 1, &[500 + i as i16; 128])).unwrap();
        map.push_str(&format!("192,192,{},1,0,0:0:0:80:{name}.wav\n", 45000 + 250 * i));
    }
    let path = s.path("Example - Studio practice (Mapper) [Drums].osu");
    fs::write(&path, map).unwrap();
    let mut h = build_harness_with_size(s, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, path);
    h.state_mut().app.reset_fresh_open_for_tests();
    click(&mut h, "Drums");
    settle_jobs(&mut h, "Drums");
    let n = h.state_mut();
    let path = n.app.document().unwrap().path.clone();
    n.drums.apply_action_and_sync(&mut n.app, &path, DrumMapAction::NewMap).unwrap();
    let lanes = names.iter().enumerate().map(|(i, name)| (i, Some(format!("BeatmapFile|{name}.wav")))).collect();
    n.drums.apply_action_and_sync(&mut n.app, &path, DrumMapAction::AssignRows { lanes }).unwrap();
    for (row_index, name) in names.iter().enumerate() {
        n.drums.apply_action_and_sync(&mut n.app, &path, DrumMapAction::RenameRow { row_index, name: name.to_string() }).unwrap();
    }
    h.run_steps(4);
    let a = &mut h.state_mut().app;
    let row = a.document().unwrap().composer.lanes.iter().position(|l| *l == SampleIdentity::File(format!("{}.wav", names[0]))).unwrap();
    a.select_box(42000., 44000., &[row], false, Some(row));
    h.run_steps(3);
    assert_eq!(hits(&h).len(), levels.len());
    h
}
fn hits(h: &H) -> Vec<(SampleIdentity, i32)> {
    let c = &h.state().app.document().unwrap().composer;
    c.selection_in_time_order()
        .into_iter()
        .map(|k| {
            let v = c.hitsounds().moments()[k.moment].hit_volume(&k.lane);
            (k.lane, v)
        })
        .collect()
}
#[test]
fn mapper_01_play_a_fill() {
    let scratch = Scratch::new("six-snares");
    let mut h = setup(&scratch, &[80, 55, 72, 48, 66, 85]);
    let original = hits(&h);
    click(&mut h, "Play a fill");
    for key in [Key::S, Key::Escape] {
        h.key_press(key);
        h.run_steps(3);
    }
    assert_eq!(hits(&h), original);
    click(&mut h, "Play a fill");
    for key in [Key::S, Key::S, Key::Space, Key::D] {
        h.key_press(key);
        h.run_steps(2);
    }
    assert_eq!(hits(&h), original);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-01");
    for key in [Key::D, Key::F] {
        h.key_press(key);
        h.run_steps(3);
    }
    click(&mut h, "Apply fill");
    let after = hits(&h);
    for (i, row) in [1, 1, 0, 2, 2, 3].into_iter().enumerate() {
        assert_eq!(after[i], (SampleIdentity::File(format!("{}.wav", ROWS[row])), original[i].1));
    }
    h.state_mut().app.command("undo");
    assert_eq!(hits(&h), original);
    h.state_mut().app.command("redo");
    assert_eq!(hits(&h), after);
}
#[test]
fn mapper_02_rotate_accents() {
    let scratch = Scratch::new("eight-accents");
    let mut h = setup(&scratch, &[80, 35, 55, 35, 80, 35, 55, 35]);
    let original = hits(&h);
    click(&mut h, "Rotate accents");
    h.get_by_label("Pin 1").click();
    h.run_steps(3);
    click(&mut h, "Later");
    assert_eq!(hits(&h), original);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-02");
    click(&mut h, "Apply accents");
    assert_eq!(hits(&h).iter().map(|x| x.1).collect::<Vec<_>>(), [80, 35, 35, 55, 35, 80, 35, 55]);
    h.state_mut().app.command("undo");
    assert_eq!(hits(&h), original);
}
