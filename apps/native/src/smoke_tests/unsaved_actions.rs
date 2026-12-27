//! Media on a sound that is in the map but not saved yet: what you hear, what Show lane shows and what
//! Assign puts on a lane are the same sound. And after Add lane › Browse supplied sounds, Add is the
//! bright button.

use super::sample_browser::pack_library;
use super::*;
use dawsu_application::media_pool::MediaLocation;
use dawsu_foundation::SampleIdentity;
use egui::accesskit::Role;

/// A hit of `ms` at 44.1 kHz.
fn hit(ms: usize) -> Vec<u8> {
    let frames = ms * 441 / 10;
    let pcm: Vec<i16> = (0..frames).map(|i| ((i as f32 * 0.35).sin() * 20_000.0) as i16).collect();
    dawsu_test_support::wav16(44_100, 1, &pcm)
}

/// The synthetic map with the unsaved lanes `Kick.wav` (200 ms) and `Tom.wav` (90 ms), Media on the
/// Mapset Folder.
fn opened(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let pack = scratch.path("pack");
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("Kick.wav"), hit(200)).unwrap();
    fs::write(pack.join("Tom.wav"), hit(90)).unwrap();
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, source);
    let n = h.state_mut();
    n.app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
        p.sample_browser_hint_seen = true;
        p.media_auto_play = false;
    });
    let map = n.app.document().unwrap().path.clone();
    for file in ["Kick.wav", "Tom.wav"] {
        n.app.add_lane_from_file(&map, &pack.join(file)).unwrap();
    }
    n.browser.switch_location(MediaLocation::Mapset);
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.source.as_ref().is_some_and(|s| s.lane_rows.contains_key("Kick.wav")));
    h.run_steps(3);
    assert!(!map.with_file_name("Kick.wav").exists(), "nothing is saved yet");
    (h, map)
}

fn file(name: &str) -> SampleIdentity {
    SampleIdentity::File(name.into())
}

fn row_of(n: &Native, lane: &SampleIdentity) -> usize {
    n.app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap()
}

/// The widget `label` of the Media panel; the lanes on the timeline can have the same name.
fn media_click(h: &mut Harness<'_, Native>, label: &str) {
    let zone = h.state().zones.right_zone.unwrap();
    h.query_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button && zone.contains_rect(n.rect())).expect(label).click();
    h.run_steps(3);
}

fn activate(h: &mut Harness<'_, Native>, lane: &SampleIdentity) {
    let row = row_of(h.state(), lane);
    h.state_mut().app.set_active_lane(row);
    h.run_steps(2);
}

fn heard_ms(n: &Native, key: &str) -> f64 {
    let snap = n.app.media_preview_snapshot().unwrap();
    assert_eq!(snap.key, key);
    snap.duration_ms
}

fn active_ms(n: &Native) -> f64 {
    let lane = &n.app.document().unwrap().composer.lanes[n.app.active_lane()];
    n.app.lane_clip(lane).unwrap().duration_ms()
}

fn assign(h: &mut Harness<'_, Native>) {
    let label = h.query_all_by_label_contains("Assign to ").next().unwrap().accesskit_node().label().unwrap();
    media_click(h, &label);
    wait_imports(h);
}

#[test]
fn an_unsaved_sample_is_the_same_one_for_preview_show_lane_and_assign() {
    let scratch = Scratch::new("smoke-unsaved-actions");
    let (mut h, map) = opened(&scratch);
    activate(&mut h, &file("Tom.wav"));
    media_click(&mut h, "Kick.wav");
    assert!((heard_ms(h.state(), "Kick.wav") - 200.0).abs() < 1.0);
    media_click(&mut h, "Show lane");
    wait_imports(&mut h);
    assert_eq!(h.state().app.error(), None);
    assert_eq!(h.state().app.active_lane(), row_of(h.state(), &file("Kick.wav")), "Show lane goes to the row that was heard");

    // The mapper's own name for the lane changes nothing about the file behind it.
    let n = h.state_mut();
    let mut layout = n.app.document().unwrap().lane_layout().cloned().unwrap_or_default();
    layout.lane_names.insert(dawsu_application::lane_layout_key(&file("Kick.wav")), "Big drum".into());
    n.app.set_lane_layout(layout).unwrap();
    h.run_steps(3);

    // On a lane with an osu! sound: a copy goes on it, and Undo takes it off again.
    let normal = h.state().app.document().unwrap().composer.lanes.iter().find(|l| matches!(l, SampleIdentity::Standard { .. })).unwrap().clone();
    activate(&mut h, &normal);
    let lanes_before = h.state().app.document().unwrap().composer.hitsounds().clone();
    media_click(&mut h, "Kick.wav");
    assign(&mut h);
    assert_eq!(h.state().app.error(), None);
    assert!((active_ms(h.state()) - 200.0).abs() < 1.0, "Assign uses the sound that was heard");
    assert_eq!(h.state().app.status(), "Assigned Kick.wav");
    h.state_mut().app.command("undo");
    h.run_steps(3);
    let hits = h.state().app.document().unwrap().composer.hitsounds();
    assert_eq!(hits.moments(), lanes_before.moments(), "one Undo takes it back");
    assert!(!hits.is_lane_hidden(&file("Kick.wav")));
    assert!(!map.with_file_name("Kick.wav").exists(), "the map folder is untouched");
}

#[test]
fn an_old_sample_after_replacement_can_be_previewed_and_assigned_but_has_no_lane_to_show() {
    let scratch = Scratch::new("smoke-superseded-show");
    let (mut h, map) = opened(&scratch);
    let kick = file("Kick.wav");
    activate(&mut h, &kick);
    let next = scratch.path("New.wav");
    fs::write(&next, hit(145)).unwrap();
    h.state_mut().app.replace_lane_sample(&map, &kick, &next).unwrap();
    activate(&mut h, &file("Tom.wav"));
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.source.as_ref().is_some_and(|s| s.lane_rows.contains_key("New.wav")));
    h.run_steps(3);
    media_click(&mut h, "Kick.wav");
    assert!((heard_ms(h.state(), "Kick.wav") - 200.0).abs() < 1.0);
    assert!(h.get_by_label("Show lane").accesskit_node().is_disabled(), "this row now plays New.wav");
    assert!((active_ms(h.state()) - 90.0).abs() < 1.0);
    assign(&mut h);
    assert!((active_ms(h.state()) - 200.0).abs() < 1.0);
    activate(&mut h, &file("New.wav"));
    assert!((active_ms(h.state()) - 145.0).abs() < 1.0, "Assign left the replacement alone");
}

#[test]
fn several_unsaved_and_saved_samples_show_their_lanes_in_one_step() {
    let scratch = Scratch::new("smoke-unsaved-several");
    let (mut h, _) = opened(&scratch);
    let n = h.state_mut();
    n.app.command("undo");
    n.app.command("undo");
    h.run_steps(3);
    let hidden = |n: &Native, name: &str| n.app.document().unwrap().composer.hitsounds().is_lane_hidden(&file(name));
    assert!(hidden(h.state(), "Kick.wav") && hidden(h.state(), "Tom.wav"));
    step_until(&mut h, Duration::from_secs(10), |n| !n.browser.jobs.busy());
    let n = h.state_mut();
    crate::browser::actions::import_as_lanes(&mut n.app, &mut n.browser, &["Kick.wav".into(), "Tom.wav".into()]);
    wait_imports(&mut h);
    assert_eq!(h.state().app.error(), None);
    assert!(!hidden(h.state(), "Kick.wav") && !hidden(h.state(), "Tom.wav"));
    h.state_mut().app.command("undo");
    assert!(hidden(h.state(), "Kick.wav") && hidden(h.state(), "Tom.wav"), "one Undo");
}

/// The fill of the Media button `label`.
fn fill(h: &Harness<'_, Native>, label: &str) -> egui::Color32 {
    let rect = h.query_all_by_label_contains(label).find(|n| n.accesskit_node().role() == Role::Button).expect(label).rect();
    let same = |r: egui::Rect| (r.min - rect.min).length() < 1.0 && (r.max - rect.max).length() < 1.0;
    let found = h.output().shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Rect(r) if same(r.rect) => Some(r.fill),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("{label} has no face"))
}

#[test]
fn add_is_the_bright_button_only_after_add_lane_opened_the_supplied_sounds() {
    let _palette = palette_lock();
    let scratch = Scratch::new("smoke-add-first");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib);
        p.sample_browser_hint_seen = true;
    });
    h.run_steps(2);
    let n = h.state_mut();
    n.add_lane.open(&mut n.app);
    h.run_steps(3);
    h.get_by_label("Browse supplied sounds").click();
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 11);
    h.run_steps(5);
    media_click(&mut h, "kick_punchy_02.wav");
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(2);
    let accent = theme::palette().accent;
    assert_eq!(fill(&h, "Add kick_punchy_02.wav"), accent);
    assert_ne!(fill(&h, "Assign to "), accent, "the lane's own sound is not the first thing to replace");

    // The next sound of the same visit, and then Media by itself: Assign is the bright one again.
    media_click(&mut h, "hat_closed.wav");
    assert_eq!(fill(&h, "Add hat_closed.wav"), accent);
    h.state_mut().browser.switch_location(MediaLocation::Mapset);
    h.run_steps(3);
    h.state_mut().browser.switch_location(MediaLocation::HitsoundLibrary);
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 11);
    h.run_steps(3);
    media_click(&mut h, "kick_punchy_02.wav");
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(2);
    assert_eq!(fill(&h, "Assign to "), accent);
    assert_ne!(fill(&h, "Add kick_punchy_02.wav"), accent);
}

#[test]
fn filtering_add_lane_keeps_the_library_and_file_buttons_in_place() {
    let scratch = Scratch::new("add-lane-filter-height");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| p.hitsound_library = Some(lib));
    let n = h.state_mut();
    n.add_lane.open(&mut n.app);
    h.run_steps(5);
    let buttons = |h: &Harness<'_, Native>| ["Browse supplied sounds", "Browse files…"].map(|name| h.get_by_label(name).rect().center());
    let before = buttons(&h);
    h.get_by_label_contains("Filter ").click();
    h.run_steps(2);
    h.input_mut().events.push(egui::Event::Text("kick".into()));
    h.run_steps(5);
    assert!(h.query_by_label_contains("No matches").is_some());
    assert_eq!(buttons(&h), before);
    super::click_at(&mut h, before[0], 1);
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 1);
    assert_eq!(h.state().browser.query.search, "kick");
    assert!(h.query_by_label("kick_punchy_02.wav").is_some());
}

#[test]
fn delivered_enter_goes_to_the_focused_sample_even_before_window_activation() {
    let scratch = Scratch::new("add-lane-delivered-enter");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib);
        p.sample_browser_hint_seen = true;
    });
    let n = h.state_mut();
    n.add_lane.open(&mut n.app);
    h.run_steps(4);
    h.get_by_label("Browse supplied sounds").click();
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 11);
    h.run_steps(30);
    h.input_mut().focused = false;
    let at = h.get_by_label("kick_punchy_02.wav").rect().center();
    super::click_at(&mut h, at, 1);
    h.run_steps(3);
    let has_kick = |h: &Harness<'_, Native>| h.state().app.document().unwrap().composer.hitsounds().lane(&file("kick_punchy_02.wav")).is_some();
    assert!(!has_kick(&h));
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait_imports(&mut h);
    assert!(has_kick(&h), "an Enter event delivered to the focused sample adds the same lane as its Add button");
}

#[test]
fn activating_a_supplied_sound_from_add_lane_keeps_the_existing_hits() {
    for clicks in [1, 2] {
        let scratch = Scratch::new(&format!("add-supplied-{clicks}"));
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let lib = pack_library(&scratch);
        let mut h = build_harness(&scratch);
        open_copied_map(&mut h, source);
        h.state_mut().app.update_preferences(|p| {
            p.hitsound_library = Some(lib);
            p.sample_browser_hint_seen = true;
        });
        h.run_steps(2);
        let n = h.state_mut();
        let before = n.app.document().unwrap().composer.hitsounds().clone();
        n.add_lane.open(&mut n.app);
        h.run_steps(3);
        h.get_by_label("Browse supplied sounds").click();
        step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 11);
        // Let the click that opened the library age out of egui's multi-click interval.
        h.run_steps(30);
        let at = h.get_by_label("kick_punchy_02.wav").rect().center();
        super::click_at(&mut h, at, clicks);
        if clicks == 1 {
            h.key_press(egui::Key::Enter);
        }
        h.run_steps(3);
        wait_imports(&mut h);
        let hits = h.state().app.document().unwrap().composer.hitsounds();
        assert_eq!(hits.lane_slots().count(), before.lane_slots().count(), "Add must not replace the active lane");
        assert_eq!(hits.moments(), before.moments());
        assert!(hits.lane(&file("kick_punchy_02.wav")).is_some(), "{clicks} click(s) should add the selected sample");
    }
}

#[test]
fn a_drop_and_a_waiting_assign_of_an_unsaved_sample_keep_to_their_lane() {
    let scratch = Scratch::new("smoke-unsaved-drop");
    let (mut h, map) = opened(&scratch);
    // A drop on a lane takes the same way as Assign.
    activate(&mut h, &file("Tom.wav"));
    let key = dawsu_application::presentation::scene_lane_key(&file("Tom.wav"));
    let n = h.state_mut();
    let drop = crate::browser::SampleDrop::Mapset { lane: key, path: "Kick.wav".into() };
    crate::browser::apply_drop(&mut n.app, &mut n.browser, &map, drop).unwrap();
    assert!((active_ms(h.state()) - 200.0).abs() < 1.0);
    h.state_mut().app.command("undo");
    h.run_steps(3);

    // Assign waits behind a sample that is still being cut. That one's new lane becomes the active
    // lane, so the waiting Assign must not land on it.
    let late = scratch.path("late.wav");
    let pcm: Vec<i16> = (0..4_800).map(|_| 0).chain((0..2_000).map(|i| if i % 40 < 20 { 9_000 } else { -9_000 })).collect();
    fs::write(&late, dawsu_test_support::wav16(48_000, 1, &pcm)).unwrap();
    activate(&mut h, &file("Tom.wav"));
    media_click(&mut h, "Kick.wav");
    let n = h.state_mut();
    let source = dawsu_application::sample_trim::ImportSource { path: late, trim: true };
    crate::browser::imports::queue(&mut n.app, &mut n.browser, map, vec![source], crate::browser::imports::ImportThen::AddLane);
    crate::browser::actions::assign_to_active_lane(&mut n.app, n.scene.as_ref(), &mut n.browser, "Kick.wav");
    assert_eq!(n.browser.pending_imports.len(), 2);
    wait_imports(&mut h);
    assert!(h.state().app.error().is_some_and(|e| e.contains("Active lane changed")), "{:?}", h.state().app.error());
    let hits = h.state().app.document().unwrap().composer.hitsounds();
    assert_eq!(hits.lane_slots().count(), 0, "no lane got another sound");
}

#[test]
fn a_picked_row_whose_sound_changed_previews_the_new_one() {
    let scratch = Scratch::new("smoke-unsaved-refresh");
    let (mut h, map) = opened(&scratch);
    media_click(&mut h, "Kick.wav");
    assert!((heard_ms(h.state(), "Kick.wav") - 200.0).abs() < 1.0);
    let n = h.state_mut();
    let row = row_of(n, &file("Tom.wav"));
    n.app.request_media_preview_lane("Kick.wav".into(), "Kick.wav".into(), row, None, false);
    assert!((heard_ms(n, "Kick.wav") - 90.0).abs() < 1.0, "an older sound than the lane has");
    crate::browser::actions::sync_primary(&mut n.app, &mut n.browser, map.parent(), true);
    assert!((heard_ms(n, "Kick.wav") - 200.0).abs() < 1.0, "the sound the lane has");
    assert!(n.app.media_preview_playback().is_none(), "it does not start by itself");
}
