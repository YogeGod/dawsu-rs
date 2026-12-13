//! Screenshots of the helper for the "dawsu! UI changes" page (not a check). Run on purpose:
//! `DAWSU_HELPER_SHOTS=<folder> cargo nextest run -p dawsu-native --features test-helper
//! --run-ignored only -E "test(helper_shots)"`. Uses a scratch data folder, never the real one.

use super::DEFAULT_SIZE;
use super::test_helper::{build_helper_harness, build_helper_harness_with, open_panel, with_helper};
use crate::debug_drawer::test_helper::{Sender, TEXT_LABEL};
use crate::mockups::harness::render_png;
use dawsu_application::HelperPreferences;
use dawsu_test_helper::send::token_store::MemoryStore;
use dawsu_test_helper::send::{Config, DryRun};
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use std::sync::Arc;

fn shots_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var("DAWSU_HELPER_SHOTS").expect("set DAWSU_HELPER_SHOTS to the folder for the pictures"));
    std::fs::create_dir_all(&dir).expect("make the shots folder");
    dir
}

#[test]
#[ignore = "screenshots, run on purpose"]
fn helper_shots() {
    let dir = shots_dir();
    let scratch = Scratch::new("helper-shots");
    let (mut h, _) = build_helper_harness(&scratch, DEFAULT_SIZE);
    h.state_mut().start.home = true;
    h.run_steps(30);
    render_png(&mut h, &dir.join("1-start.png"));
    if with_helper(&h, |p| p.panel.open) {
        render_png(&mut h, &dir.join("2-panel.png"));
        return;
    }
    open_panel(&mut h);
    h.run_steps(10);
    render_png(&mut h, &dir.join("2-panel.png"));
}

/// The public beta helper: the first-start question, the first intro card, the report form as
/// built today (sending not set up), and the form with both send routes (a dry run).
#[test]
#[ignore = "screenshots, run on purpose"]
fn helper_beta_shots() {
    let dir = shots_dir();
    let scratch = Scratch::new("helper-beta-shots");
    let first = HelperPreferences { asked: false, enabled: false, developer: false, intro_seen: false };
    let (mut h, _) = build_helper_harness_with(&scratch, DEFAULT_SIZE, 1.0, first);
    h.state_mut().start.home = true;
    h.run_steps(30);
    render_png(&mut h, &dir.join("3-welcome.png"));

    let scratch = Scratch::new("helper-beta-shots-on");
    let tester = HelperPreferences { asked: true, enabled: true, developer: false, intro_seen: false };
    let (mut h, _) = build_helper_harness_with(&scratch, DEFAULT_SIZE, 1.0, tester);
    h.state_mut().start.home = true;
    h.run_steps(10);
    open_panel(&mut h);
    with_helper(&h, |p| p.panel.bubble = None);
    h.run_steps(10);
    render_png(&mut h, &dir.join("4-intro.png"));

    let scratch = Scratch::new("helper-beta-shots-form");
    let (mut h, _) = build_helper_harness_with(&scratch, DEFAULT_SIZE, 1.0, HelperPreferences { intro_seen: true, ..tester });
    h.state_mut().start.home = true;
    h.run_steps(10);
    open_panel(&mut h);
    with_helper(&h, |p| p.panel.bubble = None);
    h.run_steps(5);
    h.get_by_label(TEXT_LABEL).click();
    h.run_steps(2);
    h.get_by_label(TEXT_LABEL).type_text("The waveform goes blank after I undo a volume change.");
    h.run_steps(10);
    render_png(&mut h, &dir.join("5-report-form.png"));

    with_helper(&h, |p| p.panel.report.sender = Sender::with(Config::dry_run(), Arc::new(DryRun::new(None)), Arc::new(MemoryStore::default()), true));
    h.run_steps(10);
    render_png(&mut h, &dir.join("6-report-send.png"));
}
