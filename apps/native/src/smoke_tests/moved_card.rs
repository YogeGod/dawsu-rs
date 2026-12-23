//! The question whether a difficulty was renamed: its words and buttons, and the messages after it.

use super::project_file::{WAIT, shoot};
use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, settle_jobs, step_until};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui::{Key, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::PathBuf;

const TITLE: &str = "Was this difficulty renamed?";
const YES: &str = "Yes, it was [Hard]";
const NEW: &str = "No, start new";

/// The synthetic map, in which osu! renamed [Hard] to [Insane] and moved one of its few circles. The
/// first path is [Hitsounds], which was opened before, too: it is no renamed one.
fn renamed(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let (source, hard) = copy_synthetic_multi_diff(scratch);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, source.clone());
    harness.state_mut().app.save_session().unwrap();
    open_copied_map(&mut harness, hard.clone());
    let app = &mut harness.state_mut().app;
    app.set_song_offset(-77.0);
    app.save_session().unwrap();
    drop(harness);
    let insane = hard.with_file_name("dawsu! - Journey (Tests) [Insane].osu");
    let text = fs::read_to_string(&hard).unwrap();
    fs::write(&insane, text.replace("256,192,1500", "300,192,1500")).unwrap();
    fs::remove_file(&hard).unwrap();
    (source, insane)
}

fn ask(harness: &mut Harness<'_, Native>, map: PathBuf) {
    harness.state_mut().app.request_open(map);
    step_until(harness, WAIT, |n| n.app.moved_question().is_some() && !n.app.is_busy());
    harness.run_steps(2);
    assert!(says(harness, TITLE));
}

fn says(harness: &Harness<'_, Native>, text: &str) -> bool {
    harness.query_all_by_label_contains(text).next().is_some()
}

fn click(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    harness.run_steps(2);
    settle_jobs(harness, label);
    assert!(harness.state().app.moved_question().is_none() && !says(harness, TITLE));
}

#[test]
fn yes_opens_the_difficulty_with_its_earlier_work() {
    let scratch = Scratch::new("kittest-moved-yes");
    let (_, insane) = renamed(&scratch);
    let mut harness = build_harness(&scratch);
    ask(&mut harness, insane);
    assert!(says(&harness, "dawsu! still has lanes and hits of a difficulty that is not in this folder any more. Is [Insane] the same one?"));
    shoot(&mut harness, "moved-renamed");
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(says(&harness, TITLE), "Enter does not answer");
    click(&mut harness, YES);
    assert_eq!(harness.state().app.song_offset(), -77.0);
    assert!(says(&harness, "Found this difficulty's earlier work"));
    assert!(says(&harness, "It was called [Hard] before. Your lanes, hits and keysounds are here again."));
}

#[test]
fn start_new_opens_it_without_the_earlier_work() {
    let scratch = Scratch::new("kittest-moved-new");
    let (_, insane) = renamed(&scratch);
    let mut harness = build_harness(&scratch);
    ask(&mut harness, insane);
    click(&mut harness, NEW);
    let app = &harness.state().app;
    assert!(app.document().unwrap().path.ends_with("dawsu! - Journey (Tests) [Insane].osu") && app.song_offset() != -77.0);
    assert!(!says(&harness, "earlier work"));
}

#[test]
fn cancel_and_escape_keep_the_open_difficulty() {
    let scratch = Scratch::new("kittest-moved-cancel");
    let (source, insane) = renamed(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    ask(&mut harness, insane.clone());
    click(&mut harness, "Cancel");
    ask(&mut harness, insane);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    let app = &harness.state().app;
    assert!(app.moved_question().is_none() && !says(&harness, TITLE));
    assert!(app.document().unwrap().path.ends_with("dawsu! - Journey (Tests) [Hitsounds].osu"));
}
