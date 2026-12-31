use super::*;

#[test]
fn the_record_button_says_what_it_did() {
    use dawsu_application::MidiRecordStatus;
    let status = |armed: bool, port: Option<&str>, committed: usize| MidiRecordStatus {
        armed,
        port_name: port.map(String::from),
        buffered_notes: 0,
        committed_notes: committed,
        keysounds: false,
    };
    assert_eq!(record_toast(&status(true, None, 0)).1, "Tap recording armed");
    assert_eq!(record_toast(&status(true, Some("Keys"), 0)), ("info", "MIDI recording armed", "Listening on Keys. Press Space to play and record.".into()));
    assert_eq!(record_toast(&status(false, Some("Keys"), 0)), ("info", "MIDI recording stopped", "No notes were recorded.".into()));
    assert_eq!(record_toast(&status(false, None, 1)).2, "Added 1 hit. Press Ctrl+Z to undo.");
    assert_eq!(record_toast(&status(false, None, 3)), ("success", "MIDI recorded", "Added 3 hits. Press Ctrl+Z to undo.".into()));
    let in_keysounds = |committed| record_toast(&MidiRecordStatus { keysounds: true, ..status(false, Some("Keys"), committed) }).2;
    assert_eq!(in_keysounds(1), "Added 1 note. Press Ctrl+Z to undo.");
    assert_eq!(in_keysounds(12), "Added 12 notes. Press Ctrl+Z to undo.");
}

/// Recorded from the original: `clock` in ui/src/lib/transport.js, run with Node (2026-11-29).
#[test]
fn clock_matches_the_js() {
    for (ms, text) in CLOCK_CASES {
        assert_eq!(clock(ms), text, "{ms} ms");
    }
}

/// IDEA-8: a copied modding timestamp, combo list included, reads back to the same ms.
#[test]
fn parse_time_reads_a_modding_timestamp_back() {
    use dawsu_application::presentation::modding_timestamp;
    for (ms, combos) in [(42_123.0, &[1u32, 2][..]), (29_582.0, &[][..]), (61_005.0, &[3][..]), (3_599_999.0, &[1, 2, 3, 4][..])] {
        assert_eq!(parse_time(&modding_timestamp(ms, combos)), Some(ms), "{ms} {combos:?}");
    }
}

/// IDEA-8 fix round 1: the SELECTION cell is a button that copies the full stamp and says so.
#[test]
fn clicking_the_selection_cell_copies_the_stamp_and_shows_a_toast() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let stamp = "00:42:123 (1,2) -";
    let mut stack = crate::toasts::Stack::default();
    let mut harness = egui_kittest::Harness::builder().with_context_setup(crate::theme::apply).build_ui(|ui| {
        selection_cell(ui, stamp, Some((2, 42123.)), false);
        stack.ui(ui.ctx());
    });
    // Its name is the full stamp and what a click does (review R-S4 L2).
    let name = format!("Copy {stamp}");
    let cell = harness.get_by_label(&name);
    assert_eq!(cell.accesskit_node().role(), eframe::egui::accesskit::Role::Button);
    cell.click();
    harness.step();
    let copied = harness.output().platform_output.commands.iter().any(|c| matches!(c, eframe::egui::OutputCommand::CopyText(text) if text == stamp));
    assert!(copied, "the click copies the full stamp");
    harness.run_steps(2);
    assert!(harness.query_by_label(&format!("Copied {stamp}")).is_some(), "the click shows a toast");
    // A long stamp is cut in the readout, never in the button's name.
    let long = "00:42:123 (1,2,3,4,5,6,7,8,9,10,11,12) -";
    let harness = egui_kittest::Harness::builder().with_context_setup(crate::theme::apply).build_ui(|ui| selection_cell(ui, long, None, false));
    assert!(harness.query_by_label(&format!("Copy {long}")).is_some(), "the name holds the full stamp");
}

/// Recorded from the original: `parseTime` in ui/src/lib/transport.js, run with Node (2026-11-29).
#[test]
fn parse_time_matches_the_js() {
    for (text, ms) in PARSE_CASES {
        assert_eq!(parse_time(text), ms, "{text:?}");
    }
}

const CLOCK_CASES: [(f64, &str); 15] = [
    (0.0, "00:00.000"),
    (1.0, "00:00.001"),
    (999.0, "00:00.999"),
    (1000.0, "00:01.000"),
    (59999.0, "00:59.999"),
    (60000.0, "01:00.000"),
    (61234.5, "01:01.234"),
    (140120.0, "02:20.120"),
    (177274.9, "02:57.274"),
    (333000.0, "05:33.000"),
    (3599999.0, "59:59.999"),
    (3600000.0, "60:00.000"),
    (-5.0, "00:00.000"),
    (0.4, "00:00.000"),
    (0.6, "00:00.000"),
];
const PARSE_CASES: [(&str, Option<f64>); 20] = [
    ("01:54.385", Some(114385.0)),
    ("01:54:385 (1,2) -", Some(114385.0)),
    ("1:54", Some(114000.0)),
    ("114.5", Some(114500.0)),
    ("0", Some(0.0)),
    ("00:00.000", Some(0.0)),
    ("2:20.12", Some(140120.0)),
    ("2:20.1", Some(140100.0)),
    ("2:20:7", Some(140700.0)),
    ("1:60", None),
    ("1:59", Some(119000.0)),
    ("abc", None),
    ("", None),
    ("  02:21.067  ", Some(141067.0)),
    ("12", Some(12000.0)),
    ("1.0005", Some(1001.0)),
    ("10:5", Some(605000.0)),
    ("1:2:3:4", None),
    ("-1", None),
    ("05:24:324 -", Some(324324.0)),
];

/// R-UX-COPY-POLISH-2: Enter on a time that does not read keeps the field open with a hint
/// (it used to close silently); a time that reads still goes there and closes it.
#[test]
fn an_unreadable_typed_time_keeps_the_field_open_with_a_hint() {
    use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("kittest-transport-invalid-time");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 900.0));
    open_copied_map(&mut harness, source);
    harness.state_mut().transport.typing = Some("1:2:3:4".into());
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(4);
    assert_eq!(harness.state().transport.typing.as_deref(), Some("1:2:3:4"), "the field stays open with the typed text");
    assert!(harness.state().transport.invalid, "the field marks the time as unreadable");
    assert!(harness.query_by_label_contains("Type a time such as").is_some(), "the hint says what to type");

    harness.state_mut().transport.typing = Some("00:01.000".into());
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(4);
    assert!(harness.state().transport.typing.is_none(), "a time that reads closes the field");
    assert!(!harness.state().transport.invalid, "closing clears the mark");
    assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0, "it went to the typed time");
}
