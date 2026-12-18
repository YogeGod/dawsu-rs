//! Lane selection (P2-04 S1, seam 1): Click / Ctrl-click / Shift-click on lane headers through
//! `Application::select_lane`, read back with `selected_lanes`. Independent of the hit selection.
use super::*;
use crate::lane_selection::LaneClick;

const MAP: &[u8] = b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,2,1,75,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:75:\r\n256,192,2000,1,0,0:0:0:50:\r\n";

struct Fx {
    _scratch: Scratch,
    app: Application,
    path: PathBuf,
    lanes: Vec<SampleIdentity>,
}

fn fixture(name: &str) -> Fx {
    let scratch = Scratch::new(name);
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    std::fs::write(scratch.path("soft-hitclap.wav"), b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40")
        .unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, path.clone());
    app.reset_fresh_open_for_tests();
    let lanes = app.document().unwrap().composer.lanes.clone();
    assert!(lanes.len() >= 6, "the fixture needs several lanes, got {}", lanes.len());
    Fx { _scratch: scratch, app, path: path.canonicalize().unwrap(), lanes }
}

fn sorted(mut lanes: Vec<SampleIdentity>) -> Vec<String> {
    let mut keys: Vec<String> = lanes.drain(..).map(|l| lane_layout_key(&l)).collect();
    keys.sort();
    keys
}

fn row(fx: &Fx, lane: &SampleIdentity) -> usize {
    fx.app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap()
}

#[test]
fn plain_click_selects_one_lane_and_activates_it() {
    let mut fx = fixture("lane-sel-plain");
    let (shown, l1) = (fx.lanes.clone(), fx.lanes[1].clone());
    fx.app.select_lane(std::slice::from_ref(&l1), LaneClick::Plain, &shown);
    assert_eq!(fx.app.selected_lanes(), vec![l1.clone()]);
    assert_eq!(fx.app.active_lane(), row(&fx, &l1));
    let l3 = fx.lanes[3].clone();
    fx.app.select_lane(std::slice::from_ref(&l3), LaneClick::Plain, &shown);
    assert_eq!(fx.app.selected_lanes(), vec![l3], "a plain click replaces the selection");
}

#[test]
fn ctrl_click_toggles_and_keeps_others() {
    let mut fx = fixture("lane-sel-toggle");
    let shown = fx.lanes.clone();
    let (l0, l2) = (fx.lanes[0].clone(), fx.lanes[2].clone());
    fx.app.select_lane(std::slice::from_ref(&l0), LaneClick::Plain, &shown);
    fx.app.select_lane(std::slice::from_ref(&l2), LaneClick::Toggle, &shown);
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(vec![l0.clone(), l2.clone()]));
    fx.app.select_lane(std::slice::from_ref(&l0), LaneClick::Toggle, &shown);
    assert_eq!(fx.app.selected_lanes(), vec![l2]);
}

#[test]
fn toggle_off_keeps_the_active_lane() {
    let mut fx = fixture("lane-sel-toggle-active");
    let shown = fx.lanes.clone();
    let (l0, l2) = (fx.lanes[0].clone(), fx.lanes[2].clone());
    fx.app.select_lane(std::slice::from_ref(&l0), LaneClick::Plain, &shown);
    fx.app.select_lane(std::slice::from_ref(&l2), LaneClick::Toggle, &shown);
    assert_eq!(fx.app.active_lane(), row(&fx, &l2), "toggling a lane on makes it active");
    fx.app.select_lane(std::slice::from_ref(&l0), LaneClick::Toggle, &shown);
    assert_eq!(fx.app.active_lane(), row(&fx, &l2), "toggling a lane off leaves the active lane alone");
}

#[test]
fn shift_click_selects_the_shown_range_from_the_anchor() {
    let mut fx = fixture("lane-sel-range");
    let shown = fx.lanes.clone();
    fx.app.select_lane(std::slice::from_ref(&shown[1]), LaneClick::Plain, &shown);
    fx.app.select_lane(std::slice::from_ref(&shown[4]), LaneClick::Range, &shown);
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(shown[1..=4].to_vec()));
    // The anchor stays on the plain click, so a second Shift-click re-spans from it.
    fx.app.select_lane(std::slice::from_ref(&shown[0]), LaneClick::Range, &shown);
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(shown[0..=1].to_vec()));
}

#[test]
fn range_without_anchor_acts_as_plain() {
    let mut fx = fixture("lane-sel-range-plain");
    let shown = fx.lanes.clone();
    fx.app.select_lane(std::slice::from_ref(&shown[3]), LaneClick::Range, &shown);
    assert_eq!(fx.app.selected_lanes(), vec![shown[3].clone()]);
    assert_eq!(fx.app.active_lane(), row(&fx, &shown[3]));
}

#[test]
fn a_row_with_several_member_lanes_selects_them_all() {
    // A folded family head or a Drums-view row stands for several lanes.
    let mut fx = fixture("lane-sel-members");
    let shown = fx.lanes.clone();
    fx.app.select_lane(&shown[2..=3], LaneClick::Plain, &shown);
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(shown[2..=3].to_vec()));
}

#[test]
fn selection_survives_lane_reorder() {
    let mut fx = fixture("lane-sel-reorder");
    let shown = fx.lanes.clone();
    fx.app.select_lane(std::slice::from_ref(&shown[1]), LaneClick::Plain, &shown);
    fx.app.select_lane(std::slice::from_ref(&shown[3]), LaneClick::Toggle, &shown);
    let mut order: Vec<String> = shown.iter().map(lane_layout_key).collect();
    order.swap(1, 3);
    fx.app.reorder_lanes(order).unwrap();
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(vec![shown[1].clone(), shown[3].clone()]));
}

#[test]
fn removed_lanes_leave_the_selection_and_come_back_on_undo() {
    let mut fx = fixture("lane-sel-remove");
    let shown = fx.lanes.clone();
    let clap = dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap.wav").unwrap();
    let other = shown.iter().find(|l| **l != clap).unwrap().clone();
    fx.app.select_lane(&[clap.clone(), other.clone()], LaneClick::Plain, &shown);
    let revision = fx.app.document().unwrap().composer.history.version();
    fx.app.delete_lane(&fx.path, &clap, revision).unwrap();
    assert_eq!(fx.app.selected_lanes(), vec![other.clone()], "a removed (hidden) lane is not selected");
    fx.app.command("undo");
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(vec![clap.clone(), other.clone()]), "undo brings it back selected");
    fx.app.command("redo");
    assert_eq!(fx.app.selected_lanes(), vec![other.clone()]);
    fx.app.go_to_history(0);
    assert_eq!(sorted(fx.app.selected_lanes()), sorted(vec![clap, other]), "a history jump agrees");
}

#[test]
fn replace_sample_keeps_the_lane_selected() {
    let scratch = Scratch::new("lane-sel-replace");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("test.osu");
    let source = include_str!("../../tests/project-fixture.osu").replace("256,192,1000,1,8,0:0:0:0:", "256,192,1000,1,0,1:1:1:67:");
    std::fs::write(&map, &source).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    std::fs::write(folder.join("normal-hitnormal.wav"), wav).unwrap();
    let external = scratch.path("replacement.wav");
    std::fs::write(&external, wav).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map);
    let old = dawsu_hitsounding::rules::read_sample_file_name("normal-hitnormal.wav").unwrap();
    let shown = app.document().unwrap().composer.lanes.clone();
    app.select_lane(std::slice::from_ref(&old), LaneClick::Plain, &shown);
    let map_key = app.document().unwrap().path.clone();
    app.replace_lane_sample(&map_key, &old, &external).unwrap();
    let selected = app.selected_lanes();
    assert_eq!(selected.len(), 1, "the replaced lane stays selected");
    assert_ne!(selected[0], old, "it is now shown under its new sample");
    assert_eq!(app.selected_lane_slots(), std::collections::BTreeSet::from([old]), "the Selected lanes scope keeps the slot");
}

#[test]
fn opening_another_map_clears_it() {
    let mut fx = fixture("lane-sel-reopen");
    let shown = fx.lanes.clone();
    fx.app.select_lane(std::slice::from_ref(&shown[1]), LaneClick::Plain, &shown);
    let other = fx._scratch.path("other.osu");
    std::fs::write(&other, MAP).unwrap();
    open(&mut fx.app, other);
    assert!(fx.app.selected_lanes().is_empty());
}

#[test]
fn assign_mapset_sample_undo_restores_lane_list() {
    let scratch = Scratch::new("assign-mapset-undo");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("song.osu");
    let source =
        include_str!("../../tests/project-fixture.osu").replace("256,192,1000,1,8,0:0:0:0:", "256,192,1000,1,0,1:1:15:95:\n256,192,1500,1,4,1:1:21:95:");
    std::fs::write(&map, source).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
    let name = "normal-hitfinish21.wav";
    for f in ["normal-hitnormal15.wav", name] {
        std::fs::write(folder.join(f), wav).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, map);
    app.reset_fresh_open_for_tests();
    let old = dawsu_hitsounding::rules::read_sample_file_name("normal-hitnormal15.wav").unwrap();
    let doc = app.document().unwrap();
    let map = doc.path.clone();

    let shown = |app: &Application| {
        let c = &app.document().unwrap().composer;
        let scene = crate::view::snapshot_native_scene(app).unwrap();
        scene.lane_order.iter().map(|&row| c.lanes[row].clone()).collect::<Vec<_>>()
    };
    let before = shown(&app);
    assert!(before.contains(&old));
    app.select_lane(std::slice::from_ref(&old), LaneClick::Plain, &before);
    crate::presentation::assign_sample(&mut app, &map, &crate::presentation::scene_lane_key(&old), name.into(), true).unwrap();
    assert!(app.is_dirty());
    let assigned = shown(&app);
    assert_eq!(assigned.len(), before.len());
    assert!(!assigned.contains(&old));
    assert_eq!(app.active_lane_slot(), Some(old.clone()));
    app.command("undo");
    assert!(!app.is_dirty());
    assert_eq!(shown(&app), before);
    assert_eq!(app.active_lane_slot(), Some(old.clone()));
    app.command("redo");
    assert_eq!(shown(&app), assigned);
    assert_eq!(app.active_lane_slot(), Some(old));
}
