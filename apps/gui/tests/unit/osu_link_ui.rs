use crate::smoke_tests::build_harness;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;

/// R-UX-START H1: a failed Open from osu! shows a toast, also over the start screen, where
/// no status bar is drawn.
#[test]
fn a_failed_open_from_osu_shows_a_toast_on_the_start_screen() {
    let scratch = Scratch::new("native-osu-link-error-toast");
    let mut harness = build_harness(&scratch);
    harness.run();
    assert!(harness.state().app.document().is_none(), "the start screen shows");
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(super::OsuLinkDone::Open(Err("osu! is not running".into()))).unwrap();
    harness.state_mut().osu_link_rx = Some(rx);
    harness.step();
    harness.step();
    assert!(harness.state().osu_link_rx.is_none(), "the answer was read");
    assert!(harness.query_by_label_contains("osu! is not running").is_some(), "the error shows as a toast");
    assert!(!harness.state().app.status().contains("osu! is not running"), "not on the status line");
}

/// The start screen's card asks the shared worker (never a search in the frame).
#[test]
fn the_start_card_asks_the_shared_worker() {
    let scratch = Scratch::new("native-osu-link-start-card");
    let mut harness = build_harness(&scratch);
    harness.run();
    harness.get_by_label("Open from osu!").click();
    harness.step();
    assert!(harness.state().osu_link_rx.is_none(), "the card's frame only asks");
    harness.step();
    assert!(harness.state().osu_link_rx.is_some(), "the next frame starts the worker");
}

/// R-UX-START review: a click on the card while a search runs starts no second search later.
#[test]
fn a_click_during_a_search_is_dropped() {
    let scratch = Scratch::new("native-osu-link-double-click");
    let mut harness = build_harness(&scratch);
    harness.run();
    // A search is running: its answer has not come back yet.
    let (tx, rx) = std::sync::mpsc::channel::<super::OsuLinkDone>();
    harness.state_mut().osu_link_rx = Some(rx);
    harness.get_by_label("Open from osu!").click();
    harness.step();
    harness.step();
    assert!(!harness.state_mut().start.take_open_from_osu(), "the second click is not kept for later");
    drop(tx);
}
