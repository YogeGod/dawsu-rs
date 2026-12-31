//! Public beta helper (plan `2026-12-12-public-beta-helper`, tasks 3-5): with the developer tools
//! off the panel shows the intro cards once, then "Report a bug" / "Share an idea". Nothing is
//! uploaded: the report is a zip file, copied text, or a prefilled GitHub issue the tester opens.

use super::test_helper::{build_helper_harness_with, open_panel, step_until_helper, with_helper};
use crate::Native;
use crate::debug_drawer::test_helper::{
    COPIED, COPY_LABEL, FakeFrames, IDEA_LABEL, INTRO_BACK, INTRO_CARDS, INTRO_DONE, INTRO_NEXT, INTRO_SKIP, ISSUE_LABEL, ISSUE_NOTE, MASCOT_LABEL, Open,
    PREVIEW_LABEL, REPORT_SAVE, REPORTS_FOLDER, SHOT_LABEL, SHOW_FILE_LABEL, TEXT_LABEL, TURN_OFF_LABEL, VERSION_LABEL,
};
use dawsu_application::HelperPreferences;
use dawsu_test_helper::report::ISSUES_URL;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::cell::RefCell;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 860.0);
const TESTER: HelperPreferences = HelperPreferences { asked: true, enabled: true, developer: false, intro_seen: true };

thread_local! {
    /// What the report form asked to open (URL or folder), in this test's thread.
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn fake_open(what: Open<'_>) -> Result<(), String> {
    let line = match what {
        Open::Url(url) => format!("url {url}"),
        Open::Folder(dir) => format!("folder {}", dir.display()),
    };
    OPENED.with(|o| o.borrow_mut().push(line));
    Ok(())
}

fn tester(scratch: &Scratch, prefs: HelperPreferences) -> (Harness<'static, Native>, PathBuf) {
    let (mut h, _) = build_helper_harness_with(scratch, SIZE, 1.0, prefs);
    h.step();
    let (fake, _) = FakeFrames::new(true);
    with_helper(&h, |p| {
        p.recorder.source = Box::new(fake);
        p.panel.report.open = fake_open;
    });
    open_panel(&mut h);
    quiet(&mut h);
    let reports = scratch.path("data").join(REPORTS_FOLDER);
    (h, reports)
}

/// Puts the mascot's speech bubble away: it sits over the panel's lower corner for a few seconds.
fn quiet(h: &mut Harness<'static, Native>) {
    with_helper(h, |p| p.panel.bubble = None);
    h.run_steps(2);
}

/// Clicks `label` and lets two frames pass. The pointer moves there one frame early: near the right
/// edge the last button's tooltip is pushed left over its neighbour and would take the click.
pub(super) fn click(h: &mut Harness<'static, Native>, label: &str) {
    // The form scrolls in a short window: bring the button into view first.
    h.get_by_label(label).scroll_to_me();
    h.run_steps(2);
    h.get_by_label(label).hover();
    h.run_steps(2);
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Types `text` in the form's text box.
pub(super) fn write(h: &mut Harness<'static, Native>, text: &str) {
    h.get_by_label(TEXT_LABEL).click();
    h.run_steps(2);
    h.get_by_label(TEXT_LABEL).type_text(text);
    h.run_steps(2);
}

fn zip_entry(path: &std::path::Path, name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut file = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    Some(bytes)
}

#[cfg(not(feature = "test-helper"))]
#[test]
fn saved_developer_preferences_cannot_enable_chat_or_sending() {
    let scratch = Scratch::new("helper-public-persisted");
    let mut app = dawsu_application::Application::headless_persistent(scratch.path("data"));
    app.update_preferences(|p| p.helper = HelperPreferences { developer: true, ..TESTER });
    app.save_preferences();
    drop(app);
    let (mut h, reports) = tester(&scratch, TESTER);
    assert!(h.state().app.preferences().helper.developer);
    write(&mut h, "Keep this local");
    h.run_steps(3);
    assert!(h.query_by_label("Sound").is_none());
    assert!(h.query_by_label("Message to Claude").is_none());
    assert!(!with_helper(&h, |p| p.panel.report.sender.any_route()));
    assert!(!scratch.path("data").join("test-helper").exists());
    assert!(!reports.exists());
    assert!(OPENED.with(|o| o.borrow().is_empty()));
}

#[test]
fn a_tester_sees_the_intro_once_and_no_developer_tools() {
    let scratch = Scratch::new("helper-public-intro");
    let (mut h, _) = tester(&scratch, HelperPreferences { intro_seen: false, ..TESTER });
    #[cfg(not(feature = "test-helper"))]
    assert!(h.query_by_label("Sound").is_none());
    for hidden in ["Message to Claude", "Point at it", "Record a bug", "Chat"] {
        assert!(h.query_by_label(hidden).is_none(), "{hidden} is a developer tool");
    }
    assert!(h.query_by_label(INTRO_CARDS[0].0).is_some(), "the first card shows");
    click(&mut h, INTRO_NEXT);
    assert!(h.query_by_label(INTRO_CARDS[1].0).is_some());
    click(&mut h, INTRO_BACK);
    assert!(h.query_by_label(INTRO_CARDS[0].0).is_some(), "Back goes to the card before");
    click(&mut h, INTRO_NEXT);
    click(&mut h, INTRO_NEXT);
    assert!(h.query_by_label(INTRO_SKIP).is_none(), "the last card has no Skip");
    click(&mut h, INTRO_DONE);
    assert!(h.state().app.preferences().helper.intro_seen, "the cards never come back");
    assert!(h.query_by_label(TEXT_LABEL).is_some(), "then the report form shows");
    assert!(h.query_by_label(IDEA_LABEL).is_some());
}

#[test]
fn skip_ends_the_intro_too() {
    let scratch = Scratch::new("helper-public-skip");
    let (mut h, _) = tester(&scratch, HelperPreferences { intro_seen: false, ..TESTER });
    click(&mut h, INTRO_SKIP);
    assert!(h.state().app.preferences().helper.intro_seen);
    assert!(h.query_by_label(TEXT_LABEL).is_some());
}

#[test]
fn save_report_writes_a_zip_with_the_picture_and_no_user_name() {
    let scratch = Scratch::new("helper-public-save");
    let (mut h, reports) = tester(&scratch, TESTER);
    let user = std::env::var("USERNAME").unwrap_or_default();
    let text = format!("Saving froze the app\nMy map is in C:\\Users\\{user}\\osu!\\Songs");
    assert!(h.get_by_label(REPORT_SAVE).accesskit_node().is_disabled(), "Save waits for some text");
    write(&mut h, &text);
    click(&mut h, REPORT_SAVE);
    step_until_helper(&mut h, Duration::from_secs(20), "the report saved", |p| p.panel.report.saved.is_some());
    let path = with_helper(&h, |p| p.panel.report.saved.clone()).unwrap();
    assert_eq!(path.parent(), Some(reports.as_path()), "zip files go to <data>\\reports");
    assert!(path.file_name().unwrap().to_string_lossy().ends_with("-bug.zip"));
    let md = String::from_utf8(zip_entry(&path, "report.md").expect("report.md")).unwrap();
    assert!(md.contains("Saving froze the app"));
    assert!(md.contains("- dawsu! version:"));
    assert!(md.contains("- System:"));
    if user.chars().count() >= 3 {
        assert!(!md.to_lowercase().contains(&user.to_lowercase()), "the user name is taken out: {md}");
        assert!(md.contains("C:\\Users\\<user>\\osu!"));
    }
    let png = zip_entry(&path, "screenshot.png").expect("the screenshot is in the zip");
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    quiet(&mut h);
    assert_eq!(with_helper(&h, |p| p.panel.report.text.clone()), text, "saving a zip keeps the text so Open GitHub issue stays ready");
    assert!(!h.get_by_label(ISSUE_LABEL).accesskit_node().is_disabled(), "Open GitHub issue stays enabled after Save report");
    click(&mut h, SHOW_FILE_LABEL);
    assert_eq!(OPENED.with(|o| o.borrow().clone()), vec![format!("folder {}", reports.display())]);
}

#[test]
fn an_unticked_item_stays_out_of_the_preview_and_the_zip() {
    let scratch = Scratch::new("helper-public-untick");
    let (mut h, _) = tester(&scratch, TESTER);
    write(&mut h, "Wish: a darker theme");
    for label in [IDEA_LABEL, VERSION_LABEL, SHOT_LABEL, PREVIEW_LABEL] {
        click(&mut h, label);
    }
    let preview = with_helper(&h, |p| p.panel.report.preview_text());
    assert!(preview.starts_with("### The idea\n\nWish: a darker theme"), "{preview}");
    assert!(!preview.contains("dawsu! version"), "an unticked version stays out");
    assert!(!preview.contains("screenshot.png"), "an unticked picture stays out");
    click(&mut h, REPORT_SAVE);
    step_until_helper(&mut h, Duration::from_secs(20), "the idea saved", |p| p.panel.report.saved.is_some());
    let path = with_helper(&h, |p| p.panel.report.saved.clone()).unwrap();
    assert!(path.file_name().unwrap().to_string_lossy().ends_with("-idea.zip"));
    assert_eq!(String::from_utf8(zip_entry(&path, "report.md").unwrap()).unwrap(), preview, "the zip holds what the preview showed");
    assert!(zip_entry(&path, "screenshot.png").is_none());
}

#[test]
fn copy_report_copies_the_text_and_open_issue_saves_then_opens_github() {
    let scratch = Scratch::new("helper-public-issue");
    let (mut h, reports) = tester(&scratch, TESTER);
    write(&mut h, "The play button does nothing");
    let expected = with_helper(&h, |p| p.panel.report.preview_text());
    h.get_by_label(COPY_LABEL).hover();
    h.run_steps(2);
    h.get_by_label(COPY_LABEL).click();
    h.step();
    let copied = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if *t == expected));
    assert!(copied, "Copy report copies the preview's text");
    h.run_steps(2);
    assert!(h.query_by_label(COPIED).is_some());
    click(&mut h, ISSUE_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the issue's zip saved", |p| p.panel.report.saved.is_some());
    h.run_steps(2);
    let opened = OPENED.with(|o| o.borrow().clone());
    assert!(opened[0].starts_with(&format!("url {ISSUES_URL}?labels=bug&title=%5Bbug%5D%20The%20play%20button")), "{opened:?}");
    assert_eq!(opened[1], format!("folder {}", reports.display()), "the folder opens so the zip can be dragged in");
    assert!(h.query_by_label(ISSUE_NOTE).is_some(), "the note says to attach the zip");
}

#[test]
fn turn_off_in_the_panel_hides_the_helper() {
    let scratch = Scratch::new("helper-public-off");
    let (mut h, _) = tester(&scratch, TESTER);
    click(&mut h, TURN_OFF_LABEL);
    assert!(!h.state().app.preferences().helper.enabled);
    assert!(h.query_by_label(MASCOT_LABEL).is_none());
}

#[test]
fn the_text_stays_when_the_browser_does_not_open() {
    let scratch = Scratch::new("helper-public-no-browser");
    let (mut h, _) = tester(&scratch, TESTER);
    with_helper(&h, |p| p.panel.report.open = |_| Err("no browser".into()));
    write(&mut h, "The play button does nothing");
    click(&mut h, ISSUE_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the issue's zip saved", |p| p.panel.report.saved.is_some());
    quiet(&mut h);
    let status = with_helper(&h, |p| p.panel.report.status.clone()).unwrap();
    assert!(status.1 && status.0.contains("The browser did not open"), "{status:?}");
    assert_eq!(with_helper(&h, |p| p.panel.report.text.clone()), "The play button does nothing");
    with_helper(&h, |p| p.panel.report.open = fake_open);
    click(&mut h, ISSUE_LABEL);
    step_until_helper(&mut h, Duration::from_secs(20), "the issue page opened", |_| OPENED.with(|o| !o.borrow().is_empty()));
    assert!(OPENED.with(|o| o.borrow()[0].contains("The%20play%20button")), "the second click opens the same report");
}
