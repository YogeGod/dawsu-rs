//! Look round, part 3 (owner, 2026-12-23): the same control looks the same in every window. A
//! setting is a switch, and a checkbox only ticks items in a list. Sliders, drop-downs and folding
//! headers come from `controls.rs`, and everything that closes has the same X.

use super::*;
use std::path::Path;

/// Where you tick items in a list, or a row in a menu of the menu bar.
const TICKS: [(&str, &str); 9] = [
    ("add_lane.rs", "the samples to add"),
    ("drum_rebuild_dialog.rs", "the drums and sounds to rebuild"),
    ("menus.rs", "menu rows that are on"),
    ("midi_import.rs", "the tracks to import"),
    ("mixer/write_window.rs", "the lanes to write"),
    ("revert.rs", "the deleted files to bring back"),
    ("unused_sounds.rs", "the files to remove"),
    ("vst3_pack_list.rs", "the sounds of a pack"),
    ("controls.rs", ""),
];

fn sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    let name = |file: &PathBuf| file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
    // The Test Helper is a window of its own in test builds, with its own look.
    let files = files.iter().filter(|f| !["smoke_tests/", "test_helper/", "mockups/"].iter().any(|dir| name(f).starts_with(dir)));
    let all: Vec<_> = files.map(|f| (name(f), fs::read_to_string(f).unwrap())).collect();
    assert!(all.len() > 100, "the scan reads the app's source ({} files)", all.len());
    all
}

#[test]
fn a_checkbox_only_ticks_items_in_a_list() {
    let mut found = Vec::new();
    for (file, text) in sources() {
        let ticks = text.contains(".checkbox(") || text.contains("Checkbox::new(");
        if ticks && !TICKS.iter().any(|(name, _)| *name == file) {
            found.push(file);
        }
    }
    assert!(found.is_empty(), "a setting is a switch: use chrome::switch_row in {found:?}");
}

#[test]
fn sliders_drop_downs_and_folding_headers_come_from_one_place() {
    let mut found = Vec::new();
    for (file, text) in sources().into_iter().filter(|(file, _)| file != "controls.rs") {
        for call in ["egui::Slider::new(", "ComboBox::from_", ".toggle_value(", ".show_header(", ".add_enabled(", ".add_enabled_ui("] {
            if text.contains(call) {
                found.push(format!("{file}: {call}"));
            }
        }
        let headers = text.matches("CollapsingHeader::new(").count();
        if headers != text.matches(".icon(crate::controls::fold_arrow)").count() {
            found.push(format!("{file}: CollapsingHeader without the small arrow"));
        }
    }
    assert!(found.is_empty(), "use controls::slider, combo, toggle, fold_arrow, add_enabled and enabled_ui:\n{}", found.join("\n"));
}

fn open(scratch: &Scratch) -> Harness<'static, Native> {
    let path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", "Studio [Hitsounds].osu");
    let mut harness = build_harness_with_size(scratch, egui::vec2(1616.0, 916.0));
    harness.state_mut().start.home = false;
    open_copied_map(&mut harness, path);
    settle_jobs(&mut harness, "open the map");
    harness.run_steps(3);
    harness
}

/// The X `name`: 28 × 28, and a click near its corner closes too.
fn click_the_x(harness: &mut Harness<'_, Native>, name: &str) {
    let rect = harness.get_by_label(name).rect();
    assert_eq!(rect.size(), egui::Vec2::splat(28.0), "{name}");
    super::overview_screen::click_at(harness, rect.min + egui::vec2(3.0, 3.0), 1);
    harness.run_steps(3);
}

#[test]
fn everything_that_closes_has_the_same_x() {
    let scratch = Scratch::new("one-look-close");
    let mut harness = open(&scratch);

    let (ctx, native) = (harness.ctx.clone(), harness.state_mut());
    let index = (0..100).find(|&i| native.app.slider_body_info(i).is_some()).unwrap();
    native.slider_popover.open_at(&ctx, index, egui::pos2(580.0, 260.0), native.app.document_generation());
    harness.run_steps(3);
    let [title, x] = ["Slider body sounds", "Close"].map(|name| harness.get_by_label(name).rect());
    assert!((title.center().y - x.center().y).abs() < 3.0, "the X stands on the first line: {title:?} {x:?}");
    click_the_x(&mut harness, "Close");
    assert!(harness.query_by_label("Slider body sounds").is_none(), "the slider window closes");

    crate::toasts::show(crate::toasts::Input { tone: "success", title: "Saved [Hard]".into(), body: "14 sounds".into(), ..Default::default() });
    harness.run_steps(3);
    let [title, x] = ["Saved [Hard]", "Dismiss"].map(|name| harness.get_by_label(name).rect());
    assert!(title.right() < x.left(), "the X covers no text");
    assert!((title.center().y - x.center().y).abs() < 3.0, "the X stands on the first line: {title:?} {x:?}");
    click_the_x(&mut harness, "Dismiss");
    assert!(harness.query_by_label("Saved [Hard]").is_none(), "the message closes");

    harness.state_mut().open_keysounds_mode();
    harness.state_mut().roll.typing.enabled = true;
    harness.run_steps(4);
    click_the_x(&mut harness, "Close piano");
    assert!(!harness.state().roll.typing.enabled, "the piano closes");
}

#[test]
fn the_snap_slider_is_blue_like_the_others() {
    let _palette = palette_lock();
    let scratch = Scratch::new("one-look-snap");
    let harness = open(&scratch);
    let area = harness.get_by_label("Snap divisor").rect();
    let knobs = harness.output().shapes.iter().filter_map(|clipped| match &clipped.shape {
        egui::Shape::Circle(c) if area.expand(2.0).contains(c.center) => Some(c.fill),
        _ => None,
    });
    assert_eq!(knobs.collect::<Vec<_>>(), [theme::palette().accent_mark()]);
}

/// Owner, 2026-12-23: the same magnifiers and Fit as on the timeline.
#[test]
fn the_sample_editor_zooms_with_the_same_buttons() {
    let scratch = Scratch::new("one-look-zoom");
    let mut harness = open(&scratch);
    let wav = dawsu_application::sample_checks::encode_pcm16_wav(&vec![0.4; 4410], 44_100, 1).unwrap();
    let file = scratch.path("clap.wav");
    fs::write(&file, wav).unwrap();
    harness.state_mut().app.open_sample_editor_for_file(&file).unwrap();
    harness.run_steps(5);
    const FIT: &str = "Fit: show the whole sound";
    let off = |harness: &Harness<'_, Native>, name: &str| harness.get_by_label(name).accesskit_node().is_disabled();
    let shown = |harness: &Harness<'_, Native>| harness.state().app.sample_editor_snapshot().map(|s| s.view_end_frac - s.view_start_frac).unwrap();
    assert!(off(&harness, FIT) && off(&harness, "Zoom out waveform"), "the whole sound shows");
    harness.get_by_label("Zoom in waveform").click();
    harness.run_steps(3);
    assert!(shown(&harness) < 0.7, "it zooms in");
    harness.get_by_label(FIT).click();
    harness.run_steps(3);
    assert_eq!(shown(&harness), 1.0);
    let x = ["Zoom out waveform", "Zoom in waveform", FIT].map(|name| harness.get_by_label(name).rect().left());
    assert!(x[0] < x[1] && x[1] < x[2], "in the order of the timeline: {x:?}");
}

/// Extra buttons at the left, then Cancel, and the button that does it at the right.
#[test]
fn undo_revert_has_its_buttons_at_the_right() {
    let mut revert = crate::revert::Revert::default();
    revert.ask_maps_only_for_tests();
    let mut app = Application::headless();
    let mut harness = Harness::builder().with_size(egui::vec2(700.0, 400.0)).with_context_setup(theme::apply).build_ui(move |ui| {
        crate::revert::window(ui.ctx(), &mut app, &mut revert);
    });
    harness.run_steps(3);
    let [cancel, main] = ["Cancel", "Restore maps only"].map(|name| harness.get_by_label(name).rect());
    let window = harness.get_by_label("Close").rect();
    assert!(cancel.right() < main.left(), "{cancel:?} {main:?}");
    assert!((window.right() - main.right()).abs() < 12.0, "at the right edge: {main:?}, the X is at {window:?}");
}
