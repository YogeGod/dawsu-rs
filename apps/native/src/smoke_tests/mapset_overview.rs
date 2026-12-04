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

fn open_four_diffs(scratch: &Scratch) -> Harness<'static, Native> {
    let (_, hard) = four_diff_mapset(scratch);
    let mut harness = build_harness(scratch);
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
    assert!(ids.iter().all(|id| matches!(id, egui::TextureId::Managed(_))));
}

#[test]
fn mapset_overview_is_shown_by_default_and_hides_from_view_menu() {
    let scratch = Scratch::new("overview-view-menu");
    let mut harness = open_four_diffs(&scratch);
    assert!(harness.query_by_label("Mapset overview: Song").is_some(), "shown by default");
    click_menu_item(&mut harness, "View", "Mapset overview");
    harness.run_steps(2);
    assert!(harness.query_by_label("Mapset overview: Song").is_none(), "View › Mapset overview hides it");
    assert!(harness.query_by_label("Mapset overview: Hard").is_none());
    click_menu_item(&mut harness, "View", "Mapset overview");
    harness.run_steps(2);
    assert!(harness.query_by_label("Mapset overview: Song").is_some(), "and shows it again");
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
    open_copied_map(&mut harness, hard);
    settle_overview(&mut harness);
    assert!(harness.query_by_label("Mapset overview: Song").is_some(), "the overview is shown");
    assert!(!harness.state().view.header_rects.is_empty(), "the timeline paints lane rows under the overview at 1024x640");
}
