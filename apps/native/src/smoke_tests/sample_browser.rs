//! Headless journeys for the sample browser: the window's tree, filter columns, pack credits and
//! favorites; the docked tab's pop-out and picked card; and "Start at hit" on import.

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
    let data = (pcm.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    pcm.iter().for_each(|s| b.extend_from_slice(&s.to_le_bytes()));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, b).unwrap();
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
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(harness.state()) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        harness.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(2);
}

fn shown(h: &Harness<'static, WideState>) -> usize {
    h.state().1.query_cache.as_ref().map_or(0, |c| c.result.rows.len())
}

#[test]
fn the_window_browses_a_folder_filters_by_pack_and_role_credits_the_pack_and_stars_with_f() {
    let scratch = Scratch::new("smoke-sample-browser-wide");
    let lib = pack_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    wide_until(&mut h, "the library scan", |(_, b)| cache.is_file() && b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));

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
    let deadline = Instant::now() + Duration::from_secs(5);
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
fn a_right_click_adds_a_tag_the_tags_filter_finds_it_and_remove_takes_it_off() {
    let scratch = Scratch::new("smoke-sample-browser-tags");
    let lib = pack_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    wide_until(&mut h, "the library scan", |(_, b)| cache.is_file() && b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));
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
    let deadline = Instant::now() + Duration::from_secs(5);
    while fs::read_to_string(&tags_file).map_or(true, |t| t.contains("Punchy")) {
        assert!(Instant::now() < deadline, "the removal was not saved");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_late_sample_shows_its_delay_and_ctrl_f_focuses_the_search() {
    let scratch = Scratch::new("smoke-sample-browser-late");
    let lib = pack_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    wide_until(&mut h, "the library scan", |(_, b)| cache.is_file() && b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));
    h.get_by_label("Folder Lasse").click();
    h.run_steps(3);
    // Thumbnails are made in the background for the rows on show.
    let root = lib.clone();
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
fn the_docked_tab_pops_out_shows_the_picked_card_and_brings_it_back() {
    let scratch = Scratch::new("smoke-sample-browser-dock");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| cache.is_file());
    harness.run_steps(3);

    // The docked tab has the same filters as equal tabs over grids of equal buttons.
    for tab in ["Role filter", "Slot filter", "Pack filter", "Tags filter"] {
        assert!(harness.query_by_label(tab).is_some(), "{tab}");
    }
    harness.get_by_label("Slot filter").click();
    harness.run_steps(2);
    let cells: Vec<egui::Rect> =
        ["normal-hitnormal", "normal-hitclap", "soft-hitnormal", "drum-hitwhistle"].iter().map(|n| harness.get_by_label(n).rect()).collect();
    assert!(
        cells.iter().all(|r| (r.width() - cells[0].width()).abs() < 0.5 && (r.height() - cells[0].height()).abs() < 0.5),
        "every slot button is the same size: {cells:?}"
    );
    assert!((cells[0].left() - cells[2].left()).abs() < 0.5, "the grid's columns line up");
    // The active-filter chip names the slot as the grid does.
    harness.get_by_label("soft-hitclap").click();
    harness.run_steps(2);
    harness.get_by_label("soft-hitclap ×").click();
    harness.run_steps(2);
    assert!(harness.state().browser.filters.slots.is_empty(), "the chip removes its filter");
    harness.get_by_label("Slot filter").click();
    harness.run_steps(2);
    harness.get_by_label("kick_punchy_02.wav").click();
    harness.run_steps(3);
    assert_eq!(harness.state().browser.selected_key(), Some("Lasse/kick_punchy_02.wav"));

    harness.get_by_label("Open in window").click();
    harness.run_steps(3);
    assert!(harness.state().browser.window_open);
    assert!(harness.query_by_label("The sample browser is in its own window.").is_some());
    assert!(harness.query_by_label("Drag this card onto a lane.").is_some(), "the picked sample is a card to drag");
    // In the headless test the window is drawn inside the main one: press the button through accessibility.
    harness.get_by_label("⇤ Bring back").click_accesskit();
    harness.run_steps(3);
    assert!(!harness.state().browser.window_open);
    assert!(harness.query_by_label("kick_punchy_02.wav").is_some(), "the list is back in the tab");
}

#[test]
fn start_at_hit_cuts_the_silence_on_import_and_can_be_turned_off() {
    let scratch = Scratch::new("smoke-sample-browser-trim");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| cache.is_file());
    harness.run_steps(3);

    assert!(harness.state().app.preferences().media_trim_to_attack, "on by default");
    let lanes_before = harness.state().scene.as_ref().map_or(0, |s| s.lanes.len());
    harness.get_by_label("snare_late.wav").click();
    harness.run_steps(3);
    harness.get_by_label("+ Import").click();
    step_until(&mut harness, Duration::from_secs(5), |n| n.scene.as_ref().is_some_and(|s| s.lanes.len() > lanes_before));
    let trimmed: Vec<PathBuf> = walk(&scratch.path("data/trimmed"));
    assert_eq!(trimmed.len(), 1, "one trimmed copy: {trimmed:?}");
    assert!(trimmed[0].ends_with("snare_late.wav"));
    let pcm = fs::read(&trimmed[0]).unwrap();
    let first = pcm[44..].as_chunks::<2>().0.iter().position(|c| i16::from_le_bytes(*c).unsigned_abs() >= 33).unwrap();
    assert!(first <= 23, "the hit starts within 0.5 ms (22 frames at 44.1 kHz): frame {first}");

    // Off: the original goes in, no new trimmed copy.
    harness.get_by_label("Start at hit").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().media_trim_to_attack);
    harness.get_by_label("hat_closed.wav").click();
    harness.run_steps(3);
    harness.get_by_label("+ Import").click();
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
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| cache.is_file());
    harness.run_steps(3);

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

fn walk(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    read.flatten()
        .flat_map(|e| {
            let p = e.path();
            if p.is_dir() { walk(&p) } else { vec![p] }
        })
        .collect()
}

/// Renders the browser for the owner's "dawsu! UI changes" page: `DAWSU_BROWSER_SHOTS=<folder>`
/// writes `sample-browser-window.png` and `sample-browser-docked.png` there. Off by default.
#[test]
fn render_sample_browser_shots() {
    let Ok(dir) = std::env::var("DAWSU_BROWSER_SHOTS") else { return };
    let _guard = warp_snapshot_guard();
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).unwrap();

    // The window, 1180 x 760, with a folder open and a sample picked.
    let scratch = Scratch::new("shots-sample-browser-wide");
    let lib = pack_library(&scratch);
    let mut h = wide_harness(&scratch, &lib);
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    wide_until(&mut h, "the library scan", |(_, b)| cache.is_file() && b.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == 11));
    h.state_mut().1.tree_expanded.insert("midorijeon [PRESETS]".into());
    h.run_steps(2);
    h.get_by_label("drum-hitnormal.wav").click();
    let root = lib.clone();
    wide_until(&mut h, "thumbnails and the preview", |(app, b)| {
        let done = b.services.thumbs.as_ref().is_some_and(|t| !t.busy()) && b.source.is_some() && !root.as_os_str().is_empty();
        done && app.media_preview_snapshot().is_some_and(|s| s.wave.is_some())
    });
    h.event(egui::Event::PointerGone);
    h.run_steps(10);
    h.render().expect("wgpu render").save(dir.join("sample-browser-window.png")).unwrap();

    // The docked tab in the editor, 1600 x 900, the Role grid open.
    let scratch = Scratch::new("shots-sample-browser-docked");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = pack_library(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| cache.is_file());
    harness.run_steps(3);
    harness.get_by_label("Role filter").click();
    harness.run_steps(2);
    harness.get_by_label("snare_late.wav").click();
    let root = lib.clone();
    step_until(&mut harness, Duration::from_secs(10), |n| {
        let b = &n.browser;
        let done = b.services.thumbs.as_ref().is_some_and(|t| !t.busy()) && b.source.is_some() && !root.as_os_str().is_empty();
        done && n.app.media_preview_snapshot().is_some_and(|s| s.wave.is_some())
    });
    harness.event(egui::Event::PointerGone);
    harness.run_steps(10);
    harness.render().expect("wgpu render").save(dir.join("sample-browser-docked.png")).unwrap();
}
