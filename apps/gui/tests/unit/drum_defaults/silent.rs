use super::*;
use dawsu_application::drum_view::DrumMapAction;
use dawsu_test_support::Scratch;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

type Panel = Harness<'static, (Application, DrumView)>;

#[test]
fn choices_without_a_kit_cannot_trigger_a_missing_map_error() {
    let h = Harness::builder().with_context_setup(crate::theme::apply).build_ui(|ui| {
        choose(ui, &SilentDrums::default());
    });
    for label in [PICKED, KICK_SNARE_TOMS] {
        assert!(h.get_by_label(label).accesskit_node().is_disabled(), "{label}");
    }
}

/// The list for a difficulty with the built-in osu! kit, whose Soft Snare (row 3) has no
/// hitsound and whose Whistle (row 10) is on the lane of Drum Tom.
fn panel(name: &str) -> (Scratch, Panel) {
    let scratch = Scratch::new(name);
    let map = crate::smoke_tests::copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Silent (Tests) [Test].osu");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::smoke_tests::open_without_window(&mut app, map);
    let mut drums = DrumView::for_editor();
    let path = app.document().unwrap().path.clone();
    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &path).unwrap();
    let tom = drums.build_view(&app, false).unwrap().drum_view.rows[5].lane_key.clone();
    assert!(tom.is_some());
    let lanes = vec![(3, None), (10, tom)];
    drums.apply_action_and_sync(&mut app, &path, DrumMapAction::AssignRows { lanes }).unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(430.0, 560.0))
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, (app, drums): &mut (Application, DrumView)| show(ui, app, drums), (app, drums));
    harness.run_steps(3);
    (scratch, harness)
}

fn click(h: &mut Panel, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
    assert_eq!(h.state().0.error(), None);
}

fn is_ticked(h: &Panel, name: &str) -> bool {
    h.get_by_role_and_label(Role::CheckBox, name).accesskit_node().toggled() == Some(Toggled::True)
}

fn tick(h: &mut Panel, name: &str) {
    h.get_by_role_and_label(Role::CheckBox, name).click();
    h.run_steps(3);
    assert_eq!(h.state().0.error(), None);
}

fn picked(h: &Panel) -> Vec<String> {
    let (app, drums) = h.state();
    app.silent_drums(drums).drums.iter().filter(|drum| drum.on).map(|drum| drum.name.clone()).collect()
}

#[test]
fn the_drums_stand_in_the_order_of_the_drum_map_and_say_what_they_play() {
    let (_scratch, mut h) = panel("silent-tab-list");
    let (app, drums) = h.state();
    let names: Vec<String> = app.silent_drums(drums).drums.iter().map(|drum| drum.name.clone()).collect();
    let rows: Vec<String> = drums.build_view(app, false).unwrap().drum_view.rows.iter().map(|row| row.name.clone()).collect();
    assert_eq!(names, rows);
    assert!(!app.silent_drums(drums).selected, "looking changes nothing");
    let mut top = 0.0;
    for name in &names {
        let at = h.get_by_role_and_label(Role::CheckBox, name).rect().top();
        assert!(at > top, "{name}");
        top = at;
    }
    click(&mut h, PICKED);
    assert!(h.query_by_label("no hitsound yet").is_some());
    assert!(h.query_all_by_label_contains("always heard").count() >= 1);
    assert!(h.query_by_label_contains("with Whistle").is_some());
}

#[test]
fn picking_a_drum_ticks_what_shares_its_sound_and_every_hit_keeps_the_ticks() {
    let (_scratch, mut h) = panel("silent-tab-pick");
    click(&mut h, PICKED);
    assert!(picked(&h).is_empty());
    tick(&mut h, "Whistle");
    assert!(is_ticked(&h, "Whistle") && is_ticked(&h, "Drum Tom (Clap)"));
    assert!(h.state().0.is_dirty());
    click(&mut h, EVERY_HIT);
    let (app, drums) = h.state();
    assert!(!app.silent_drums(drums).selected && !app.is_dirty());
    click(&mut h, PICKED);
    assert_eq!(picked(&h), ["Drum Tom (Clap)", "Whistle"]);
    tick(&mut h, "Drum Tom (Clap)");
    assert!(picked(&h).is_empty());
}

#[test]
fn one_click_takes_kick_snare_and_toms_and_each_can_go_again() {
    let (_scratch, mut h) = panel("silent-tab-body");
    click(&mut h, KICK_SNARE_TOMS);
    assert!(h.state().0.silent_drums(&h.state().1).selected);
    for name in ["Drum Kick", "Soft Snare (Clap)", "Drum Tom (Clap)", "Floor Tom (Finish)"] {
        assert!(is_ticked(&h, name), "{name}");
    }
    assert!(!is_ticked(&h, "Cymbal Finish"));
    tick(&mut h, "Floor Tom (Finish)");
    assert!(!is_ticked(&h, "Floor Tom (Finish)") && is_ticked(&h, "Drum Kick"));
}

#[test]
fn the_switch_is_the_one_of_the_save_menu_and_keeps_the_ticks() {
    let (_scratch, mut h) = panel("silent-tab-switch");
    click(&mut h, KICK_SNARE_TOMS);
    let before = picked(&h);
    click(&mut h, "Silent hitnormals");
    assert!(!h.state().0.preferences().silent_hitnormals);
    h.get_by_role_and_label(Role::CheckBox, "Drum Kick").click();
    h.run_steps(3);
    assert_eq!(picked(&h), before, "nothing to pick while it is off");
    click(&mut h, "Silent hitnormals");
    assert!(h.state().0.preferences().silent_hitnormals);
    assert_eq!(picked(&h), before);
}
