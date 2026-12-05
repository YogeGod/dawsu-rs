//! P3-02 S2: the Mapset overview panel (Song row + one row per difficulty, baked textures).

use super::*;
use std::collections::HashMap;

/// The synthetic `[Hitsounds]` + `[Hard]` mapset plus `[Easy]` and `[Normal]`; returns the folder
/// and the `[Hard]` path.
fn four_diff_mapset(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let (_, hard) = copy_synthetic_multi_diff(scratch);
    let text = fs::read_to_string(&hard).expect("read Hard");
    for (version, hits) in [("Easy", 2), ("Normal", 3)] {
        let mut map = text.replace("Version:Hard", &format!("Version:{version}"));
        // Fewer hit objects: keep the first `hits` lines of [HitObjects].
        let objects = map.find("[HitObjects]\n").unwrap() + "[HitObjects]\n".len();
        let kept: String = map[objects..].lines().take(hits).map(|l| format!("{l}\n")).collect();
        map.truncate(objects);
        map.push_str(&kept);
        fs::write(hard.with_file_name(format!("dawsu! - Journey (Tests) [{version}].osu")), map).expect("write diff");
    }
    (hard.parent().unwrap().to_path_buf(), hard)
}

/// Steps until the overview lists all 4 difficulties and no summary job runs.
fn settle_overview(harness: &mut Harness<'_, Native>) {
    step_until(harness, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == 4 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
}

/// Turns View › Mapset overview on: the panel ships hidden (R-FIX-EMAIN owner decision).
fn show_overview(harness: &mut Harness<'_, Native>) {
    harness.state_mut().app.update_preferences(|p| p.show_mapset_overview = true);
}

fn open_four_diffs(scratch: &Scratch) -> Harness<'static, Native> {
    let (_, hard) = four_diff_mapset(scratch);
    let mut harness = build_harness(scratch);
    show_overview(&mut harness);
    open_copied_map(&mut harness, hard);
    settle_overview(&mut harness);
    harness
}

fn uploads(harness: &Harness<'_, Native>) -> usize {
    crate::mapset_overview::state(&harness.ctx).lock().unwrap().textures.uploads
}

/// The overview rows top to bottom, by their screen-reader labels.
fn row_labels(harness: &Harness<'_, Native>) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = harness
        .query_all_by_label_contains("Mapset overview: ")
        .map(|n| (n.rect().top(), {
            // A Label node carries its text as the value.
            let node = n.accesskit_node();
            node.label().filter(|l| !l.is_empty()).or_else(|| node.value()).unwrap_or_default().trim_start_matches("Mapset overview: ").to_string()
        }))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, l)| l).collect()
}

fn set_stars(harness: &mut Harness<'_, Native>, stars: &[(&str, f64)]) {
    let ov = harness.state().app.mapset_overview().clone();
    let by_path: HashMap<PathBuf, f64> = stars
        .iter()
        .map(|(v, s)| (ov.rows.iter().find(|r| r.version == *v).unwrap().path.clone(), *s))
        .collect();
    harness.state_mut().app.set_mapset_overview_stars(by_path);
    harness.run_steps(2);
}

/// Steps through the application's 300 ms open-row debounce until `done`.
fn wait_debounce(harness: &mut Harness<'_, Native>, mut done: impl FnMut(&Native) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "the open row never rebuilt");
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
    }
    harness.run_steps(3);
}

fn open_row_revision(native: &Native) -> u64 {
    let open = native.app.document().map(|d| d.path.clone());
    native.app.mapset_overview().rows.iter().find(|r| Some(&r.path) == open.as_ref()).map_or(0, |r| r.revision)
}

/// Adds a hit at `ms` on the first lane that takes one.
fn add_hit(harness: &mut Harness<'_, Native>, ms: f64) {
    let lanes = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| harness.state_mut().app.toggle_step_hit(row, ms)), "no lane took a hit at {ms} ms");
}

#[test]
fn mapset_overview_lists_every_diff_in_order() {
    let scratch = Scratch::new("overview-order");
    let mut harness = open_four_diffs(&scratch);
    // Unrated: [Hitsounds] pinned first, then by hit count.
    assert_eq!(row_labels(&harness), ["Song", "Hitsounds", "Hard", "Normal", "Easy"]);
    set_stars(&mut harness, &[("Easy", 4.8), ("Normal", 2.3), ("Hard", 3.4)]);
    assert_eq!(row_labels(&harness), ["Song", "Hitsounds", "Easy", "Hard", "Normal"], "rated rows go by star rating, highest first");
    // The rows line up with the timeline: the Song row sits above the editor.
    let song = harness.get_by_label("Mapset overview: Song").rect();
    assert!(song.height() >= 27.0 && song.top() < 200.0, "{song:?}");
}

#[test]
fn mapset_overview_textures_upload_once_per_change() {
    let scratch = Scratch::new("overview-uploads");
    let mut harness = open_four_diffs(&scratch);
    assert_eq!(uploads(&harness), 5, "Song row + 4 difficulties at open");
    harness.run_steps(10);
    assert_eq!(uploads(&harness), 5, "no upload without a change");

    // An edit inside the song: only the open row re-bakes, after the debounce.
    let revision = open_row_revision(harness.state());
    add_hit(&mut harness, 0.0);
    harness.run_steps(2);
    assert_eq!(uploads(&harness), 5, "nothing inside the debounce");
    wait_debounce(&mut harness, |n| open_row_revision(n) != revision);
    assert_eq!(uploads(&harness), 6, "+1 after the edit and the debounce");

    // An edit past the song end moves the duration: every row re-bakes once.
    let duration = harness.state().app.duration_ms();
    let revision = open_row_revision(harness.state());
    add_hit(&mut harness, duration + 1000.0);
    assert!(harness.state().app.duration_ms() > duration);
    wait_debounce(&mut harness, |n| open_row_revision(n) != revision);
    assert_eq!(uploads(&harness), 11, "+5 after the duration changes");
    harness.run_steps(10);
    assert_eq!(uploads(&harness), 11);
}

#[test]
fn mapset_overview_draw_is_one_quad_per_row() {
    let scratch = Scratch::new("overview-quads");
    let mut harness = open_four_diffs(&scratch);
    harness.run_steps(1);
    let ids = crate::mapset_overview::state(&harness.ctx).lock().unwrap().textures.ids();
    assert_eq!(ids.len(), 5, "Song row + 4 difficulties");
    // Every mesh in the whole frame counts: `chrome.rs` keeps its icon textures per egui
    // Context, so no other texture in this frame can share a row texture's `Managed(n)` id.
    let mut counts: HashMap<egui::TextureId, usize> = HashMap::new();
    for clipped in &harness.output().shapes {
        if let egui::Shape::Mesh(mesh) = &clipped.shape
            && ids.contains(&mesh.texture_id)
        {
            *counts.entry(mesh.texture_id).or_default() += 1;
        }
    }
    for id in &ids {
        assert_eq!(counts.get(id), Some(&1), "one quad per row: {counts:?}");
    }
    assert_eq!(counts.values().sum::<usize>(), 5, "five quads in the panel: {counts:?}");
    assert!(ids.iter().all(|id| matches!(id, egui::TextureId::Managed(_))));
}

#[test]
fn mapset_overview_is_hidden_by_default_and_shows_from_view_menu() {
    let scratch = Scratch::new("overview-view-menu");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard);
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().show_mapset_overview, "hidden by default");
    assert!(harness.query_by_label("Mapset overview: Song").is_none(), "no panel by default");
    assert!(harness.query_by_label("Mapset overview: Hard").is_none());
    click_menu_item(&mut harness, "View", "Mapset overview");
    settle_overview(&mut harness);
    assert!(harness.state().app.preferences().show_mapset_overview, "the choice is a preference");
    assert!(harness.query_by_label("Mapset overview: Song").is_some(), "View › Mapset overview shows it");
    let in_menus = crate::menus_data::MENUS.iter().find(|(title, _)| *title == "View").unwrap().1.iter().any(|row| {
        matches!(row, crate::menus_data::Row::Item { id: "mapsetOverview", label: "Mapset overview", command: None })
    });
    assert!(in_menus, "the View row comes from the MENUS table");
    click_menu_item(&mut harness, "View", "Mapset overview");
    harness.run_steps(2);
    assert!(harness.query_by_label("Mapset overview: Song").is_none(), "View › Mapset overview hides it");
    assert!(harness.query_by_label("Mapset overview: Hard").is_none());
    assert!(!harness.state().app.preferences().show_mapset_overview, "the choice is a preference");
    click_menu_item(&mut harness, "View", "Mapset overview");
    harness.run_steps(2);
    assert!(harness.query_by_label("Mapset overview: Song").is_some(), "and shows it again");
    assert!(harness.state().app.preferences().show_mapset_overview);
}

#[test]
fn mapset_overview_choice_and_height_survive_a_restart() {
    let scratch = Scratch::new("overview-restart");
    let (_, hard) = four_diff_mapset(&scratch);
    let data = scratch.path("persistent");
    fs::create_dir_all(&data).unwrap();
    let open = |data: &std::path::Path| {
        let app = Application::headless_persistent(data.to_path_buf());
        let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
        let mut harness = Harness::builder()
            .with_size(DEFAULT_SIZE)
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .with_context_setup(|ctx| {
                theme::apply(ctx);
                ctx.options_mut(|o| o.quit_shortcuts.clear());
            })
            .build_ui_state(|ui, native: &mut Native| native.draw_ui(ui), state);
        open_copied_map(&mut harness, hard.clone());
        harness
    };
    let mut harness = open(&data);
    // Hidden by default: View › Mapset overview turns it on (and saves the choice).
    click_menu_item(&mut harness, "View", "Mapset overview");
    settle_overview(&mut harness);
    // Drag the panel's bottom edge (2 px inside it; the timeline's ruler takes the press below) 40 px down and let go: the height is written then.
    let song = harness.get_by_label("Mapset overview: Song").rect();
    let edge = egui::pos2(song.center().x, song.top() + 122.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(edge));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos: edge, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    for dy in [10.0, 20.0, 30.0, 40.0] {
        harness.input_mut().events.push(egui::Event::PointerMoved(edge + egui::vec2(0.0, dy)));
        harness.step();
    }
    assert_eq!(harness.state().app.preferences().mapset_overview_height, None, "nothing is written mid-drag");
    harness.input_mut().events.push(egui::Event::PointerButton { pos: edge + egui::vec2(0.0, 40.0), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(2);
    let height = harness.state().app.preferences().mapset_overview_height.expect("the height is written on release");
    assert!((height - 164.0).abs() <= 2.0, "dragged 124 -> about 164 px, got {height}");
    // The timeline's first lane header sits under the panel.
    let lanes_top = |h: &Harness<'_, Native>| h.state().view.header_rects.iter().map(|(_, r)| r.top()).fold(f32::INFINITY, f32::min);
    let dragged_top = lanes_top(&harness);
    click_menu_item(&mut harness, "View", "Mapset overview");
    harness.run_steps(2);
    drop(harness);

    // A restart: the panel stays hidden, then comes back at the dragged height.
    let mut harness = open(&data);
    assert!(harness.query_by_label("Mapset overview: Song").is_none(), "hidden survives a restart");
    click_menu_item(&mut harness, "View", "Mapset overview");
    settle_overview(&mut harness);
    assert!((lanes_top(&harness) - dragged_top).abs() <= 1.0, "the panel opens at the dragged height: lanes at {} vs {dragged_top}", lanes_top(&harness));
}

/// `(folder, .osu file name, stars)` in a minimal osu!.db (format 20211103, osu! mode stars only),
/// as in dawsu-application's mapset overview tests.
fn osu_db(maps: &[(&str, &str, f64)]) -> Vec<u8> {
    fn string(out: &mut Vec<u8>, s: &str) {
        out.push(0x0b);
        out.push(u8::try_from(s.len()).expect("short test string"));
        out.extend_from_slice(s.as_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(&20211103i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes()); // folder count
    out.push(1); // account unlocked
    out.extend_from_slice(&0i64.to_le_bytes()); // unlock date
    string(&mut out, "player");
    out.extend_from_slice(&i32::try_from(maps.len()).unwrap().to_le_bytes());
    for (i, (folder, file, stars)) in maps.iter().enumerate() {
        for s in ["Artist", "Artist", "Song", "Song", "m", "diff", "audio.mp3", "md5", file] {
            string(&mut out, s);
        }
        out.push(0); // ranked status
        out.extend_from_slice(&[0u8; 6]); // circle, slider, spinner counts
        out.extend_from_slice(&0i64.to_le_bytes()); // last modified
        out.extend_from_slice(&[0u8; 16]); // AR, CS, HP, OD (f32)
        out.extend_from_slice(&1.4f64.to_le_bytes()); // slider velocity
        out.extend_from_slice(&1i32.to_le_bytes()); // osu! mode: one (mods, stars) pair
        out.push(0x08);
        out.extend_from_slice(&0i32.to_le_bytes());
        out.push(0x0d);
        out.extend_from_slice(&stars.to_le_bytes());
        out.extend_from_slice(&[0u8; 12]); // taiko, catch, mania: no stars
        out.extend_from_slice(&[0u8; 12]); // drain, total, preview
        out.extend_from_slice(&1i32.to_le_bytes()); // one timing point, zeroed
        out.extend_from_slice(&[0u8; 17]);
        out.extend_from_slice(&(100 + i32::try_from(i).unwrap()).to_le_bytes()); // beatmap id
        out.extend_from_slice(&1i32.to_le_bytes()); // set id
        out.extend_from_slice(&0i32.to_le_bytes()); // thread id
        out.extend_from_slice(&[9u8; 4]); // grades
        out.extend_from_slice(&[0u8; 6]); // local offset, stack leniency
        out.push(0); // mode
        string(&mut out, "source");
        string(&mut out, "tags");
        out.extend_from_slice(&0i16.to_le_bytes()); // online offset
        out.push(0x00); // title font
        out.push(1); // unplayed
        out.extend_from_slice(&0i64.to_le_bytes()); // last played
        out.push(0); // osz2
        string(&mut out, folder);
        out.extend_from_slice(&[0u8; 18]);
    }
    out
}

#[test]
fn mapset_overview_orders_rows_by_osu_db_stars_after_the_start_screen() {
    // Plan minor fix 11: a scratch Songs/ folder holding the mapset, with a copied osu!.db beside it.
    let scratch = Scratch::new("overview-real-stars");
    let (mapset, _) = four_diff_mapset(&scratch);
    let songs = scratch.path("Songs");
    fs::create_dir_all(&songs).unwrap();
    let set = songs.join("Set");
    fs::rename(&mapset, &set).unwrap();
    let file = |v: &str| format!("dawsu! - Journey (Tests) [{v}].osu");
    let (easy, hard, normal) = (file("Easy"), file("Hard"), file("Normal"));
    fs::write(scratch.path("osu!.db"), osu_db(&[("Set", &easy, 4.8), ("Set", &normal, 2.3), ("Set", &hard, 3.4)])).unwrap();

    let mut harness = build_harness(&scratch);
    show_overview(&mut harness);
    harness.state_mut().app.update_preferences(|p| p.songs_folder = songs.clone());
    // The Start screen's Songs list fills the one Songs index cache.
    step_until(&mut harness, Duration::from_secs(10), |n| n.start.songs_cache().is_some());
    open_copied_map(&mut harness, set.join(&hard));
    // The summary job ends after its star lookup.
    settle_overview(&mut harness);
    assert_eq!(row_labels(&harness), ["Song", "Hitsounds", "Easy", "Hard", "Normal"], "rows go by the osu!.db star rating, highest first");
    let stars = |v: &str| {
        let ov = harness.state().app.mapset_overview();
        ov.stars.get(&ov.rows.iter().find(|r| r.version == v).unwrap().path).copied().flatten()
    };
    assert_eq!((stars("Easy"), stars("Hard"), stars("Normal"), stars("Hitsounds")), (Some(4.8), Some(3.4), Some(2.3), None));
}

#[test]
fn mapset_overview_says_when_it_needs_more_room() {
    let scratch = Scratch::new("overview-no-room");
    let (_, hard) = four_diff_mapset(&scratch);
    // The mixer's floor plus a short window: not even the Song row fits.
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1024.0, 600.0));
    show_overview(&mut harness);
    open_copied_map(&mut harness, hard);
    harness.state_mut().mixer.open = true;
    harness.run_steps(4);
    assert!(harness.state().app.preferences().show_mapset_overview, "View › Mapset overview stays ticked");
    assert!(harness.query_by_label("Mapset overview: Song").is_none(), "no room for the panel");
    let note = harness.get_by_label(crate::mapset_overview::NO_ROOM).rect();
    // The note sits below the Base strip, never over its buttons.
    for button in ["Base Studio…", "Capture"] {
        let rect = harness.get_by_label(button).rect();
        assert!(!note.intersects(rect), "the note {note:?} covers {button} {rect:?}");
    }
    // Hidden by choice: no note.
    harness.state_mut().app.update_preferences(|p| p.show_mapset_overview = false);
    harness.run_steps(3);
    assert!(harness.query_by_label(crate::mapset_overview::NO_ROOM).is_none());
}


#[test]
fn mapset_overview_hidden_in_keysounds_mode() {
    let scratch = Scratch::new("overview-keysounds");
    let mut harness = open_four_diffs(&scratch);
    assert!(harness.query_by_label("Mapset overview: Song").is_some());
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert!(harness.query_by_label("Mapset overview: Song").is_none(), "hidden in Keysounds mode");
    assert!(!harness.state().app.mapset_overview_in_flight());
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    assert!(harness.query_by_label("Mapset overview: Song").is_some());
}

#[test]
fn mapset_overview_leaves_room_for_lanes_at_1024x640() {
    // PL-FINDING-18: the app has no minimum window size; with the overview shown the timeline
    // must still paint lane rows in a cramped window.
    let scratch = Scratch::new("overview-cramped");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1024.0, 640.0));
    show_overview(&mut harness);
    open_copied_map(&mut harness, hard);
    settle_overview(&mut harness);
    assert!(harness.query_by_label("Mapset overview: Song").is_some(), "the overview is shown");
    assert!(!harness.state().view.header_rects.is_empty(), "the timeline paints lane rows under the overview at 1024x640");
}
