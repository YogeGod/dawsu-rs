use super::*;

/// Tauri's hit-card test: the wait, and the card's two lines.
#[test]
fn the_card_waits_and_reads_as_tauri_s() {
    assert_eq!(tooltip_delay(10_000.0, None), 500.0);
    assert_eq!(tooltip_delay(10_000.0, Some(9_200.0)), 0.0);
    assert_eq!(tooltip_delay(10_000.0, Some(8_900.0)), 500.0);
    let card = Card::new("Clap", Some("Normal set"), 100.0, 60, "circle 1", true, egui::Pos2::ZERO);
    assert_eq!((card.title.as_str(), card.time.as_str(), card.detail.as_str()), ("Clap · Normal set", "00:00.100", "Volume 60% · on circle 1"));
    assert_eq!(Card::new("Kick", None, 0.0, 5, "no object", false, egui::Pos2::ZERO).detail, "Volume 5% · no object");
    let merged = Card::new("Whistle", Some("Soft set"), 1000.0, 80, "circle 1", true, egui::Pos2::ZERO)
        .with_merge_note(Some("Merged into Soft additions (Soft Whistle + Drum Clap)".into()));
    assert_eq!(merged.merge_note.as_deref(), Some("Merged into Soft additions (Soft Whistle + Drum Clap)"));
}

/// `hitObjectName`: circles by combo number, a slider's head, repeat and end, a spinner's end.
#[test]
fn a_hit_names_the_object_it_sits_on() {
    let points = [("circle", 100.0, 0), ("slider", 200.0, 1), ("slider", 300.0, 1), ("slider", 400.0, 1), ("spinner", 500.0, 2)];
    let combos = [3, 4, 0];
    let name = |t| object_name(t, true, &points, &combos);
    assert_eq!(name(100.0), "circle 3");
    assert_eq!(name(200.0), "slider 4");
    assert_eq!(name(300.0), "slider 4 repeat");
    assert_eq!(name(400.0), "slider 4 end");
    assert_eq!(name(500.0), "spinner");
    assert_eq!(name(900.0), "spinner end");
    assert_eq!(object_name(100.0, false, &points, &combos), "no object");
}
