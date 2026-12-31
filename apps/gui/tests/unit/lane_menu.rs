use super::*;
use crate::timeline::Row;

fn row(i: usize, key: &str, group: Option<&'static str>, layer: bool) -> Row {
    Row {
        scene_row: i,
        key: key.into(),
        members: vec![i],
        keys: vec![key.into()],
        colour_key: key.into(),
        member_colour_keys: vec![key.into()],
        colour: None,
        name: key.into(),
        caption: None,
        set: String::new(),
        icon: crate::lanes::LaneIcon::File,
        group,
        muted: false,
        solo: false,
        family: None,
        family_head: false,
        layer,
        can_add_layer: true,
        remove: Some(true),
        can_replace: true,
        default_name: key.into(),
        hit_count: 0,
        source_key: key.into(),
        vst: None,
        hits_ms: Vec::new(),
        volumes: Vec::new(),
        gains: Vec::new(),
        on_object: Vec::new(),
        selected: Vec::new(),
        hit_colors: Vec::new(),
        piece: None,
    }
}

/// Soft folder: a, a2 (layer of a), b; Drum folder: c.
fn sample() -> Lanes {
    let rows = vec![row(0, "a", Some("soft"), false), row(1, "a2", Some("soft"), true), row(2, "b", Some("soft"), false), row(3, "c", Some("drum"), false)];
    let header = vec![
        HeaderRow::Folder { group: "soft".into(), count: 3 },
        HeaderRow::Lane(0),
        HeaderRow::Lane(1),
        HeaderRow::Lane(2),
        HeaderRow::Folder { group: "drum".into(), count: 1 },
        HeaderRow::Lane(3),
    ];
    Lanes { rows, header, ..Default::default() }
}

fn enabled(lanes: &Lanes, row: usize, ctx: Ctx) -> Vec<Item> {
    items(lanes, row, &ctx).into_iter().filter(|(_, on)| *on).map(|(i, _)| i).collect()
}

#[test]
fn the_menu_has_tauri_s_ten_items_in_order() {
    let labels: Vec<&str> = items(&sample(), 0, &Ctx { lane_count: 4, ..Default::default() }).iter().map(|(i, _)| i.label()).collect();
    assert_eq!(
        labels,
        [
            "Rename…",
            "Move up",
            "Move down",
            "Edit sample…",
            "Replace sample…",
            "Lane color…",
            "Add numbered layer",
            "Clone as next numbered variant",
            "Alternate selected hits with next lane",
            "Add lane…",
            "Delete lane…"
        ]
    );
}

#[test]
fn the_kit_piece_items_show_only_in_the_drums_view() {
    let lanes = sample();
    let shown = |drum_view, picked_drums| items(&lanes, 0, &Ctx { drum_view, picked_drums, ..Default::default() });
    assert!(shown(false, 3).iter().all(|(item, _)| !matches!(item, Item::OneLane | Item::MainSound | Item::TakeOut)));
    assert!(shown(true, 2).contains(&(Item::OneLane, true)) && shown(true, 1).contains(&(Item::OneLane, false)));
    assert!(shown(true, 2).contains(&(Item::TakeOut, false)), "an ordinary drum is in no group");
}

#[test]
fn a_main_lane_moves_past_the_next_family_and_never_across_a_folder() {
    let lanes = sample();
    assert_eq!(adjacent_for_move(&lanes, 0, -1, false), None, "first in its folder");
    assert_eq!(adjacent_for_move(&lanes, 0, 1, false), Some(2), "past its own layer to b");
    assert_eq!(adjacent_for_move(&lanes, 2, 1, false), None, "the next row is the drum folder");
    assert_eq!(adjacent_for_move(&lanes, 1, -1, false), None, "a layer keeps its place");
    assert_eq!(adjacent_for_move(&lanes, 2, -1, true), None, "not in the Drums view");
}

#[test]
fn the_rules_follow_the_lane_the_selection_and_busy() {
    let lanes = sample();
    let ctx = Ctx { lane_count: 4, ..Default::default() };
    let on = enabled(&lanes, 0, ctx);
    assert!(on.contains(&Item::MoveDown) && !on.contains(&Item::MoveUp));
    assert!(!on.contains(&Item::Alternate), "needs two selected hits");
    assert!(enabled(&lanes, 0, Ctx { selection: 2, ..ctx }).contains(&Item::Alternate));
    assert!(!enabled(&lanes, 3, Ctx { selection: 2, ..ctx }).contains(&Item::Alternate), "no lane after the last");
    assert!(!enabled(&lanes, 0, Ctx { drum_view: true, ..ctx }).contains(&Item::Rename));
    assert!(enabled(&lanes, 0, Ctx { drum_view: true, ..ctx }).contains(&Item::ReplaceSample));
    assert!(!enabled(&lanes, 0, Ctx { drum_view: true, ..ctx }).contains(&Item::Clone), "Drums view adds no lanes");
    assert!(enabled(&lanes, 0, Ctx { busy: true, ..ctx }).is_empty());
    let mut locked = sample();
    locked.rows[0].remove = Some(false);
    locked.rows[0].can_replace = false;
    let on = enabled(&locked, 0, ctx);
    assert!(!on.contains(&Item::Delete) && !on.contains(&Item::ReplaceSample) && !on.contains(&Item::Clone));
    assert!(on.contains(&Item::AddLane));
}

#[test]
fn a_move_rewrites_the_whole_saved_order_and_keeps_hidden_keys() {
    let saved = ["a", "b", "c"].map(String::from);
    let old = ["x", "a", "b", "c"].map(String::from);
    assert_eq!(move_group_order(&saved, &old, &["a".into()], "b", 1).unwrap(), ["b", "a", "c", "x"]);
    assert_eq!(move_group_order(&saved, &old, &["c".into()], "b", -1).unwrap(), ["a", "c", "b", "x"]);
    assert_eq!(move_group_order(&saved, &[], &["a".into()], "zz", 1), None);
}

#[test]
fn a_rename_is_trimmed_capped_and_cleared_back_to_the_sample_name() {
    assert_eq!(lane_name("  Kick  ", "soft-hitclap"), Some("Kick".into()));
    assert_eq!(lane_name("   ", "soft-hitclap"), None);
    assert_eq!(lane_name("soft-hitclap", "soft-hitclap"), None);
    assert_eq!(lane_name("a\u{7}b", "x"), Some("ab".into()));
    assert_eq!(lane_name(&"é".repeat(130), "x").unwrap().chars().count(), 120);
}

#[test]
fn adjacent_for_move_allows_loose_files_and_blocks_crossing_from_folder() {
    let rows = vec![row(0, "c", Some("drum"), false), row(1, "kick.wav", None, false), row(2, "snare.wav", None, false)];
    let header = vec![HeaderRow::Folder { group: "drum".into(), count: 1 }, HeaderRow::Lane(0), HeaderRow::Lane(1), HeaderRow::Lane(2)];
    let lanes = Lanes { rows, header, ..Default::default() };
    assert_eq!(adjacent_for_move(&lanes, 1, -1, false), None, "cannot cross from loose files into drum folder");
    assert_eq!(adjacent_for_move(&lanes, 1, 1, false), Some(2));
    assert_eq!(adjacent_for_move(&lanes, 2, -1, false), Some(1));
    assert_eq!(adjacent_for_move(&lanes, 2, 1, false), None);
}

#[test]
fn open_menu_closes_and_consumes_escape() {
    use eframe::egui;
    let lanes = sample();
    let map = std::path::PathBuf::from("test.osu");
    let rules = Ctx { lane_count: 4, ..Default::default() };
    let mut menu = LaneMenu { open: Some((Target { map: map.clone(), source_key: "a".into() }, egui::pos2(20.0, 20.0))), ..Default::default() };
    let ctx = egui::Context::default();
    let frame =
        |events| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
    ctx.run_pass(frame(Vec::new()), |ctx| {
        assert!(menu.show(ctx, &lanes, &rules, Some(&map)).is_none());
    })
    .textures_delta
    .clear();
    assert!(menu.open.is_some());
    let esc = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    let mut escape_remaining = true;
    ctx.run_pass(frame(vec![esc]), |ctx| {
        assert!(menu.show(ctx, &lanes, &rules, Some(&map)).is_none());
        escape_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    })
    .textures_delta
    .clear();
    assert!(menu.open.is_none());
    assert!(!escape_remaining, "Escape must be consumed by the closing menu");
}

#[test]
fn rename_dialog_enter_submits_and_escape_cancels_and_map_change_closes() {
    use eframe::egui;
    let scratch = dawsu_test_support::Scratch::new("native-lane-rename");
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
    let mut app = dawsu_application::Application::with_data_root(scratch.path("data"));
    app.request_open(map.clone());
    while app.is_busy() {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let doc_path = app.document().unwrap().path.clone();
    let target = Target { map: doc_path, source_key: "normal-hitnormal".into() };
    let mut menu = LaneMenu { rename: Some((target.clone(), "Skin|normal-hitnormal".into(), "normal-hitnormal".into(), "Kick".into())), ..Default::default() };
    let ctx = egui::Context::default();
    let frame =
        |events| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
    ctx.run_pass(frame(Vec::new()), |ctx| {
        assert_eq!(menu.dialogs(ctx, &mut app), (None, None));
    })
    .textures_delta
    .clear();
    assert!(menu.rename.is_some());
    let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    let mut out = (None, None);
    ctx.run_pass(frame(vec![enter]), |ctx| {
        out = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    assert_eq!(out.0, Some((target.clone(), "Skin|normal-hitnormal".into(), Some("Kick".into()))));
    assert!(menu.rename.is_none());

    menu.rename = Some((target.clone(), "Skin|normal-hitnormal".into(), "normal-hitnormal".into(), "Snare".into()));
    ctx.run_pass(frame(Vec::new()), |ctx| {
        let _ = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    let esc = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    let mut esc_remaining = true;
    ctx.run_pass(frame(vec![esc.clone()]), |ctx| {
        out = menu.dialogs(ctx, &mut app);
        esc_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    })
    .textures_delta
    .clear();
    assert_eq!(out, (None, None));
    assert!(menu.rename.is_none());
    assert!(!esc_remaining, "Escape must be consumed by the Rename modal");

    // Lane colour modal keeps itself open when Escape dismisses an inner popup (e.g. custom colour picker).
    menu.colour = Some((target.map.clone(), vec!["Skin|normal-hitnormal".into()], "Normal".into()));
    let popup_id = egui::Id::unique("test-colour-picker-popup");
    ctx.run_pass(frame(Vec::new()), |ctx| {
        egui::Popup::open_id(ctx, popup_id);
        let _ = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    assert!(egui::Popup::is_id_open(&ctx, popup_id));
    ctx.run_pass(frame(vec![esc.clone()]), |ctx| {
        let _ = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    assert!(menu.colour.is_some(), "Escape with colour picker popup open must not close Lane colour modal");
    egui::Popup::close_id(&ctx, popup_id);

    // Lane colour and Delete modals also render in chrome::modal_frame and consume Escape.
    ctx.run_pass(frame(Vec::new()), |ctx| {
        let _ = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    assert!(menu.colour.is_some());
    let mut colour_esc_remaining = true;
    ctx.run_pass(frame(vec![esc.clone()]), |ctx| {
        let _ = menu.dialogs(ctx, &mut app);
        colour_esc_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    })
    .textures_delta
    .clear();
    assert!(menu.colour.is_none());
    assert!(!colour_esc_remaining, "Escape must be consumed by the Lane colour modal");

    menu.delete = Some((target.clone(), "Normal".into(), 2));
    ctx.run_pass(frame(Vec::new()), |ctx| {
        let _ = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    assert!(menu.delete.is_some());
    let mut delete_esc_remaining = true;
    ctx.run_pass(frame(vec![esc]), |ctx| {
        out = menu.dialogs(ctx, &mut app);
        delete_esc_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    })
    .textures_delta
    .clear();
    assert_eq!(out, (None, None));
    assert!(menu.delete.is_none());
    assert!(!delete_esc_remaining, "Escape must be consumed by the Delete modal");

    let other_map = scratch.path("Other.osu");
    menu.rename = Some((Target { map: other_map.clone(), source_key: "a".into() }, "k".into(), "d".into(), "x".into()));
    menu.colour = Some((other_map.clone(), vec!["k".into()], "d".into()));
    menu.delete = Some((Target { map: other_map, source_key: "a".into() }, "d".into(), 1));
    ctx.run_pass(frame(Vec::new()), |ctx| {
        let _ = menu.dialogs(ctx, &mut app);
    })
    .textures_delta
    .clear();
    assert!(!menu.modal(), "all lane modals must close on map switch");
}

#[test]
fn move_group_order_reorders_contiguous_and_non_contiguous_blocks() {
    let s = |list: &[&str]| list.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let saved = s(&["a", "b", "c", "d"]);
    let old = s(&["a", "b", "c", "d", "hidden"]);

    // Contiguous block [a, b] moved after d.
    assert_eq!(move_group_order(&saved, &old, &s(&["a", "b"]), "d", 1), Some(s(&["c", "d", "a", "b", "hidden"])));
    // Contiguous block [c, d] moved before a.
    assert_eq!(move_group_order(&saved, &old, &s(&["c", "d"]), "a", -1), Some(s(&["c", "d", "a", "b", "hidden"])));
    // Non-contiguous block [a, c] moved before d collapses in saved relative order.
    assert_eq!(move_group_order(&saved, &old, &s(&["c", "a"]), "d", -1), Some(s(&["b", "a", "c", "d", "hidden"])));
    // Non-contiguous block [a, c] moved before b.
    assert_eq!(move_group_order(&saved, &old, &s(&["a", "c"]), "b", -1), Some(s(&["a", "c", "b", "d", "hidden"])));
    // Target inside moving set or empty moving set is rejected.
    assert_eq!(move_group_order(&saved, &old, &s(&["a", "b"]), "a", 1), None);
    assert_eq!(move_group_order(&saved, &old, &[], "d", 1), None);
}
