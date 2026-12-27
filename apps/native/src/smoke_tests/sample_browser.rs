//! Headless journeys for the sample browser: the window's tree, filter columns, pack credits and
//! favorites; the docked tab keeping its full browser while popped out; and "Start at hit" on import.

use super::*;
use crate::browser::{Browser, window};
use dawsu_application::browser_query::BrowserFilters;
use dawsu_application::media_facets::Role;
use dawsu_application::media_pool::{MediaLocation, MediaPoolIndex};
use std::path::Path;

/// A 16-bit mono WAV: `lead` frames of silence, then a decaying hit of `frames` frames.
fn write_hit(path: &Path, rate: u32, lead: usize, frames: usize) {
    let mut pcm: Vec<i16> = vec![0; lead];
    pcm.extend((0..frames).map(|i| ((i as f32 * 0.35).sin() * 22_000.0 * (-(i as f32) / (frames as f32 / 4.0)).exp()) as i16));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, dawsu_test_support::wav16(rate, 1, &pcm)).unwrap();
}

/// A library with one built-in pack (midorijeon's Anime kit, osu!-named files) and one unknown pack.
pub(crate) fn pack_library(scratch: &Scratch) -> PathBuf {
    let lib = scratch.path("library");
    let anime = lib.join("midorijeon [PRESETS]/[BASIC] Anime");
    for name in ["drum-hitnormal", "soft-hitclap", "drum-hitclap", "drum-hitfinish", "drum-hitwhistle", "soft-hitfinish", "soft-hitwhistle", "soft-sliderslide"]
    {
        write_hit(&anime.join(format!("{name}.wav")), 44_100, 0, 6_000);
    }
    write_hit(&lib.join("Lasse/kick_punchy_02.wav"), 44_100, 0, 9_000);
    // 10 ms of silence before the hit: plays late in osu!.
    write_hit(&lib.join("Lasse/snare_late.wav"), 44_100, 441, 9_000);
    write_hit(&lib.join("Lasse/hat_closed.wav"), 44_100, 0, 3_000);
    lib
}

/// Shows the library `lib` in the docked browser and waits until its files are read.
pub(super) fn show_library(harness: &mut Harness<'_, Native>, scratch: &Scratch, lib: &Path) {
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.to_path_buf());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let cache = MediaPoolIndex::cache_file_path(lib, &scratch.path("data/media-pool"));
    assert_eq!(cache.parent(), Some(scratch.path("data/media-pool").as_path()), "never in the mapper's own data folder");
    step_until(harness, Duration::from_secs(5), |_| cache.is_file());
    harness.run_steps(3);
}

type WideState = (Application, Browser);

fn wide_harness(scratch: &Scratch, lib: &Path) -> Harness<'static, WideState> {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib.to_path_buf()));
    let browser = Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() };
    Harness::builder()
        .with_size(egui::Vec2::from(window::WINDOW_SIZE))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, (app, browser): &mut WideState| {
                theme::apply(ui.ctx());
                // The app's own frame polls its background jobs (the preview decode) the same way.
                app.poll();
                egui::Frame::new().fill(theme::palette().panel).inner_margin(10).show(ui, |ui| window::show_wide(ui, app, None, browser));
            },
            (app, browser),
        )
}

fn wide_until(harness: &mut Harness<'static, WideState>, what: &str, mut ready: impl FnMut(&WideState) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !ready(harness.state()) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        harness.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(2);
}

/// The window on `pack_library`, with its 11 sounds read and listed.
fn scanned_wide(name: &str) -> (Scratch, PathBuf, Harness<'static, WideState>) {
    let scratch = Scratch::new(name);
    let lib = pack_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    wide_until(&mut h, "the library scan", |(_, b)| cache.is_file() && b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));
    (scratch, lib, h)
}

fn shown(h: &Harness<'static, WideState>) -> usize {
    h.state().1.query_cache.as_ref().map_or(0, |c| c.result.rows.len())
}

#[test]
fn the_window_browses_a_folder_filters_by_pack_and_role_credits_the_pack_and_stars_with_f() {
    let (scratch, lib, mut h) = scanned_wide("smoke-sample-browser-wide");

    // The tree starts at the place; a folder shows only its samples.
    h.get_by_label("Folder Lasse").click();
    h.run_steps(3);
    assert_eq!(h.state().1.query.folder.as_deref(), Some("Lasse"));
    assert_eq!(shown(&h), 3);
    h.get_by_label("Folder library").click();
    h.run_steps(3);
    assert_eq!((h.state().1.query.folder.clone(), shown(&h)), (None, 11), "the root shows everything");

    // Pack column: the built-in preset's name; Role column: AND across columns.
    h.get_by_label("midorijeon [BASIC] Anime (8)").click();
    h.run_steps(3);
    assert_eq!(shown(&h), 8);
    h.get_by_label("Kick (1)").click();
    h.run_steps(3);
    assert_eq!(shown(&h), 1, "Anime AND Kick");
    assert!(h.query_by_label("drum-hitnormal.wav").is_some());
    assert_eq!(h.state().1.filters.roles, [Role::Kick].into());

    // The preview names the pack's maker and says the role is from the guide.
    h.get_by_label("drum-hitnormal.wav").click();
    h.run_steps(3);
    let details = crate::browser::selected_details(&h.state().1).expect("a selected sample");
    assert!(details.pack_line.contains("by midorijeon"), "{}", details.pack_line);
    assert!(details.role_note.as_deref().is_some_and(|n| n.contains("listen to check")));

    // F stars the focused row once the tags file is read; the star is saved under the data folder.
    wide_until(&mut h, "the tags file", |(_, b)| b.services.tags.as_ref().is_some_and(|t| t.state() == dawsu_application::sample_tags::TagsState::Ready));
    h.key_press(egui::Key::F);
    h.run_steps(3);
    let tags_file = scratch.path("data/sample-tags.json");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !fs::read_to_string(&tags_file).is_ok_and(|t| t.contains("drum-hitnormal.wav")) {
        assert!(Instant::now() < deadline, "the favorite was not saved");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!lib.join("sample-tags.json").exists(), "nothing is written beside the pack");

    // Clear all brings every sample back.
    h.get_by_label("Clear all").click();
    h.run_steps(3);
    assert_eq!(h.state().1.filters, BrowserFilters::default());
    assert_eq!(shown(&h), 11);
}

#[test]
fn a_star_that_cannot_be_saved_shows_a_message() {
    let scratch = Scratch::new("smoke-sample-browser-star-lost");
    let lib = pack_library(&scratch);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
    let browser = Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() };
    let mut messages = crate::toasts::Stack::default();
    let mut h = Harness::builder()
        .with_size(egui::Vec2::from(window::WINDOW_SIZE))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_ui_state(
            move |ui, (app, browser): &mut WideState| {
                theme::apply(ui.ctx());
                app.poll();
                window::show_wide(ui, app, None, browser);
                messages.ui(ui.ctx());
            },
            (app, browser),
        );
    wide_until(&mut h, "the library scan", |(_, b)| b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));
    h.get_by_label("Folder Lasse").click();
    h.run_steps(3);
    h.get_by_label("hat_closed.wav").click();
    h.run_steps(3);
    wide_until(&mut h, "the tags file", |(_, b)| b.services.tags.as_ref().is_some_and(|t| t.state() == dawsu_application::sample_tags::TagsState::Ready));

    let read_only = |file: &Path, on: bool| {
        let mut rights = fs::metadata(file).unwrap().permissions();
        rights.set_readonly(on);
        fs::set_permissions(file, rights).unwrap();
    };
    let file = scratch.path("data/sample-tags.json");
    fs::write(&file, r#"{"format":1}"#).unwrap();
    read_only(&file, true);
    assert!(h.query_by_label("Stars and tags not saved").is_none());
    h.key_press(egui::Key::F);
    let deadline = Instant::now() + Duration::from_secs(20);
    while h.query_by_label("Stars and tags not saved").is_none() && Instant::now() < deadline {
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    read_only(&file, false);
    assert!(h.query_by_label("Stars and tags not saved").is_some(), "nobody told the mapper");
}

#[test]
fn exported_pack_files_show_their_instrument_with_the_osu_sound_after_it() {
    let scratch = Scratch::new("smoke-browser-pack-names");
    let lib = scratch.path("library");
    for (name, title) in [("drum-hitnormal", "Kick"), ("soft-hitclap", "Snare"), ("normal-hitclap", "")] {
        let path = lib.join(format!("My Kit/{name}.wav"));
        write_hit(&path, 44_100, 0, 6_000);
        let mut wav = fs::read(&path).unwrap();
        dawsu_application::bounce_plan::vst3_pack::add_wav_title(&mut wav, title);
        fs::write(&path, wav).unwrap();
    }
    let mut h = wide_harness(&scratch, &lib);
    wide_until(&mut h, "the pack", |(_, b)| b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 3));
    for label in ["Kick", "Snare", "normal-hitclap.wav"] {
        assert!(h.query_all_by_role(egui::accesskit::Role::Button).any(|b| b.accesskit_node().label().as_deref() == Some(label)), "{label}");
    }
    let (roles, names): (Vec<_>, Vec<_>) = {
        let source = h.state().1.source.as_ref().unwrap();
        source.entries.as_slice().iter().zip(&source.facets.samples).map(|(e, f)| (f.role, e.title.clone())).unzip()
    };
    assert_eq!(names, [Some("Kick".to_owned()), None, Some("Snare".to_owned())]);
    assert_eq!((roles[0], roles[2]), (Role::Kick, Role::Snare), "the role follows the instrument");
    h.state_mut().1.query.search = "kick".into();
    wide_until(&mut h, "a search by instrument", |(_, b)| b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 1));
    let entries = h.state().1.source.as_ref().unwrap().entries.clone();
    let row = h.state().1.query_cache.as_ref().unwrap().result.rows[0].entry_index;
    assert_eq!(entries.as_slice()[row].file_name, "drum-hitnormal.wav", "the file keeps its osu! name");
}

#[test]
fn a_right_click_adds_a_tag_the_tags_filter_finds_it_and_remove_takes_it_off() {
    let (scratch, _lib, mut h) = scanned_wide("smoke-sample-browser-tags");
    wide_until(&mut h, "the tags file", |(_, b)| b.services.tags.as_ref().is_some_and(|t| t.state() == dawsu_application::sample_tags::TagsState::Ready));

    // Right-click a row, type a new tag, press Add.
    h.get_by_label("hat_closed.wav").click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Add tag").focus();
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Add tag").type_text("Punchy");
    h.run_steps(2);
    h.get_by_label("Add").click();
    h.run_steps(3);
    let tagged = |h: &Harness<'static, WideState>| {
        h.state().1.services.tags.as_ref().unwrap().files_for_root(&h.state().1.root_key).get("Lasse/hat_closed.wav").is_some_and(|t| t.tags.contains("Punchy"))
    };
    assert!(tagged(&h), "the tag is on the right-clicked row");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Add tag").is_none(), "the menu closes");

    // The Tags column lists the new tag; picking it shows only that row.
    wide_until(&mut h, "the tag in the Tags column", |_| true);
    h.get_by_label("Punchy (1)").click();
    h.run_steps(3);
    assert_eq!(shown(&h), 1);
    assert!(h.query_by_label("hat_closed.wav").is_some());

    // Remove it again from the same menu.
    h.get_by_label("hat_closed.wav").click_secondary();
    h.run_steps(3);
    h.get_by_label("Remove tag \"Punchy\"").click();
    h.run_steps(3);
    assert!(!tagged(&h), "the tag is gone");
    let tags_file = scratch.path("data/sample-tags.json");
    let deadline = Instant::now() + Duration::from_secs(60);
    while fs::read_to_string(&tags_file).map_or(true, |t| t.contains("Punchy")) {
        assert!(Instant::now() < deadline, "the removal was not saved");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_late_sample_shows_its_delay_and_ctrl_f_focuses_the_search() {
    let (_scratch, root, mut h) = scanned_wide("smoke-sample-browser-late");
    h.get_by_label("Folder Lasse").click();
    h.run_steps(3);
    // Thumbnails are made in the background for the rows on show.
    wide_until(&mut h, "thumbnails", |(_, b)| {
        let (Some(thumbs), Some(source)) = (b.services.thumbs.as_ref(), b.source.as_ref()) else { return false };
        source.entries.as_slice().iter().filter(|e| e.rel_path.starts_with("Lasse/")).all(|e| thumbs.get(&root, e).is_some())
    });
    let late = {
        let (_, b) = h.state();
        let e = b.source.as_ref().unwrap().entries.as_slice().iter().find(|e| e.file_name == "snare_late.wav").unwrap().clone();
        b.services.thumbs.as_ref().unwrap().get(&root, &e).unwrap().attack
    };
    assert!((late.lead_ms - 10.0).abs() < 0.5, "{late:?}");
    assert_eq!(crate::browser::wave_paint::late_label(late).as_deref(), Some("+10 ms"));

    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(2);
    assert!(h.ctx.text_edit_focused(), "Ctrl+F puts the cursor in the search field");
}

#[test]
fn the_docked_tab_pops_out_keeps_the_docked_list_and_brings_it_back() {
    let scratch = Scratch::new("smoke-sample-browser-dock");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    show_library(&mut harness, &scratch, &lib);

    // The docked tab has the same filters as equal tabs over grids of equal buttons.
    for tab in ["Role filter", "Slot filter", "Pack filter", "Tags filter"] {
        assert!(harness.query_by_label(tab).is_some(), "{tab}");
    }
    harness.get_by_label("Slot filter").click();
    harness.run_steps(2);
    let cells: Vec<egui::Rect> = ["normal-hitnormal", "normal-hitclap", "soft-hitnormal", "drum-hitwhistle"]
        .iter()
        .map(|n| harness.get_by_role_and_label(egui::accesskit::Role::Button, n).rect())
        .collect();
    assert!(
        cells.iter().all(|r| (r.width() - cells[0].width()).abs() < 0.5 && (r.height() - cells[0].height()).abs() < 0.5),
        "every slot button is the same size: {cells:?}"
    );
    assert!((cells[0].left() - cells[2].left()).abs() < 0.5, "the grid's columns line up");
    // The active-filter chip names the slot as the grid does.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "soft-hitclap").click();
    harness.run_steps(2);
    harness.get_by_label("soft-hitclap ×").click();
    harness.run_steps(2);
    assert!(harness.state().browser.filters.slots.is_empty(), "the chip removes its filter");
    harness.get_by_label("Slot filter").click();
    harness.run_steps(2);
    harness.get_by_label("kick_punchy_02.wav").click();
    harness.run_steps(3);
    assert_eq!(harness.state().browser.selected_key.as_deref(), Some("Lasse/kick_punchy_02.wav"));

    harness.get_by_label_contains(crate::browser::entry_ui::OPEN_LABEL).click();
    harness.run_steps(3);
    assert!(harness.state().browser.window_open);
    assert!(harness.query_by_label("The sample browser is in its own window.").is_none(), "pop-out must not hide the docked Media tab");
    for tab in ["Role filter", "Slot filter", "Pack filter", "Tags filter"] {
        assert!(harness.query_by_label(tab).is_some(), "docked {tab} stays visible while popped out");
    }
    let right_zone = harness.state().zones.right_zone.expect("Right Zone stays visible while popped out");
    assert!(
        harness.query_all_by_label("kick_punchy_02.wav").any(|n| right_zone.contains(n.rect().center())),
        "docked Media sample list stays visible while the full sample browser is popped out"
    );
    // In the headless test the window is drawn inside the main one: press Bring back through accessibility.
    harness.get_by_label("⇤ Bring back").click_accesskit();
    harness.run_steps(3);
    assert!(!harness.state().browser.window_open);
    assert!(harness.query_by_label("kick_punchy_02.wav").is_some(), "the list stays visible after bringing back");
}

#[test]
fn start_at_hit_cuts_the_silence_on_import_and_can_be_turned_off() {
    let scratch = Scratch::new("smoke-sample-browser-trim");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    show_library(&mut harness, &scratch, &lib);

    assert!(harness.state().app.preferences().media_trim_to_attack, "on by default");
    let lanes_before = harness.state().scene.as_ref().map_or(0, |s| s.lanes.len());
    harness.get_by_label("snare_late.wav").click();
    harness.run_steps(3);
    harness.get_by_label("Add snare_late.wav").click();
    step_until(&mut harness, Duration::from_secs(5), |n| n.scene.as_ref().is_some_and(|s| s.lanes.len() > lanes_before));
    let trimmed: Vec<PathBuf> = walk(&scratch.path("data/trimmed"));
    assert_eq!(trimmed.len(), 1, "one trimmed copy: {trimmed:?}");
    assert!(trimmed[0].ends_with("snare_late.wav"));
    let pcm = fs::read(&trimmed[0]).unwrap();
    let first = pcm[44..].as_chunks::<2>().0.iter().position(|c| i16::from_le_bytes(*c).unsigned_abs() >= 33).unwrap();
    assert!(first <= 1, "the hit starts at once: frame {first}");

    // Off: the original goes in, no new trimmed copy.
    harness.get_by_label("Start at hit").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().media_trim_to_attack);
    harness.get_by_label("hat_closed.wav").click();
    harness.run_steps(3);
    harness.get_by_label("Add hat_closed.wav").click();
    harness.run_steps(5);
    assert_eq!(walk(&scratch.path("data/trimmed")).len(), 1);
}

#[test]
fn a_sample_dropped_on_the_empty_timeline_starts_at_its_hit() {
    let scratch = Scratch::new("smoke-sample-browser-drop-new-lane");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    show_library(&mut harness, &scratch, &lib);

    let lanes_before = harness.state().lanes.rows.len();
    let from = harness.get_by_label("snare_late.wav").rect().center();
    let to = egui::pos2(harness.state().view.drop_geom.time_left + 120.0, harness.state().view.drop_geom.outer.bottom() - 20.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    for pos in [egui::pos2(from.x + 20.0, from.y), to] {
        harness.input_mut().events.push(egui::Event::PointerMoved(pos));
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);
    wait_imports(&mut harness);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(harness.state().lanes.rows.len(), lanes_before + 1, "the drop adds one lane");
    let trimmed = walk(&scratch.path("data/trimmed"));
    assert_eq!(trimmed.len(), 1, "the late snare goes in cut to its hit: {trimmed:?}");
}

#[test]
fn a_lane_keeps_its_sound_when_the_first_of_two_dropped_samples_is_refused() {
    let scratch = Scratch::new("smoke-sample-browser-drop-first-refused");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let custom = scratch.path("custom");
    write_hit(&custom.join("tom.wav"), 44_100, 0, 8_820);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let native = harness.state_mut();
    native.app.update_preferences(|p| p.custom_media_folders = vec![custom.clone()]);
    let row = native.scene.as_ref().unwrap().lanes.iter().position(|l| l.can_replace && l.hit_count > 0).unwrap();
    let hits = |native: &Native| -> Vec<Vec<dawsu_foundation::SampleIdentity>> {
        native.app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.hits().cloned().collect()).collect()
    };
    let (before, lanes) = (hits(native), native.app.document().unwrap().composer.lanes.len());

    let drag = |path: &str| crate::browser::SampleDrag { path: path.into(), library: true, root: Some(custom.clone()) };
    native.drop_samples(Some(row), &[drag("gone.wav"), drag("tom.wav")]);
    wait_imports(&mut harness);
    let native = harness.state();
    assert_eq!(hits(native), before, "the hits of the lane keep their sound");
    assert_eq!(native.app.document().unwrap().composer.lanes.len(), lanes + 1, "the second sample is a new lane");
}

#[test]
fn a_sample_dropped_on_a_drum_row_starts_at_its_hit() {
    use dawsu_application::drum_view::DrumMapAction;
    let scratch = Scratch::new("smoke-sample-browser-drop-drum-row");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let custom = scratch.path("custom");
    // 100 ms of silence, then 200 ms of sound.
    write_hit(&custom.join("late_tom.wav"), 44_100, 4_410, 8_820);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let native = harness.state_mut();
    native.app.update_preferences(|p| p.custom_media_folders = vec![custom.clone()]);
    assert!(native.app.preferences().media_trim_to_attack, "Start at hit is on");
    let map = native.app.document().unwrap().path.clone();
    for action in [DrumMapAction::NewMap, DrumMapAction::AddRow] {
        native.drums.apply_action_and_sync(&mut native.app, &map, action).unwrap();
    }
    let row_index = native.drums.active_map(&native.app).unwrap().rows.len() - 1;
    assert!(native.drums.active_map(&native.app).unwrap().rows[row_index].lane.is_none(), "the new row has no lane");

    native.drop_on_drum_row(row_index, &crate::browser::SampleDrag { path: "late_tom.wav".into(), library: true, root: Some(custom) });
    wait_imports(&mut harness);
    let native = harness.state();
    assert!(native.app.error().is_none(), "{:?}", native.app.error());
    let key = native.drums.active_map(&native.app).unwrap().rows[row_index].lane.clone().expect("the row has a lane");
    let lanes = native.app.document().unwrap().composer.hitsounds().lanes();
    let lane = lanes.iter().find(|l| dawsu_hitsounding::drums::lane_key(l) == key).expect("the lane is in the map");
    let ms = native.app.lane_clip(&lane.identity).expect("the lane has its sound").duration_ms();
    assert!(ms < 250.0, "the 100 ms of silence are cut from the 300 ms file: {ms} ms");
}

#[test]
fn a_sample_dropped_on_a_drum_reaches_it_after_the_rows_changed_places() {
    use dawsu_application::drum_view::DrumMapAction;
    let scratch = Scratch::new("smoke-sample-browser-drop-moved-drum");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let custom = scratch.path("custom");
    write_hit(&custom.join("late_tom.wav"), 44_100, 4_410, 8_820);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let native = harness.state_mut();
    native.app.update_preferences(|p| p.custom_media_folders = vec![custom.clone()]);
    assert!(native.app.preferences().media_trim_to_attack, "Start at hit is on");
    let map = native.app.document().unwrap().path.clone();
    for action in [DrumMapAction::NewMap, DrumMapAction::AddRow, DrumMapAction::AddRow] {
        native.drums.apply_action_and_sync(&mut native.app, &map, action).unwrap();
    }
    // Each drum and its lane, whatever its place in the list.
    let drums = |native: &Native| -> std::collections::BTreeMap<String, Option<String>> {
        native.drums.active_map(&native.app).unwrap().rows.iter().map(|r| (r.id.clone(), r.lane.clone())).collect()
    };
    let mut before = drums(native);
    let last = before.len() - 1;
    let dropped_on = native.drums.active_map(&native.app).unwrap().rows[last - 1].id.clone();

    native.drop_on_drum_row(last - 1, &crate::browser::SampleDrag { path: "late_tom.wav".into(), library: true, root: Some(custom) });
    assert!(!native.browser.pending_imports.is_empty(), "the sample is still being cut");
    native.drums.apply_action_and_sync(&mut native.app, &map, DrumMapAction::MoveRow { from_index: last, to_index: 0 }).unwrap();
    wait_imports(&mut harness);

    let native = harness.state();
    assert!(native.app.error().is_none(), "{:?}", native.app.error());
    let mut after = drums(native);
    assert!(after.remove(&dropped_on).unwrap().is_some(), "the drum under the drop has the new lane");
    before.remove(&dropped_on);
    assert_eq!(after, before, "the other drums keep their lanes");
}

#[test]
fn the_sidebar_shows_the_way_into_the_browser_a_breadcrumb_a_one_time_hint_f3_and_a_view_menu_entry() {
    let scratch = Scratch::new("smoke-sample-browser-entry");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    show_library(&mut harness, &scratch, &lib);

    // One clear button, with its shortcut.
    let open = crate::browser::entry_ui::OPEN_LABEL;
    assert!(harness.query_by_label_contains(open).is_some(), "the sidebar has an {open:?} button");

    // The first time: a hint. "Got it" closes it for good (saved in the preferences file).
    let hint = "The sample browser has a folder tree";
    assert!(harness.query_by_label_contains(hint).is_some(), "the one-time hint shows");
    harness.get_by_label("Got it").click();
    harness.run_steps(2);
    assert!(harness.query_by_label_contains(hint).is_none(), "the hint is gone");
    assert!(harness.state().app.preferences().sample_browser_hint_seen);

    // The breadcrumb: the place and the open folder; a part opens the window at that folder.
    harness.state_mut().browser.query.folder = Some("Lasse".into());
    harness.run_steps(3);
    assert!(harness.query_by_label("Open the browser at Lasse").is_some());
    harness.get_by_label("Open the browser at library").click();
    harness.run_steps(2);
    assert!(harness.state().browser.window_open, "the crumb opens the window");
    assert_eq!(harness.state().browser.query.folder, None, "at the place's root");

    // F3 closes and opens it; so does View > Sample browser.
    harness.key_press(crate::browser::entry_ui::SHORTCUT);
    harness.run_steps(2);
    assert!(!harness.state().browser.window_open, "F3 closes the window");
    harness.key_press(crate::browser::entry_ui::SHORTCUT);
    harness.run_steps(2);
    assert!(harness.state().browser.window_open, "F3 opens it");
    harness.state_mut().browser.window_open = false;
    harness.run_steps(2);
    click_menu_item(&mut harness, "View", "Sample browser");
    harness.run_steps(2);
    assert!(harness.state().browser.window_open, "View > Sample browser opens it");
}

#[test]
fn pack_filter_shows_whole_pack_import_and_optional_auto_fit_replaces_slots_in_one_undo() {
    let scratch = Scratch::new("smoke-sample-browser-pack-autofit");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    let pack = lib.join("Custom Kit");
    // Two files match existing single-index osu! slots in the synthetic map (`soft-hitwhistle`
    // and `drum-hitfinish`), plus one non-slot file that must be added as a new lane.
    write_hit(&pack.join("soft-hitwhistle.wav"), 44_100, 0, 6_000);
    write_hit(&pack.join("drum-hitfinish.wav"), 44_100, 0, 6_000);
    write_hit(&pack.join("extra_perc.wav"), 44_100, 0, 6_000);
    // A second folder so Pack filtering narrows the list.
    write_hit(&lib.join("Other/spare_kick.wav"), 44_100, 0, 6_000);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    show_library(&mut harness, &scratch, &lib);

    assert!(!harness.state().browser.auto_fit_pack, "auto_fit_pack must be off by default");
    assert!(harness.query_by_label("Add 3 lanes").is_none(), "pack import strip stays hidden before picking a pack");
    assert!(harness.query_by_label("Auto-fit to current map").is_none());

    // Filter to Custom Kit in the docked tab: the whole-pack strip appears with the optional checkbox.
    harness.get_by_label("Pack filter").click();
    harness.run_steps(2);
    harness.get_by_label("Custom Kit (3)").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Add 3 lanes").is_some(), "pack import button shows for filtered pack");
    assert!(harness.query_by_label("Auto-fit to current map").is_some(), "auto-fit checkbox shows beside it");
    assert!(!harness.state().browser.auto_fit_pack, "auto_fit_pack stays off until opted in");

    // Opt in to Auto-fit to current map and click Add 3 lanes.
    harness.get_by_label("Auto-fit to current map").click();
    harness.run_steps(2);
    assert!(harness.state().browser.auto_fit_pack);

    let visible_lanes_before = harness.state().scene.as_ref().unwrap().lane_order.len();
    let custom_samples_before = harness.state().scene.as_ref().unwrap().lanes.iter().filter(|l| l.sample.is_some()).count();
    let hits_before = total_hits(harness.state());
    let hist_before = harness.state().app.document().unwrap().composer.history.position();

    harness.get_by_label("Replace matching slots (3)").click();
    harness.run_steps(3);
    wait_imports(&mut harness);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());

    let scene = harness.state().scene.as_ref().unwrap();
    assert_eq!(scene.lane_order.len(), visible_lanes_before + 1, "2 matched slots replaced in place, 1 unmatched file added as new visible lane");
    assert_eq!(
        scene.lanes.iter().filter(|l| l.sample.is_some()).count(),
        custom_samples_before + 3,
        "2 replaced lanes + 1 new lane all carry imported samples"
    );
    assert_eq!(total_hits(harness.state()), hits_before, "existing hits on replaced lanes are preserved");
    assert_eq!(harness.state().app.document().unwrap().composer.history.position(), hist_before + 1, "whole-pack auto-fit records a single Undo step");

    // One Undo reverses both the in-place slot replacements and the newly added lane.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    let scene_after_undo = harness.state().scene.as_ref().unwrap();
    assert_eq!(harness.state().app.document().unwrap().composer.history.position(), hist_before, "one Undo returns to pre-import history position");
    assert!(
        !scene_after_undo.lane_order.iter().filter_map(|&idx| scene_after_undo.lanes.get(idx)).any(|l| l.sample.as_deref() == Some("sparkle.wav")),
        "one Undo hides the newly added unmatched lane"
    );
    assert!(
        scene_after_undo.lanes.iter().filter(|l| l.sample.is_some()).all(|l| l.hit_count == 0),
        "one Undo moves hits back off the replaced custom sample lanes onto their original skin slots"
    );
    assert_eq!(total_hits(harness.state()), hits_before);
}

#[test]
fn delete_button_only_appears_in_mapset_and_archives_deleted_sample_before_refreshing() {
    let scratch = Scratch::new("smoke-sample-browser-delete-mapset");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mapset = source.parent().unwrap().to_path_buf();
    let sample_a = mapset.join("custom_snare.wav");
    let sample_b = mapset.join("custom_hat.wav");
    write_hit(&sample_a, 44_100, 0, 6_000);
    write_hit(&sample_b, 44_100, 0, 4_000);
    let orig_bytes = fs::read(&sample_a).unwrap();

    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });

    // 1. Hitsound Library: selecting a sample must NEVER show a Delete button.
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let lib_cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |n| lib_cache.is_file() && n.browser.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));
    harness.run_steps(3);
    harness.get_by_label("kick_punchy_02.wav").click();
    harness.run_steps(3);
    assert_eq!(harness.state().browser.selected_key.as_deref(), Some("Lasse/kick_punchy_02.wav"));
    let right_zone = harness.state().zones.right_zone.expect("Right Zone visible");
    assert!(
        !harness.query_all_by_label("Delete").any(|n| n.accesskit_node().role() == egui::accesskit::Role::Button && right_zone.contains(n.rect().center())),
        "Hitsound Library must never show a Delete button in the Sample Browser"
    );

    // 2. Mapset: selecting a mapset .wav shows Delete -> confirmation bar -> deletes, archives, refreshes.
    harness.state_mut().browser.switch_location(MediaLocation::Mapset);
    step_until(&mut harness, Duration::from_secs(5), |n| n.browser.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 2));
    harness.run_steps(3);
    harness.get_by_label("custom_snare.wav").click();
    harness.run_steps(3);
    assert_eq!(harness.state().browser.selected_key.as_deref(), Some("custom_snare.wav"));

    harness.get_by_label("More…").click();
    harness.run_steps(3);
    let delete_btn = harness
        .query_all_by_label("Delete")
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
        .expect("Mapset location must show a Delete button when a sample is selected");
    delete_btn.click();
    harness.run_steps(3);
    assert_eq!(harness.state().browser.confirm_delete_mapset.as_deref(), Some(&["custom_snare.wav".to_string()][..]));
    assert!(
        harness.query_by_label_contains("Delete 1 sample(s) from mapset folder? (Backed up to removed-samples)").is_some(),
        "inline confirmation bar must appear"
    );

    harness.get_by_label("Yes, delete").click();
    harness.run_steps(3);

    assert!(!sample_a.exists(), "custom_snare.wav must be removed from the mapset folder: {:?}", harness.state().app.error());
    assert!(sample_b.exists(), "unselected custom_hat.wav must remain in the mapset folder");
    assert!(harness.state().browser.confirm_delete_mapset.is_none());
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    let archived = walk(&scratch.path("data/removed-samples"));
    assert_eq!(archived.len(), 1, "deleted sample must be archived in data/removed-samples: {archived:?}");
    assert_eq!(fs::read(&archived[0]).unwrap(), orig_bytes, "archived copy bytes must match deleted sample");

    step_until(&mut harness, Duration::from_secs(5), |n| n.browser.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 1));
    harness.run_steps(3);
    assert!(harness.query_by_label("custom_snare.wav").is_none(), "deleted sample must disappear from the browser list");
    assert!(harness.query_by_label("custom_hat.wav").is_some(), "remaining mapset sample must stay visible");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    read.flatten()
        .flat_map(|e| {
            let p = e.path();
            if p.is_dir() { walk(&p) } else { vec![p] }
        })
        .collect()
}

#[test]
fn media_primary_follows_ctrl_deselect_and_filter_without_importing_hidden_picks() {
    let scratch = Scratch::new("media-primary-sync");
    let lib = pack_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    wide_until(&mut h, "scan", |(_, b)| b.cached_row_count() == 11);
    assert!(h.get_by_label("Assign").accesskit_node().is_disabled());
    assert!(h.query_by_label("Open a difficulty first.").is_some());
    let first = "drum-hitclap.wav";
    let second = "drum-hitfinish.wav";
    h.get_by_label(first).click();
    h.run_steps(3);
    h.get_by_label(second).click_modifiers(CTRL);
    h.run_steps(3);
    assert!(h.get_by_label("Add 2 lanes").accesskit_node().is_disabled());
    assert!(h.state().0.media_preview_snapshot().is_some_and(|s| s.key.ends_with(second)));
    // Move past the double-click interval before removing the primary.
    h.run_steps(36);
    h.get_by_label(second).click_modifiers(CTRL);
    h.run_steps(3);
    assert!(h.state().0.media_preview_snapshot().is_some_and(|s| s.key.ends_with(first)));
    assert!(h.state().1.selected_key.as_deref().unwrap().ends_with(first));
    h.state_mut().1.query.search = "*kick*".into();
    wide_until(&mut h, "filter", |(_, b)| b.cached_row_count() == 1);
    assert!(h.state().1.selected_key.is_none());
    // Cancelling leaves the last decoded clip cached. It must not be audible or actionable.
    assert!(h.state().0.media_preview_playback().is_none());
    assert!(h.get_by_label("Play preview").accesskit_node().is_disabled());
    assert!(h.get_by_label("Edit…").accesskit_node().is_disabled());
    h.state_mut().1.query.search.clear();
    wide_until(&mut h, "clear filter", |(_, b)| b.cached_row_count() == 11);
    assert!(h.state().0.media_preview_snapshot().is_some_and(|s| s.key.ends_with(first)));
}

#[test]
fn docked_media_only_builds_a_filtered_batch_when_dragging_starts() {
    use crate::browser_table::BATCH_BUILDS;
    let scratch = Scratch::new("smoke-sample-drag-work");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    h.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    step_until(&mut h, Duration::from_secs(5), |s| s.browser.cached_row_count() == 11);
    h.run_steps(3);
    let key = "Lasse/kick_punchy_02.wav";
    let other = "Lasse/snare_late.wav";
    h.state_mut().browser.selected_keys = vec![other.into(), "hidden.wav".into(), key.into()];
    BATCH_BUILDS.set(0);
    h.run_steps(6);
    assert_eq!(BATCH_BUILDS.get(), 0, "idle frames should not collect drag batches");

    let pos = h.get_by_label("kick_punchy_02.wav").rect().center();
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.step();
    h.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    h.input_mut().events.push(egui::Event::PointerMoved(pos - egui::vec2(30., 0.)));
    h.run_steps(4);
    let batch = egui::DragAndDrop::payload::<crate::browser::SampleDragBatch>(&h.ctx).expect("multi-file drag");
    let paths: Vec<_> = batch.items.iter().map(|item| item.path.as_str()).collect();
    assert_eq!(paths.len(), 2);
    assert!(paths.contains(&key) && paths.contains(&other));
    assert!(batch.items.iter().all(|item| item.library && item.root.as_ref() == Some(&lib)));
    assert_eq!(BATCH_BUILDS.get(), 1, "the same payload survives later drag frames");
}

/// A long library: a kick folder full of whistles, long lists of snares and the plain `Kick.wav`.
fn long_library(scratch: &Scratch) -> PathBuf {
    let lib = scratch.path("library");
    for i in 0..40 {
        write_hit(&lib.join(format!("Kick kit/a_whistle_{i:02}.wav")), 44_100, 0, 2_000);
        write_hit(&lib.join(format!("Snares/snare_{i:02}.wav")), 44_100, 0, 2_500);
    }
    write_hit(&lib.join("Loose/Kick.wav"), 44_100, 0, 9_000);
    lib
}

fn lane_files(native: &Native) -> Vec<String> {
    native.scene.as_ref().unwrap().lanes.iter().filter_map(|l| l.sample.clone()).collect()
}

#[test]
fn add_lane_opens_the_supplied_sounds_and_the_typed_kick_is_what_goes_in() {
    let scratch = Scratch::new("smoke-add-lane-supplied");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = long_library(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = false;
        p.right_zone_tab = "history".into();
        p.sample_browser_hint_seen = true;
    });
    h.state_mut().browser.query.search = "left over".into();
    h.run_steps(2);
    let native = h.state_mut();
    native.add_lane.open(&mut native.app);
    h.run_steps(3);
    assert!(h.query_by_label("Browse files…").is_some(), "files from the PC stay");
    assert!(h.query_by_label("Select all").is_some(), "hidden lanes stay");
    h.get_by_label("Browse supplied sounds").click();
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 81);
    h.run_steps(5);
    assert!(!h.state().add_lane.open);
    assert_eq!(h.state().browser.location, MediaLocation::HitsoundLibrary);
    assert!(h.state().zones.right_zone.is_some(), "Media shows");
    assert!(h.ctx.text_edit_focused(), "the search field is ready to type in");

    // Search snare, go down the list, then search kick.
    replace_focused_text(&mut h, "snare");
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 40);
    h.run_steps(2);
    let list = h.get_by_label("snare_00.wav").rect();
    scroll_at(&mut h, list.center(), -700.0);
    h.run_steps(30);
    assert!(h.query_by_label("snare_00.wav").is_none(), "scrolled down");
    // An ordinary refresh keeps the place in the list.
    let offset = h.state().browser.docked_offset();
    h.get_by_label("Refresh media folder").click();
    h.run_steps(30);
    assert_eq!(h.state().browser.docked_offset(), offset, "a refresh keeps the place");
    let row = h.state().zones.right_zone.unwrap().center();
    h.hover_at(egui::pos2(row.x, list.center().y));
    h.run_steps(1);
    h.get_by(|n| n.role() == egui::accesskit::Role::TextInput && n.value().as_deref() == Some("snare")).focus();
    h.run_steps(2);
    replace_focused_text(&mut h, "kick");
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 41);
    h.run_steps(2);
    let kick = h.get_by_label("Kick.wav").rect();
    assert!((kick.top() - list.top()).abs() < 1.0, "Kick.wav is first and on show: {kick:?}, the first snare was at {list:?}");

    // The click where the list was scrolled to picks the kick, and the button names it.
    h.get_by_label("Kick.wav").click();
    step_until(&mut h, Duration::from_secs(5), |n| n.app.media_preview_snapshot().is_some_and(|s| s.key == "Loose/Kick.wav" && !s.loading));
    h.run_steps(2);
    let heard = h.state().app.media_preview_snapshot().unwrap().duration_ms;
    assert!(h.query_by_label_contains("Assign to ").is_some(), "Assign stays its own button");
    let before = lane_files(h.state());
    h.get_by_label("Add Kick.wav").focus();
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    wait_imports(&mut h);
    let added: Vec<_> = lane_files(h.state()).into_iter().filter(|f| !before.contains(f)).collect();
    assert_eq!(added.len(), 1, "{added:?}");
    assert!(added[0].to_lowercase().contains("kick"), "{added:?}");
    let n = h.state();
    let row = n.scene.as_ref().unwrap().lanes.iter().position(|l| l.sample.as_ref() == Some(&added[0])).unwrap();
    let id = &n.app.document().unwrap().composer.lanes[row];
    assert!((n.app.lane_clip(id).unwrap().duration_ms() - heard).abs() < 1.0, "the lane plays the file that was heard");

    // One Undo takes the lane off the list, Redo brings it back.
    let visible = |n: &Native| n.lanes.rows.len();
    let with = visible(h.state());
    let native = h.state_mut();
    native.app.command("undo");
    h.run_steps(3);
    assert_eq!(visible(h.state()), with - 1);
    h.state_mut().app.command("redo");
    h.run_steps(3);
    assert_eq!(visible(h.state()), with);
}

#[test]
fn a_new_search_takes_the_keyboard_and_the_scroll_back_to_the_top_in_both_views() {
    let scratch = Scratch::new("smoke-browser-search-reset");
    let lib = long_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    wide_until(&mut h, "scan", |(_, b)| b.cached_row_count() == 81);
    h.state_mut().1.query.search = "snare".into();
    wide_until(&mut h, "snare", |(_, b)| b.cached_row_count() == 40);
    let top = h.get_by_label("snare_00.wav").rect().top();
    h.get_by_label("snare_00.wav").click();
    h.run_steps(2);
    for _ in 0..30 {
        h.key_press(egui::Key::ArrowDown);
        h.run_steps(1);
    }
    assert!(h.state().1.window_row_focused);
    assert_eq!(h.state().1.selected_key.as_deref(), Some("Snares/snare_30.wav"));
    assert!(h.query_by_label("snare_00.wav").is_none(), "scrolled down");
    // snare_30 is also in this result: neither the keyboard nor Add may stay on it.
    h.state_mut().1.query.search = "snare_".into();
    h.run_steps(3);
    assert!(!h.state().1.window_row_focused, "no row has the keyboard");
    assert_eq!(h.state().1.selected_key, None);
    assert!((h.get_by_label("snare_00.wav").rect().top() - top).abs() < 1.0);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().1.selected_key, None, "Enter does not pick a leftover row");
    // Nothing found, then back.
    h.state_mut().1.query.search = "nothing here".into();
    h.run_steps(3);
    assert!(h.query_by_label_contains("No samples match").is_some());
    assert!(h.get_by_label("Add lane").accesskit_node().is_disabled());
    h.state_mut().1.query.search = "kick".into();
    h.run_steps(3);
    assert!((h.get_by_label("Kick.wav").rect().top() - top).abs() < 1.0);
}

#[test]
fn add_lane_says_how_to_go_on_without_a_library_and_names_its_pick() {
    let scratch = Scratch::new("smoke-add-lane-no-library");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| p.hitsound_library = None);
    let native = h.state_mut();
    native.add_lane.open(&mut native.app);
    h.run_steps(3);
    assert!(h.get_by_label("Browse supplied sounds").accesskit_node().is_disabled());
    assert!(h.query_by_label_contains("No hitsound library folder yet").is_some());
    assert!(!h.get_by_label("Browse files…").accesskit_node().is_disabled());
    let first = dawsu_application::presentation::lane_add_candidate_list(&h.state().app, &h.state().app.document().unwrap().path).unwrap()[0].2.clone();
    assert!(h.query_by_label(&format!("Add {first}")).is_some(), "Add names {first}");

    // With one, the narrow window opens its Media panel over the lanes.
    let lib = pack_library(&scratch);
    h.state_mut().add_lane.open = false;
    h.state_mut().app.update_preferences(|p| p.hitsound_library = Some(lib));
    h.run_steps(2);
    let native = h.state_mut();
    native.add_lane.open(&mut native.app);
    h.run_steps(3);
    h.get_by_label("Browse supplied sounds").click();
    step_until(&mut h, Duration::from_secs(10), |n| n.browser.cached_row_count() == 11);
    h.run_steps(3);
    assert!(h.state().zones.right_zone.is_some(), "Media shows in a narrow window");
    assert!(h.query_by_label("Hide Side Panel").is_some());
}

#[test]
fn a_row_previews_its_own_file_after_the_lanes_changed_places() {
    let scratch = Scratch::new("smoke-browser-preview-identity");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let folder = source.parent().unwrap().to_path_buf();
    write_hit(&folder.join("short_tom.wav"), 44_100, 0, 4_410);
    write_hit(&folder.join("long_tom.wav"), 44_100, 0, 13_230);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    let native = h.state_mut();
    let map = native.app.document().unwrap().path.clone();
    native.app.drop_samples(&map, None, &[folder.join("short_tom.wav"), folder.join("long_tom.wav")]).unwrap();
    native.app.update_preferences(|p| p.show_browser = true);
    h.run_steps(5);
    step_until(&mut h, Duration::from_secs(5), |n| n.browser.source.as_ref().is_some_and(|s| s.lane_rows.contains_key("long_tom.wav")));
    let native = h.state_mut();
    let rows = &mut native.browser.source.as_mut().unwrap().lane_rows;
    let (short, long) = (rows["short_tom.wav"], rows["long_tom.wav"]);
    rows.insert("short_tom.wav".into(), long);
    rows.insert("long_tom.wav".into(), short);
    let entry = native.browser.source.as_ref().unwrap().entries.as_slice().iter().find(|e| e.rel_path == "short_tom.wav").unwrap().clone();
    crate::browser::actions::trigger_preview(&mut native.app, &mut native.browser, Some(&folder), &entry, false);
    step_until(&mut h, Duration::from_secs(5), |n| n.app.media_preview_snapshot().is_some_and(|s| !s.loading));
    let outline = h.state().app.media_preview_snapshot().unwrap().outline.unwrap();
    assert!((outline.ms - 100.0).abs() < 2.0, "the 100 ms file, not the 300 ms one: {}", outline.ms);
}
