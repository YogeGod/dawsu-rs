//! Edit › Remove unused sounds…: the list, the ticks and Remove, on a copied map.

use super::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn unused_files_are_listed_ticked_and_removed_only_when_asked() {
    let scratch = Scratch::new("kittest-unused-sounds");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Unused (Tests) [Test].osu");
    let folder = map.parent().unwrap().to_path_buf();
    let wav = dawsu_application::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap();
    for name in ["old kick.wav", "spare hat.wav"] {
        std::fs::write(folder.join(name), &wav).unwrap();
    }
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    settle_jobs(&mut harness, "after opening");
    harness.state_mut().app.command("removeUnusedSounds");
    for _ in 0..100 {
        harness.run_steps(2);
        if harness.query_by_label("old kick.wav").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The window grows when the list arrives: click only once it stands still.
    harness.run_steps(6);
    harness.get_by_label("spare hat.wav").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Remove 1").is_some(), "one file is ticked");
    assert!(folder.join("old kick.wav").is_file(), "listing removes nothing");
    if crate::mockups::wanted(crate::mockups::selector().as_deref(), "unused-sounds") {
        std::fs::create_dir_all(crate::mockups::gallery_dir()).unwrap();
        harness.render().unwrap().save(crate::mockups::gallery_dir().join("unused-sounds.png")).unwrap();
    }
    harness
        .query_all_by_role(egui::accesskit::Role::Button)
        .find(|b| b.accesskit_node().label().is_some_and(|l| l.starts_with("Remove ")))
        .expect("Remove")
        .click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert!(!folder.join("old kick.wav").exists());
    assert!(folder.join("spare hat.wav").is_file(), "an unticked file stays");
    assert!(harness.query_by_label("Remove unused sounds").is_none(), "the window closed");
}

/// A difficulty without hits, as a new hitsound difficulty is: every lane is unused.
#[test]
fn removed_lanes_leave_the_timeline_even_when_none_are_left() {
    let scratch = Scratch::new("kittest-unused-lanes");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Unused Lanes (Tests) [HS].osu");
    let text = std::fs::read_to_string(&map).unwrap();
    std::fs::write(&map, &text[..text.find("[HitObjects]").unwrap() + "[HitObjects]".len()]).unwrap();
    let wav = dawsu_application::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap();
    std::fs::write(map.parent().unwrap().join("soft-hitclap7.wav"), &wav).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    settle_jobs(&mut harness, "after opening");
    harness.run_steps(3);
    let shown = |harness: &egui_kittest::Harness<'_, crate::Native>| harness.state().lanes.rows.len();
    let find = |harness: &egui_kittest::Harness<'_, crate::Native>| {
        dawsu_application::unused_sounds::find_unused_sounds(harness.state().app.unused_sounds_request().unwrap()).unwrap()
    };

    let found = find(&harness);
    let basic = found.lanes.iter().filter(|lane| lane.needed_to_start).count();
    assert_eq!((basic, found.lanes.len()), (12, shown(&harness)));
    assert!(basic < found.lanes.len(), "the custom clap too");
    // The window as it opens: Remove takes the custom lane and leaves the basic ones.
    harness.state_mut().app.command("removeUnusedSounds");
    for _ in 0..100 {
        harness.run_steps(2);
        if harness.query_all_by_label("Basic osu! lane").count() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    harness.run_steps(6);
    harness
        .query_all_by_role(egui::accesskit::Role::Button)
        .find(|b| b.accesskit_node().label().is_some_and(|l| l.starts_with("Remove ")))
        .expect("Remove")
        .click();
    harness.run_steps(3);
    assert_eq!(shown(&harness), 12, "the basic lanes stay");

    let found = find(&harness);
    let rest: Vec<_> = found.lanes.iter().map(|lane| lane.lane.clone()).collect();
    harness.state_mut().app.remove_unused_sounds(&found, &rest, &[]).unwrap();
    harness.run_steps(3);
    assert_eq!(shown(&harness), 0, "removed when asked");
    assert_eq!(harness.state().lanes.hidden_skin, 12);

    // Presses on the empty timeline pick no lane and draw nothing, with Alt (Draw) too.
    let (left, outer) = (harness.state().view.drop_geom.time_left, harness.state().view.drop_geom.outer);
    let pos = egui::pos2(left + 200.0, outer.center().y);
    for modifiers in [egui::Modifiers::NONE, egui::Modifiers::ALT] {
        harness.input_mut().events.push(egui::Event::ModifiersChanged(modifiers));
        harness.input_mut().events.push(egui::Event::PointerMoved(pos));
        harness.run_steps(2);
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers });
            harness.run_steps(2);
        }
        let app = &harness.state().app;
        let composer = &app.document().unwrap().composer;
        assert_eq!(app.active_lane(), composer.lanes.len(), "no lane is picked with {modifiers:?}");
        assert!(composer.hitsounds().moments().iter().all(|m| m.hits().next().is_none()), "no hit is drawn with {modifiers:?}");
        assert_eq!(shown(&harness), 0);
    }
    harness.input_mut().events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));

    // What "+ Show 12 default lanes" does.
    let map = harness.state().app.document().unwrap().path.clone();
    assert_eq!(harness.state_mut().app.show_default_skin_lanes(&map), Ok(12));
    harness.run_steps(3);
    assert_eq!(shown(&harness), 12);
    assert!(harness.state().app.active_lane() < harness.state().app.document().unwrap().composer.lanes.len(), "a shown lane is active");
    harness.state_mut().app.command("undo");
    harness.run_steps(3);
    assert_eq!(shown(&harness), 0);

    harness.state_mut().app.command("undo");
    harness.run_steps(3);
    assert_eq!(shown(&harness), 12, "Undo brings them back");
}
