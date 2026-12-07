//! Bulk lane edits on the selected lanes (P2-04 S2, seam 1): a header's M / S / colour / remove
//! applies to every selected lane when the clicked lane is one of them, else to that lane only.
//! Bulk remove is one undo step, skips lanes that cannot go, and never leaves history stuck.
use super::*;
use crate::lane_selection::LaneClick;

const MAP: &[u8] = b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,2,1,75,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:75:\r\n256,192,2000,1,0,0:0:0:50:\r\n";

struct Fx {
    scratch: Scratch,
    app: Application,
    path: PathBuf,
    clap: SampleIdentity,
    normal: SampleIdentity,
    empty: SampleIdentity,
}

fn fixture(name: &str) -> Fx {
    let scratch = Scratch::new(name);
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless();
    app.project_root = Some(scratch.path("projects"));
    open(&mut app, path.clone());
    app.reset_fresh_open_for_tests();
    let hits = app.document().unwrap().composer.hitsounds();
    let clap = dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap.wav").unwrap();
    let normal = hits.moments()[1].hits().next().unwrap().clone();
    let lanes = app.document().unwrap().composer.lanes.clone();
    let has_hits = |lane: &SampleIdentity| hits.moments().iter().any(|m| m.has_hit(lane));
    let empty = lanes
        .iter()
        .find(|l| !has_hits(l) && **l != clap && !matches!(l, SampleIdentity::Standard { sound: dawsu_foundation::Sound::Slider(_), .. }))
        .unwrap()
        .clone();
    let path = path.canonicalize().unwrap();
    Fx { scratch, app, path, clap, normal, empty }
}

fn select(fx: &mut Fx, lanes: &[SampleIdentity]) {
    let shown = fx.app.document().unwrap().composer.lanes.clone();
    fx.app.select_lane(&lanes[..1], LaneClick::Plain, &shown);
    for lane in &lanes[1..] {
        fx.app.select_lane(std::slice::from_ref(lane), LaneClick::Toggle, &shown);
    }
}

fn hidden(fx: &Fx, lane: &SampleIdentity) -> bool {
    fx.app.document().unwrap().composer.hitsounds().is_lane_hidden(lane)
}

fn revision(fx: &Fx) -> u64 {
    fx.app.document().unwrap().composer.history.version()
}

#[test]
fn mute_on_a_selected_lane_mutes_the_selection_only() {
    let mut fx = fixture("bulk-mute-selected");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    fx.app.mix_from_header(clap.clone(), "mute");
    assert!(fx.app.is_muted(&clap) && fx.app.is_muted(&empty));
    assert!(!fx.app.is_muted(&normal), "an unselected lane stays as it was");
    fx.app.mix_from_header(empty.clone(), "mute");
    assert!(!fx.app.is_muted(&clap) && !fx.app.is_muted(&empty), "a second M unmutes them together");
}

#[test]
fn mute_on_an_unselected_lane_mutes_only_it() {
    let mut fx = fixture("bulk-mute-unselected");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    fx.app.mix_from_header(normal.clone(), "solo");
    assert!(fx.app.is_solo(&normal));
    assert!(!fx.app.is_solo(&clap) && !fx.app.is_solo(&empty));
}

/// R-P2-FU-MS-SELECTION: M on a folded row (several lanes) that is part of the lane selection
/// mutes the whole selection plus the row's own lanes; an unselected row mutes only its lanes.
#[test]
fn mute_on_a_selected_folded_row_mutes_the_whole_selection() {
    let mut fx = fixture("bulk-mute-folded-row");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, &[clap.clone(), normal.clone()]);
    fx.app.mix_row_from_header(vec![clap.clone(), empty.clone()], "mute");
    assert!(fx.app.is_muted(&clap) && fx.app.is_muted(&empty), "the row's lanes mute");
    assert!(fx.app.is_muted(&normal), "the other selected lane mutes too");
    fx.app.mix_row_from_header(vec![clap.clone(), empty.clone()], "mute");
    assert!(!fx.app.is_muted(&clap) && !fx.app.is_muted(&empty) && !fx.app.is_muted(&normal), "a second M unmutes them together");
}

#[test]
fn solo_on_an_unselected_folded_row_solos_only_its_lanes() {
    let mut fx = fixture("bulk-solo-folded-row");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, std::slice::from_ref(&normal));
    fx.app.mix_row_from_header(vec![clap.clone(), empty.clone()], "solo");
    assert!(fx.app.is_solo(&clap) && fx.app.is_solo(&empty));
    assert!(!fx.app.is_solo(&normal), "the unrelated selection stays as it was");
}

#[test]
fn colour_targets_every_selected_lane_and_is_one_undo_step() {
    let mut fx = fixture("bulk-colour");
    let (clap, empty) = (fx.clap.clone(), fx.empty.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    let targets = fx.app.header_targets(&clap);
    assert_eq!(targets.len(), 2);
    let keys: Vec<String> = targets.iter().map(lane_layout_key).collect();
    assert!(fx.app.set_lanes_color(&keys, Some("#ff8800")).unwrap());
    fx.app.command("undo");
    assert!(fx.app.set_lanes_color(&keys, Some("#ff8800")).unwrap(), "one undo took both colours back");
}

#[test]
fn remove_selected_lanes_is_one_undo_step() {
    let mut fx = fixture("bulk-remove");
    let (clap, empty) = (fx.clap.clone(), fx.empty.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    let rev = revision(&fx);
    let path = fx.path.clone();
    fx.app.delete_lanes(&path, &[clap.clone(), empty.clone()], rev).unwrap();
    assert!(hidden(&fx, &clap) && hidden(&fx, &empty));
    fx.app.command("undo");
    assert!(!hidden(&fx, &clap) && !hidden(&fx, &empty), "one undo brings both back");
    assert_eq!(fx.app.selected_lanes().len(), 2, "and they come back selected");
}

#[test]
fn bulk_remove_skips_protected_lanes_and_undo_still_works() {
    let mut fx = fixture("bulk-remove-protected");
    let (clap, normal) = (fx.clap.clone(), fx.normal.clone());
    fx.app.set_normal_protection(true);
    let rev = revision(&fx);
    let path = fx.path.clone();
    fx.app.delete_lanes(&path, &[normal.clone(), clap.clone()], rev).unwrap();
    assert!(hidden(&fx, &clap), "the clap lane goes");
    assert!(!hidden(&fx, &normal), "the protected hitnormal lane is skipped");
    assert!(fx.app.status.contains("Skipped"), "the status names the skip: {}", fx.app.status);
    assert!(fx.app.document().unwrap().composer.history.can_undo(), "history is not left open");
    fx.app.command("undo");
    assert!(!hidden(&fx, &clap));
    // A later edit is its own undo step again.
    let rev = revision(&fx);
    fx.app.delete_lanes(&path, std::slice::from_ref(&clap), rev).unwrap();
    fx.app.command("undo");
    assert!(!hidden(&fx, &clap));
}

#[test]
fn bulk_remove_with_a_stale_revision_changes_nothing() {
    let mut fx = fixture("bulk-remove-stale");
    let (clap, empty) = (fx.clap.clone(), fx.empty.clone());
    let rev = revision(&fx);
    let path = fx.path.clone();
    assert!(fx.app.delete_lanes(&path, &[clap.clone(), empty.clone()], rev + 1).is_err());
    assert!(!hidden(&fx, &clap) && !hidden(&fx, &empty));
    assert!(!fx.app.is_dirty());
    let _ = &fx.scratch;
}

#[test]
fn set_selection_start_lines_up_hits_on_different_lanes_in_one_step() {
    // P2-04 S3: Ctrl+Enter on the Inspector's Start (TimelineEdit::SetSelectionStart).
    let mut fx = fixture("set-selection-start");
    let (clap, normal) = (fx.clap.clone(), fx.normal.clone());
    fx.app.select_hit(HitKey { moment: 0, lane: clap.clone() }, false);
    fx.app.select_hit(HitKey { moment: 1, lane: normal.clone() }, true);
    let path = fx.app.document().unwrap().path.clone();
    fx.app.apply_timeline_edit(&path, TimelineEdit::SetSelectionStart(1500.0));
    let hits = fx.app.document().unwrap().composer.hitsounds();
    let at = |lane: &SampleIdentity| hits.moments().iter().filter(|m| m.has_hit(lane)).map(|m| m.time().ms()).collect::<Vec<_>>();
    assert!(at(&clap).contains(&1500.0), "the clap moved to 1500: {:?}", at(&clap));
    assert!(at(&normal).contains(&1500.0), "the 2000 ms normal moved to 1500: {:?}", at(&normal));
    fx.app.command("undo");
    let hits = fx.app.document().unwrap().composer.hitsounds();
    assert!(hits.moments().iter().any(|m| m.time().ms() == 2000.0 && m.has_hit(&normal)), "one undo puts it back");
}
