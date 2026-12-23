//! P3-03 S6: how each difficulty compares with the main one on the Overview screen (the words in
//! the rows, the marks, the main difficulty and its picker, the list of differences). Scratch
//! mapsets only; nothing here edits a real map.

use super::overview_screen::{click_at, names_w, osu_bytes, row_rect};
use super::*;
use crate::overview_screen::{Screen, differences, integrity};
use dawsu_application::mapset_overview::integrity::{MasterPick, RowIntegrity};

const FILE: &str = "dawsu! - Journey (Tests) [{}].osu";

fn file_name(version: &str) -> String {
    FILE.replace("{}", version)
}

/// The synthetic `[Hitsounds]` + `[Hard]` pair plus `extra` copies of `[Hitsounds]` under other
/// version names. Returns the `[Hitsounds]` path.
fn mapset(scratch: &Scratch, extra: &[&str]) -> PathBuf {
    let (hs, _) = copy_synthetic_multi_diff(scratch);
    let text = fs::read_to_string(&hs).unwrap();
    for version in extra {
        fs::write(hs.with_file_name(file_name(version)), text.replace("Version:Hitsounds", &format!("Version:{version}"))).unwrap();
    }
    hs
}

fn row_path(native: &Native, version: &str) -> Option<PathBuf> {
    native.app.mapset_overview().rows.iter().find(|r| r.version == version).map(|r| r.path.clone())
}

fn integrity_of(native: &Native, version: &str) -> Option<RowIntegrity> {
    row_path(native, version).map(|p| native.app.mapset_row_integrity(&p))
}

fn has_report(native: &Native, version: &str) -> bool {
    matches!(integrity_of(native, version), Some(RowIntegrity::Report(_)))
}

/// Opens `path` on the Overview and waits for `rows` rows and a report on each of `reports`.
fn open_and_wait(scratch: &Scratch, path: PathBuf, rows: usize, reports: &[&str]) -> Harness<'static, Native> {
    let mut harness = build_harness(scratch);
    open_copied_map_to_overview(&mut harness, path);
    wait_for(&mut harness, rows, reports);
    harness
}

fn wait_for(harness: &mut Harness<'_, Native>, rows: usize, reports: &[&str]) {
    step_until(harness, Duration::from_secs(20), |n| n.app.mapset_overview().rows.len() == rows && reports.iter().all(|v| has_report(n, v)));
    step_until(harness, Duration::from_secs(20), |n| !n.app.mapset_overview_in_flight() && !n.app.mapset_integrity_stale());
    harness.run_steps(3);
}

/// The text shapes drawn inside `rect`.
fn texts_in(harness: &Harness<'_, Native>, rect: egui::Rect) -> Vec<String> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) if rect.contains(t.visual_bounding_rect().center()) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect()
}

/// The main difficulty picker's shown value.
fn picker(harness: &Harness<'_, Native>) -> Option<String> {
    let is_it = |v: String| v == integrity::PICK || [integrity::AUTOMATIC, "Hitsounds", "Hard"].iter().any(|name| v.starts_with(name));
    harness.query_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().is_some_and(is_it)).and_then(|n| n.value())
}

/// The button that opens the copy dialog ("Copy to 1 difficulty…").
fn copy_button<'a>(harness: &'a Harness<'_, Native>) -> egui_kittest::Node<'a> {
    harness.get_by_label_contains(integrity::COPY_TO)
}

/// `version`'s row says it is the main difficulty.
fn is_main(harness: &Harness<'_, Native>, version: &str) -> bool {
    texts_in(harness, row_rect(harness, version)).iter().any(|t| t.contains("the others copy from this one"))
}

fn click_picker(harness: &mut Harness<'_, Native>) {
    let value = picker(harness).expect("the master picker");
    harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some(value.as_str())).click();
    harness.run_steps(2);
}

fn badge_label(harness: &Harness<'_, Native>, version: &str) -> Option<String> {
    let prefix = format!("Integrity {version}: ");
    harness.query_by_label_contains(&prefix).map(|n| n.accesskit_node().label().unwrap_or_default().to_string())
}

#[test]
fn rows_say_how_they_compare_with_the_main_difficulty() {
    let scratch = Scratch::new("ovi-badges");
    let hs = mapset(&scratch, &["Insane"]);
    let harness = open_and_wait(&scratch, hs, 3, &["Hard", "Insane"]);
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    // [Insane] is a copy of the main difficulty: clean.
    assert_eq!(badge_label(&harness, "Insane").as_deref(), Some("Integrity Insane: Matches the main difficulty"));
    assert!(texts_in(&harness, row_rect(&harness, "Insane")).iter().any(|t| t == "✓ Matches"), "the clean row says so");
    // [Hard] has no additions: every clap, whistle and finish of the main one is missing.
    let RowIntegrity::Report(report) = integrity_of(harness.state(), "Hard").unwrap() else { unreachable!() };
    assert_eq!(report.discrepancies(), 4, "{report:?}");
    let hard = badge_label(&harness, "Hard").expect("words on [Hard]");
    assert!(hard.starts_with("Integrity Hard: 4 differences from the main difficulty: 4 missing"), "{hard}");
    assert!(texts_in(&harness, row_rect(&harness, "Hard")).iter().any(|t| t == "4 differences" || t == "4 missing"), "the count shows on the row");
    // The main difficulty compares with nothing.
    assert!(is_main(&harness, "Hitsounds") && !is_main(&harness, "Hard"));
    assert!(badge_label(&harness, "Hitsounds").is_none());
}

/// `[Hitsounds]` and `[Hard]` share one slider of a 3.6 ms span (as the S1 test
/// `blocking_problem_is_counted_not_compared`); the open master's node 1 gets its own volume.
#[test]
fn blocked_row_badge_explains_green_line_fix() {
    let scratch = Scratch::new("ovi-blocked");
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let map = |version: &str| {
        format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nSampleSet: Normal\nMode: 0\n\n[Metadata]\nTitle:Journey\nArtist:dawsu!\nCreator:Tests\nVersion:{version}\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,1,60,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|101:100,3,1\n"
        )
    };
    for version in ["Hitsounds", "Hard"] {
        fs::write(folder.join(file_name(version)), map(version)).unwrap();
    }
    let mut harness = open_and_wait(&scratch, folder.join(file_name("Hitsounds")), 2, &["Hard"]);
    let node1 = {
        let document = harness.state().app.document().unwrap();
        let moments = document.composer.hitsounds().moments();
        let node = moments.iter().find(|m| matches!(m.place(), dawsu_hitsounding::model::Place::SliderNode { node: 1, .. })).expect("slider node 1");
        node.time().ms()
    };
    assert!(harness.state_mut().app.set_moment_volume_at(node1, 77), "node 1 takes its own volume");
    step_until(&mut harness, Duration::from_secs(20), |n| {
        matches!(integrity_of(n, "Hard"), Some(RowIntegrity::Report(r)) if r.blocking == 1) && !n.app.mapset_integrity_stale()
    });
    harness.run_steps(3);
    let label = badge_label(&harness, "Hard").expect("a badge on [Hard]");
    assert!(label.starts_with("Integrity Hard: Copy blocked: 1 object needs a green-line fix first."), "{label}");
    assert!(label.contains("green line"), "{label}");
    assert!(texts_in(&harness, row_rect(&harness, "Hard")).iter().any(|t| t == "Copy blocked"), "the row says it");
}

/// Owner 2026-12-11: [Hard]'s slider head sits on the child's index 0 and the master asks for
/// index 1, where the folder has its own `soft-sliderslide.wav`: the body cannot follow, so the
/// badge and the off Import button name the slider head, not a sample mix.
#[test]
fn blocked_slider_head_badge_and_import_hover_name_the_slider_head() {
    let scratch = Scratch::new("ovi-blocked-head");
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let map = |version: &str, line: &str, object: &str| {
        format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nSampleSet: Soft\nMode: 0\n\n[Metadata]\nTitle:Journey\nArtist:dawsu!\nCreator:Tests\nVersion:{version}\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n{line}\n\n[HitObjects]\n{object}\n"
        )
    };
    fs::write(folder.join(file_name("Hitsounds")), map("Hitsounds", "0,500,4,2,1,50,1,0", "256,192,1000,1,8,0:0:0:0:")).unwrap();
    fs::write(folder.join(file_name("Hard")), map("Hard", "0,500,4,2,0,60,1,0", "100,100,1000,2,0,L|300:100,1,200")).unwrap();
    let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
    wav.extend(100i16.to_le_bytes());
    fs::write(folder.join("soft-sliderslide.wav"), wav).unwrap();
    let harness = open_and_wait(&scratch, folder.join(file_name("Hitsounds")), 2, &["Hard"]);
    let Some(RowIntegrity::Report(report)) = integrity_of(harness.state(), "Hard") else { panic!("no report") };
    assert_eq!((report.blocking, report.blocking_slider_heads), (1, 1), "{report:?}");
    let label = badge_label(&harness, "Hard").expect("a badge on [Hard]");
    assert!(label.starts_with("Integrity Hard: Copy blocked: 1 slider head needs a fix first."), "{label}");
    assert!(copy_button(&harness).accesskit_node().is_disabled(), "the button is off");
    let why = integrity::nothing_to_import(&harness.state().app);
    assert_eq!(why, "Nothing to copy:\n• 1 difficulty is blocked by slider heads that need a fix first (hover its \"Copy blocked\")");
}

#[test]
fn master_picker_appears_when_ambiguous_and_picking_rechecks() {
    let scratch = Scratch::new("ovi-picker");
    let hs = mapset(&scratch, &["HS"]);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hs.clone());
    step_until(&mut harness, Duration::from_secs(20), |n| n.app.mapset_overview().rows.len() == 3 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    assert!(matches!(harness.state().app.mapset_master(), MasterPick::Ambiguous(_)));
    assert_eq!(picker(&harness).as_deref(), Some(integrity::PICK), "the picker asks for a master");
    assert!(harness.query_by_label_contains("Two or more hitsound difficulties").is_some());
    for version in ["Hitsounds", "HS", "Hard"] {
        assert!(!is_main(&harness, version), "{version}: nothing pinned");
        assert!(badge_label(&harness, version).is_none(), "{version}: no badge without a master");
    }
    // Pick [Hitsounds] (the open one) in the picker: [Hard] and [HS] are checked against it.
    click_picker(&mut harness);
    harness.get_by_label("Hitsounds").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.mapset_master(), MasterPick::User(canonical(&hs)));
    wait_for(&mut harness, 3, &["Hard", "HS"]);
    assert!(badge_label(&harness, "Hard").is_some_and(|l| l.contains("4 differences")));
    assert_eq!(badge_label(&harness, "HS").as_deref(), Some("Integrity HS: Matches the main difficulty"));
    assert!(is_main(&harness, "Hitsounds"), "the pick is pinned");
    // "Automatic" goes back to the automatic pick: two candidates again.
    assert_eq!(picker(&harness).as_deref(), Some("Hitsounds"));
    click_picker(&mut harness);
    harness.get_by_label(integrity::AUTOMATIC).click();
    harness.run_steps(3);
    assert!(matches!(harness.state().app.mapset_master(), MasterPick::Ambiguous(_)));
}

fn canonical(path: &std::path::Path) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

/// The rows that say they are the main difficulty.
fn master_row(harness: &Harness<'_, Native>, versions: &[&str]) -> Vec<String> {
    versions.iter().filter(|v| is_main(harness, v)).map(|v| v.to_string()).collect()
}

#[test]
fn pinned_row_follows_master_pick_not_first_is_hs() {
    // An object-less [Hitsounds] is sorted first and named like a hitsound difficulty, but it has
    // no hits, so it is not the master: nothing is pinned.
    let scratch = Scratch::new("ovi-pinned");
    let hs = mapset(&scratch, &[]);
    let text = fs::read_to_string(&hs).unwrap();
    fs::write(&hs, &text[..text.find("[HitObjects]").unwrap() + "[HitObjects]\n".len()]).unwrap();
    let hard = hs.with_file_name(file_name("Hard"));
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    step_until(&mut harness, Duration::from_secs(20), |n| n.app.mapset_overview().rows.len() == 2 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    let first = harness.state().app.mapset_overview().rows[0].clone();
    assert!(first.is_hs && first.version == "Hitsounds", "{first:?}");
    assert_eq!(harness.state().app.mapset_master(), MasterPick::None);
    assert!(master_row(&harness, &["Hitsounds", "Hard"]).is_empty(), "no master: nothing pinned");
    assert_eq!(picker(&harness).as_deref(), Some(integrity::PICK));
    // The user picks [Hard]: it is pinned on top.
    harness.state_mut().app.set_mapset_master(Some(canonical(&hard)));
    harness.run_steps(3);
    assert_eq!(master_row(&harness, &["Hitsounds", "Hard"]), ["Hard"]);
    assert!(row_rect(&harness, "Hard").top() < row_rect(&harness, "Hitsounds").top(), "the pick is pinned on top");
    // Up/Down walk the rows in screen order: the pinned pick first (review fix).
    harness.state_mut().overview.selected = None;
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state().overview.selected.as_ref(), Some(&canonical(&hard)), "Down starts at the pinned row");
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state().overview.selected.as_ref(), Some(&canonical(&hs)), "Down moves to the row under it");
}

/// The differences the list shows, as `(time stamp and words)` for each line.
fn listed(harness: &Harness<'_, Native>) -> Vec<String> {
    let all = harness.query_all_by_label_contains(" – ").filter_map(|n| n.accesskit_node().label());
    all.filter(|l| l.starts_with("00:0")).map(|l| l.to_string()).collect()
}

/// The words in a row open the list of its differences. A click there moves the playhead and zooms
/// in; the open difficulty stays open, so the list stays, and its count is the report's.
#[test]
fn a_difference_shows_in_place_and_keeps_the_open_difficulty() {
    let scratch = Scratch::new("ovi-finding-click");
    let hs = mapset(&scratch, &[]);
    let mut harness = open_and_wait(&scratch, hs.clone(), 2, &["Hard"]);
    let before = osu_bytes(&hs);
    let open = harness.state().app.document().map(|d| d.path.clone());
    let words = harness.get_by_label_contains("Integrity Hard: ").rect();
    click_at(&mut harness, words.center(), 1);
    let hard = row_path(harness.state(), "Hard").unwrap();
    assert_eq!(harness.state().overview.selected.as_ref(), Some(&hard));
    let RowIntegrity::Report(report) = integrity_of(harness.state(), "Hard").unwrap() else { unreachable!() };
    assert_eq!(listed(&harness).len(), report.findings.len(), "one line for each difference: {:?}", listed(&harness));
    assert_eq!(differences::items(&report).len(), report.discrepancies() as usize, "the list and the row count the same");
    let item = harness.get_by_label_contains("00:01:500 – Missing").rect();
    click_at(&mut harness, item.center(), 1);
    harness.run_steps(5);
    assert_eq!(harness.state().overview.screen, Screen::Overview, "the Overview stays");
    assert_eq!(harness.state().app.document().map(|d| d.path.clone()), open, "the open difficulty stays open");
    assert!((harness.state().app.position_ms() - 1500.0).abs() < 1.0, "the playhead is on the difference");
    let view = harness.state().overview.view;
    let shown = 1500.0 / harness.state().app.duration_ms();
    assert!(view.scroll <= shown && shown <= view.scroll + view.span(), "and in view: {view:?}");
    assert!(!listed(&harness).is_empty(), "the list stays open");
    // Next goes on to the one after it, and Escape closes the list before it leaves the screen.
    let next = harness.get_by_label("Next difference").rect().center();
    click_at(&mut harness, next, 1);
    assert!((harness.state().app.position_ms() - 2000.0).abs() < 1.0, "next: {}", harness.state().app.position_ms());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(listed(&harness).is_empty() && !harness.state().start.home, "Escape closes the list first");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().start.home, "then it goes back to the songs");
    assert_eq!(osu_bytes(&hs), before, "no .osu file changed");
}

/// With the main difficulty closed the others are still compared, with its saved file, and Copy
/// waits until it is open.
#[test]
fn a_closed_main_difficulty_is_compared_from_its_file() {
    let scratch = Scratch::new("ovi-closed-main");
    let hs = mapset(&scratch, &["Insane"]);
    let hard = hs.with_file_name(file_name("Hard"));
    let harness = open_and_wait(&scratch, hard, 3, &["Hard", "Insane"]);
    assert!(badge_label(&harness, "Hard").is_some_and(|l| l.contains("4 differences")), "{:?}", badge_label(&harness, "Hard"));
    assert_eq!(badge_label(&harness, "Insane").as_deref(), Some("Integrity Insane: Matches the main difficulty"));
    assert!(harness.query_by_label(integrity::SAVED_FILE).is_some(), "the picture says it is the saved file");
    assert!(copy_button(&harness).accesskit_node().is_disabled(), "Copy needs the main difficulty open");
}

/// Clicks "Copy to 1 difficulty…" over the picture.
fn click_import(harness: &mut Harness<'_, Native>) {
    copy_button(harness).click();
    harness.run_steps(3);
}

/// The Import dialog's heading is drawn this frame.
fn import_dialog_drawn(harness: &Harness<'_, Native>) -> bool {
    harness.query_by_label(crate::copy_dialog::IMPORT_TITLE).is_some()
}

/// The hit objects of a `.osu` file, as written.
fn object_lines(path: &std::path::Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap();
    text.lines().skip_while(|l| l.trim() != "[HitObjects]").skip(1).filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
}

/// [Hard] is flagged and [Insane] is a clean copy of the master: Import shows the Copy dialog on
/// the Overview itself, titled for the import, with only [Hard] ticked. Cancel closes it.
#[test]
fn import_master_hitsounds_shows_dialog_on_overview_with_flagged_ticked() {
    let scratch = Scratch::new("ovi-import");
    let hs = mapset(&scratch, &["Insane"]);
    let mut harness = open_and_wait(&scratch, hs.clone(), 3, &["Hard", "Insane"]);
    let before = osu_bytes(&hs);
    let hard = row_path(harness.state(), "Hard").unwrap();
    assert_eq!(harness.state().app.mapset_import_targets(), vec![hard.clone()]);
    click_import(&mut harness);
    assert_eq!(harness.state().overview.screen, Screen::Overview, "Import stays on the Overview");
    let copy = &harness.state().copy;
    assert!(copy.open && copy.import_mode, "the Copy dialog opens in import mode");
    assert_eq!(copy.ticked_targets(), vec![hard], "only the flagged difficulty is ticked");
    assert!(import_dialog_drawn(&harness), "the Import dialog is drawn on the Overview, not only held open");
    harness.get_by_label("Cancel").click();
    harness.run_steps(3);
    assert!(!harness.state().copy.open, "Cancel closes the dialog");
    assert!(!import_dialog_drawn(&harness));
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    assert_eq!(osu_bytes(&hs), before, "no .osu file changed");
}

/// Opening another difficulty under the Import dialog closes it, so Review output never plans
/// from a source other than the master.
#[test]
fn opening_another_row_under_the_import_dialog_closes_it() {
    let scratch = Scratch::new("ovi-import-switch");
    let hs = mapset(&scratch, &["Insane"]);
    let mut harness = open_and_wait(&scratch, hs, 3, &["Hard", "Insane"]);
    click_import(&mut harness);
    assert!(harness.state().copy.open);
    let insane = row_path(harness.state(), "Insane").unwrap();
    harness.state_mut().overview_open(insane.clone(), 500.0);
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.document().is_some_and(|d| d.path == insane) && !n.app.is_busy());
    harness.run_steps(3);
    assert!(!harness.state().copy.open, "the Import dialog closes when its master is no longer open");
    assert!(!import_dialog_drawn(&harness));
}

/// The button is drawn but off while the master is closed, and while no difficulty is flagged; a
/// click opens nothing (review: the off states had no UI test).
#[test]
fn import_button_is_off_when_master_closed_or_nothing_flagged() {
    let import_off = |harness: &mut Harness<'_, Native>| {
        assert!(copy_button(harness).accesskit_node().is_disabled(), "the button is off");
        copy_button(harness).click();
        harness.run_steps(3);
        assert!(!harness.state().copy.open, "an off button opens nothing");
        assert!(!import_dialog_drawn(harness));
    };
    // The master ([Hitsounds], automatic) is closed: [Hard] is the open document.
    let scratch = Scratch::new("ovi-import-off-closed");
    let hs = mapset(&scratch, &[]);
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hs.with_file_name(file_name("Hard")));
    step_until(&mut harness, Duration::from_secs(20), |n| n.app.mapset_overview().rows.len() == 2 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    assert!(harness.state().app.mapset_master().path().is_some(), "a master is picked");
    import_off(&mut harness);
    // The master is open and [Hard] is a clean copy of it: nothing is flagged.
    let scratch = Scratch::new("ovi-import-off-clean");
    let hs = mapset(&scratch, &[]);
    let text = fs::read_to_string(&hs).unwrap();
    fs::write(hs.with_file_name(file_name("Hard")), text.replace("Version:Hitsounds", "Version:Hard")).unwrap();
    let mut harness = open_and_wait(&scratch, hs, 2, &["Hard"]);
    assert!(matches!(integrity_of(harness.state(), "Hard"), Some(RowIntegrity::Report(r)) if r.is_clean()));
    assert!(harness.state().app.mapset_import_targets().is_empty());
    import_off(&mut harness);
}

/// The whole Import runs from the Overview: dialog, Copy's review, write. [Hard] comes out clean
/// with the same objects, and the master's file is untouched.
#[test]
fn import_master_hitsounds_writes_through_the_review_and_rechecks_clean() {
    let scratch = Scratch::new("ovi-import-write");
    let hs = mapset(&scratch, &[]);
    let mut harness = open_and_wait(&scratch, hs.clone(), 2, &["Hard"]);
    let hard = row_path(harness.state(), "Hard").unwrap();
    let (master_before, objects_before) = (fs::read(&hs).unwrap(), object_lines(&hard).len());
    click_import(&mut harness);
    harness.get_by_label("Review output").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_some());
    harness.run_steps(2);
    harness.get_by_label("Write files").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_none());
    assert!(harness.state().app.error().is_none(), "Import writes with no error: {:?}", harness.state().app.error());
    step_until(&mut harness, Duration::from_secs(20), |n| matches!(integrity_of(n, "Hard"), Some(RowIntegrity::Report(r)) if r.is_clean()));
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    assert_eq!(object_lines(&hard).len(), objects_before, "Import never adds or removes hit objects");
    assert_eq!(fs::read(&hs).unwrap(), master_before, "the master's file is untouched");
}

/// The marks of missing and different hits stand in the row's own mesh, inside the row, also with
/// the volume lane under it.
#[test]
fn difference_marks_stay_inside_the_row() {
    let _palette = palette_lock();
    let scratch = Scratch::new("ovi-markers");
    let hs = mapset(&scratch, &[]);
    let mut harness = open_and_wait(&scratch, hs, 2, &["Hard"]);
    harness.state_mut().overview.selected = row_path(harness.state(), "Hard");
    harness.state_mut().overview.vol.on = true;
    harness.run_steps(3);
    let volume = harness.get_by_label("Vol lane: Hard").rect();
    let row = row_rect(&harness, "Hard");
    let lanes = egui::Rect::from_min_max(egui::pos2(row.left() + names_w(&harness), row.top()), row.max);
    let p = theme::palette();
    let marks = |color: egui::Color32| -> Vec<egui::Rect> {
        let meshes = harness.output().shapes.iter().filter_map(|c| match &c.shape {
            egui::Shape::Mesh(mesh) if row.contains(mesh.calc_bounds().center()) => Some(mesh.clone()),
            _ => None,
        });
        // A hollow diamond has 4 rings of 4 corners, the first in its color. A guide line is one ring.
        let of_mesh = |m: std::sync::Arc<egui::Mesh>| {
            let rings = m.vertices.chunks(4).filter(|v| v[0].color == color);
            rings.map(|v| egui::Rect::from_points(&v.iter().map(|v| v.pos).collect::<Vec<_>>())).collect::<Vec<_>>()
        };
        meshes.flat_map(of_mesh).collect()
    };
    // [Hard] plays plain hits where the main one plays additions: 4 moments, each with something
    // missing and something only [Hard] plays.
    let (missing, different) = (marks(p.error), marks(p.warning));
    assert!(missing.len() >= 4 && different.len() >= 4, "{missing:?} {different:?}");
    for m in missing.iter().chain(&different) {
        assert!(lanes.expand(1.0).contains_rect(*m), "mark {m:?} inside the lanes {lanes:?}");
        assert!(!m.shrink(0.5).intersects(volume), "mark {m:?} not over the volume lane {volume:?}");
    }
}
