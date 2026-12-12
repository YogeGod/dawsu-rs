//! Screenshots of the helper for the "dawsu! UI changes" page (not a check). Run on purpose:
//! `DAWSU_HELPER_SHOTS=<folder> cargo nextest run -p dawsu-native --features test-helper
//! --run-ignored only -E "test(helper_shots)"`. Uses a scratch data folder, never the real one.

use super::DEFAULT_SIZE;
use super::test_helper::{build_helper_harness, open_panel, with_helper};
use crate::mockups::harness::render_png;
use dawsu_test_support::Scratch;
use std::path::PathBuf;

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
