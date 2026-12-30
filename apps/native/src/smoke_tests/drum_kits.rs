use super::*;
use dawsu_application::drum_view::DrumMapAction;
use egui::accesskit::Role;

fn click(h: &mut Harness<'_, Native>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

fn finish(h: &mut Harness<'_, Native>) {
    step_until(h, Duration::from_secs(10), |n| !n.app.drum_kit_busy());
    h.run_steps(3);
}

fn map_with_clap(scratch: &Scratch, level: i16) -> PathBuf {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let text = fs::read_to_string(&source).unwrap().replace("0,500,4,2,0,70", "0,500,4,2,2,70");
    fs::write(&source, text).unwrap();
    fs::write(scratch.path("mapset/soft-hitclap2.wav"), dawsu_test_support::wav16(44100, 1, &[level; 128])).unwrap();
    source
}

fn assign_sample(n: &mut Native) {
    let map = n.app.document().unwrap().path.clone();
    n.drums.ensure_initialized(&mut n.app, &map).unwrap();
    n.drums.apply_action_and_sync(&mut n.app, &map, DrumMapAction::NewMap).unwrap();
    let lanes = vec![(0, Some("BeatmapFile|soft-hitclap2.wav".into())), (1, None), (2, None), (3, None)];
    n.drums.apply_action_and_sync(&mut n.app, &map, DrumMapAction::AssignRows { lanes }).unwrap();
}

#[test]
fn kittest_drum_kit_library_without_an_instrument() {
    let scratch = Scratch::new("kit-library-ui");
    let source = map_with_clap(&scratch, 500);
    let mut h = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut h, source);
    click(&mut h, "Drums");
    settle_jobs(&mut h, "Drums");
    assert!(h.state().app.drum_vst().is_none());
    assign_sample(h.state_mut());
    h.run_steps(3);
    click(&mut h, "Kit ▾");
    finish(&mut h);
    click(&mut h, "Save Drum Kit…");
    assert!(h.state().drum_ui.modal());
    for label in ["Save to library", "Save to file…"] {
        assert!(h.get_by_label(label).accesskit_node().is_disabled(), "empty name disables {label}");
    }
    h.get_by_role_and_label(Role::TextInput, "Kit name").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "Kit name").type_text("Practice kit");
    h.run_steps(2);
    click(&mut h, "Save to library");
    finish(&mut h);
    assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
    assert!(!h.state().drum_ui.modal());
    drop(h);
    let destination = Scratch::new("kit-library-destination");
    let other = map_with_clap(&destination, 1000);
    let occupied = destination.path("mapset/soft-hitclap2.wav");
    let original = fs::read(&occupied).unwrap();
    let mut h = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut h, other);
    click(&mut h, "Drums");
    settle_jobs(&mut h, "Destination");
    for action in ["Cancel", "Load kit"] {
        click(&mut h, "Kit ▾");
        finish(&mut h);
        click(&mut h, "Practice kit");
        finish(&mut h);
        let change = &h.state().app.drum_kit_preview().unwrap().changes[0];
        assert!(h.query_by_label(change).is_some());
        let revision = h.state().drums.revision();
        click(&mut h, action);
        finish(&mut h);
        assert!(h.state().app.drum_kit_preview().is_none());
        assert_eq!(h.state().drums.revision() == revision, action == "Cancel");
        assert!(h.state().drum_view.as_ref().unwrap().enabled);
        assert_eq!(fs::read(&occupied).unwrap(), original);
    }
}

#[test]
fn kittest_portable_drum_kit_from_setup_reports_bad_files() {
    let scratch = Scratch::new("kit-portable-ui");
    let source = map_with_clap(&scratch, 500);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    assign_sample(h.state_mut());
    let n = h.state_mut();
    crate::drums::set_view(&mut n.app, &mut n.drums, false);
    h.state_mut().drum_ui.setup = true;
    h.run_steps(5);
    settle_jobs(&mut h, "Setup");
    let path = scratch.path("travel.dawsukit");
    click(&mut h, "Drum Kits ▾");
    finish(&mut h);
    click(&mut h, "Save Drum Kit…");
    h.get_by_role_and_label(Role::TextInput, "Kit name").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "Kit name").type_text("Travel");
    h.state_mut().drum_ui.kits.picked = Some(path.clone());
    h.run_steps(2);
    click(&mut h, "Save to file…");
    finish(&mut h);
    assert!(path.is_file(), "{:?}", h.state().app.error());
    for (file, valid) in [(path, true), (scratch.path("missing.dawsukit"), false)] {
        click(&mut h, "Drum Kits ▾");
        finish(&mut h);
        h.state_mut().drum_ui.kits.picked = Some(file);
        click(&mut h, "Open Drum Kit file…");
        finish(&mut h);
        if !valid {
            break;
        }
        click(&mut h, "Cancel");
        assert!(h.state().drum_ui.setup);
    }
    let error = h.state().app.error().expect("bad kit reports an error");
    assert!(h.get_all_by_label(error).any(|node| h.ctx.content_rect().contains(node.rect().center())));
    assert!(!h.state().drum_view.as_ref().is_some_and(|v| v.enabled));
}

#[test]
fn narrow_setup_and_export() {
    let scratch = Scratch::new("compact-setup-and-export");
    let source = map_with_clap(&scratch, 500);
    let mut h = build_harness_with_size(&scratch, egui::vec2(601., 932.));
    open_copied_map(&mut h, source);
    finish_opening(&mut h);
    h.state_mut().app.set_locators(750.25, 1827.75, false);
    h.state_mut().export.open = true;
    crate::export::smoke::ready(&mut h, crate::export::smoke::ONE);
    h.get_by_label("Settings").click();
    h.run_steps(5);
    super::project_file::shoot(&mut h, "compact-export");
    let listen = h.get_by_label("▶ Listen").rect();
    assert!(h.get_by_label("Include Hard").rect().bottom() <= listen.top());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assign_sample(h.state_mut());
    let n = h.state_mut();
    crate::drums::set_view(&mut n.app, &mut n.drums, false);
    h.state_mut().drum_ui.setup = true;
    h.run_steps(5);
    settle_jobs(&mut h, "Setup");
    super::project_file::shoot(&mut h, "compact-setup");
    assert_label_in_viewport(&h, "Drum Kits ▾", "narrow setup");
    let kits = h.get_by_label("Drum Kits ▾").rect();
    let done = h.get_by_role_and_label(Role::Button, "Done").rect();
    assert!(kits.right() <= done.left(), "kit menu must not overlap Done");
}
