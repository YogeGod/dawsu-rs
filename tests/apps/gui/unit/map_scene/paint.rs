use super::*;

#[test]
fn a_guessed_length_is_marked_and_both_round_the_same_way() {
    let text = |ms, guessed| Length { ms, guessed }.text();
    assert_eq!((text(138_900.0, false), text(140_100.0, true)), ("2:18".into(), "~2:20".into()));
    assert_eq!((text(138_900.0, true), text(0.0, true)), ("~2:18".into(), String::new()));
}

#[test]
fn length_in_minutes() {
    assert_eq!([0.0, 59_999.0, 222_400.0, -5.0].map(minutes), ["0:00", "0:59", "3:42", "0:00"]);
}

fn draw(rect: Rect, open: f32, main: bool) -> Places {
    let mut places = None;
    let lanes = ["Soft whistle".to_string(), "Drum clap 3".to_string()];
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let n = Names {
            name: "Collab Extra with a very long difficulty name that never ends",
            detail: "1204 moments · someone",
            stars: Some(5.42),
            tier: Tier::Expert,
            main,
            note: Some(("107 missing".into(), Color32::RED)),
            lanes: &lanes,
            open,
        };
        places = Some(names(ui.painter(), rect, &n, &theme::DARK));
    });
    out.textures_delta.clear();
    places.unwrap()
}

#[test]
fn the_right_side_moves_left_for_the_lane_names() {
    let rect = Rect::from_min_size(pos2(0.0, 100.0), vec2(340.0, 150.0));
    for main in [false, true] {
        let (folded, open) = (draw(rect, 0.0, main), draw(rect, 1.0, main));
        assert!(folded.listen.x > open.listen.x && open.listen.x < open.lanes_left);
        assert_eq!(folded.listen.y, rect.center().y);
        assert_eq!(open.listen.y, rect.top() + OPEN_NAME_Y);
        for places in [folded, open] {
            assert!(places.note.right() < places.listen.x - 8.0 && places.note.left() > rect.left() + 100.0);
        }
    }
}
