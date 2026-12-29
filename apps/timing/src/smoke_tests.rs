use super::*;
use egui::{Key, Modifiers};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

fn harness(size: [f32; 2], gpu: bool) -> Harness<'static, TimingApp> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    harness_at(size, gpu, env::temp_dir().join(format!("timing-ui-{}-{stamp}", std::process::id())))
}

fn harness_at(size: [f32; 2], gpu: bool, path: PathBuf) -> Harness<'static, TimingApp> {
    let builder = Harness::builder().with_size(size).with_context_setup(theme::apply);
    let builder = if gpu { builder.wgpu() } else { builder };

    builder.build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(Session::silent(path)))
}

#[test]
fn audition_sliders_have_distinct_accessible_names() {
    let mut h = harness([1000., 600.], false);
    h.get_by_label("Try example").click();
    h.run();
    for label in ["Song volume", "Click volume"] {
        let _ = h.get_by_role_and_label(egui::accesskit::Role::Slider, label);
    }
}

#[test]
fn example_navigation_and_undo() {
    let mut h = harness([1280., 720.], false);
    h.get_by_label("Try example").click();
    h.run();
    let first = h.state().session.song.as_ref().unwrap().sheet.clone();
    h.key_press(Key::ArrowRight);
    h.run();
    assert!(h.state().session.player.position_ms() > 0.);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().session.can_undo());
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::CTRL, Key::Z);
    h.run();
    assert_eq!(h.state().session.song.as_ref().unwrap().sheet, first);
    h.get_by_label("50%").click();
    h.run();
    assert_eq!(h.state().speed, 0.5);
}

#[test]
fn export_blocks_transport_shortcuts() {
    let mut h = harness([1024., 640.], false);
    h.get_by_label("Try example").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::CTRL, Key::S);
    h.run();
    assert!(h.state().preview.is_some());
    h.key_press(Key::Space);
    h.run();
    assert!(!h.state().session.player.is_playing());
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().preview.is_none());
}

fn map_preview(gpu: bool) -> Harness<'static, TimingApp> {
    let mut h = harness([1000., 600.], gpu);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = env::temp_dir().join(format!("timing-preview-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let map = dir.join("Song [before-first-line].osu");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/oracle-cases/before-first-line.osu"), &map).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/audio-oracle/xing-tagged.mp3"), dir.join("audio.mp3")).unwrap();
    open_staged(&mut h.state_mut().session, map.clone(), false);
    show_shifted_copy(&mut h, 12.);
    std::fs::remove_file(map).unwrap();
    std::fs::remove_file(dir.join("audio.mp3")).unwrap();
    std::fs::remove_dir(dir).unwrap();
    h
}

fn open_staged(s: &mut Session, map: PathBuf, wait_for_analysis: bool) {
    s.open(map);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while s.song.is_none() || (wait_for_analysis && s.progress().is_some()) {
        s.poll();
        assert!(s.error.is_none() && std::time::Instant::now() < deadline, "Opening staged map failed: {:?}", s.error);
        std::thread::yield_now();
    }
    if !wait_for_analysis {
        s.cancel();
    }
}

fn show_shifted_copy(h: &mut Harness<'_, TimingApp>, delta: f64) {
    let s = &mut h.state_mut().session;
    s.set_shift(s.shift_ms + delta);
    h.run();
    h.get_by_label("Export...").click();
    h.run();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.state().preview.as_ref().unwrap().impact.is_none() {
        assert!(std::time::Instant::now() < deadline);
        h.step();
    }
    let _ = h.state().preview.as_ref().unwrap().impact.as_ref().unwrap().as_ref().unwrap();
    h.run();
}

#[test]
fn preview_checks_source_lines_and_shift_but_allows_analysis_updates() {
    let mut h = map_preview(false);
    h.state_mut().session.song.as_mut().unwrap().revision += 1;
    h.step();
    let app = h.state_mut();
    let p = app.preview.as_ref().unwrap();
    let d = app.session.song.as_mut().unwrap();
    let shift = app.session.shift_ms;
    assert!(p.matches(d, shift));
    assert!(!p.matches(d, shift + 1.));
    let line = d.sheet.lines[0];
    d.sheet.lines[0].meter += 1;
    assert!(!p.matches(d, shift));
    d.sheet.lines[0] = line;
    d.source = std::sync::Arc::new((*d.source).clone());
    assert!(!p.matches(d, shift));
}

#[test]
#[ignore = "Requires DAWSU_TIMING_STAGED and a fresh DAWSU_TIMING_SHOTS"]
fn render_staged_timing() {
    let staged = PathBuf::from(env::var_os("DAWSU_TIMING_STAGED").expect("staged root"));
    let id = env::var("DAWSU_TIMING_STAGE_ID").unwrap_or_else(|_| "1006".into());
    assert!(!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
    let inputs = staged.join("inputs").canonicalize().unwrap();
    let map = inputs.join(id).join("test.osu").canonicalize().unwrap();
    assert!(map.starts_with(&inputs));
    let dir = PathBuf::from(env::var_os("DAWSU_TIMING_SHOTS").expect("fresh output"));
    if !dir.exists() {
        let parent = std::path::absolute(&dir).unwrap().parent().unwrap().canonicalize().unwrap();
        assert!(!parent.starts_with(&inputs));
        std::fs::create_dir(&dir).unwrap();
    }
    let dir = dir.canonicalize().unwrap();
    assert!(!dir.starts_with(&inputs) && dir.read_dir().unwrap().next().is_none());
    let mut h = harness_at([1440., 810.], true, dir.join("profile"));
    let s = &mut h.state_mut().session;
    open_staged(s, map, true);
    let d = s.song.as_ref().unwrap();
    let middle = d.duration_ms / 2.;
    let change = d
        .sheet
        .lines
        .windows(2)
        .filter(|pair| pair[0].beat_ms != pair[1].beat_ms)
        .map(|pair| pair[1].time_ms)
        .min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()))
        .unwrap_or(middle);
    s.seek(change);
    h.step();
    h.run();
    h.render().unwrap().save(dir.join("staged-song.png")).unwrap();
    show_shifted_copy(&mut h, 14.);
    h.render().unwrap().save(dir.join("staged-export.png")).unwrap();
}
#[test]
fn export_metadata_fills_the_dialog_at_minimum_window_size() {
    let h = map_preview(false);
    let [artist, title] = ["Artist", "Title"].map(|label| h.get_by_role_and_label(egui::accesskit::Role::TextInput, label).rect());
    assert!(artist.width() >= 400. && title.width() >= 400., "{artist:?} {title:?}");
    assert!((artist.left() - title.left()).abs() <= 1. && (artist.right() - title.right()).abs() <= 1.);
    for label in ["Close", "Copy red lines", "New .osz...", "Save as .osu..."] {
        let button = h.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert!(button.top() >= title.bottom() && button.bottom() <= 600. && button.left() >= 0. && button.right() <= 1000., "{label} {button:?}");
    }
}

#[test]
fn map_copy_preview_shows_shift_even_when_tempo_is_unchanged() {
    let h = map_preview(false);
    for label in ["Difficulty · Song [before-first-line].osu", "1345.000 ms", "1333.000 ms", "Artist and title for the .osz only", "Save as .osu..."] {
        let _ = h.get_by_label(label);
    }
}

#[test]
#[ignore = "Set DAWSU_TIMING_SHOTS to a scratch directory"]
fn render_timing_kittest() {
    let dir = PathBuf::from(std::env::var_os("DAWSU_TIMING_SHOTS").expect("screenshot directory"));
    std::fs::create_dir_all(&dir).unwrap();
    map_preview(true).render().unwrap().save(dir.join("export-map-1000.png")).unwrap();
    for width in [1280, 1600] {
        let mut h = harness([width as f32, (width * 9 / 16) as f32], true);
        h.run();
        h.render().unwrap().save(dir.join(format!("empty-{width}.png"))).unwrap();
        h.get_by_label("Try example").click();
        h.run();
        h.render().unwrap().save(dir.join(format!("song-{width}.png"))).unwrap();
        h.get_by_label("Export...").click();
        h.run();
        h.render().unwrap().save(dir.join(format!("export-{width}.png"))).unwrap();
    }
}

#[test]
fn copy_refusal_keeps_other_outputs_available() {
    let mut h = map_preview(false);
    h.state_mut().preview.as_mut().unwrap().impact = Some(Err("Map changed".into()));
    h.step();
    h.run();
    assert!(h.get_by_label("Save as .osu...").accesskit_node().is_disabled());
    assert!(!h.get_by_label("New .osz...").accesskit_node().is_disabled());
    assert!(!h.get_by_label("Copy red lines").accesskit_node().is_disabled());
}

#[test]
fn copy_warning_and_extension_are_specific_to_the_projected_map() {
    let mut h = map_preview(false);
    let impact = h.state_mut().preview.as_mut().unwrap().impact.as_mut().unwrap().as_mut().unwrap();
    impact.changed_sliders = 1;
    impact.total_sliders = 3;
    impact.extended = true;
    impact.lines[0].time_ms -= 1500.;
    h.step();
    h.run();
    let _ = h.get_by_label("-167.000 ms");
    let _ = h.get_by_label("1 of 3 sliders may change duration or tail sounds. Hit object starts stay fixed.");
    let _ = h.get_by_label("The .osz and Copy red lines keep the first point at 1333 ms.");
}

fn wait_for_ui(h: &mut Harness<'_, TimingApp>, done: impl Fn(&TimingApp) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        h.step();
        let app = h.state();
        assert!(app.session.error.is_none(), "{:?}", app.session.error);
        if done(app) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "Timed out: {}", app.session.message);
        std::thread::yield_now();
    }
}

fn open_via_picker(profile: PathBuf, path: PathBuf, expected: [f64; 2]) -> Harness<'static, TimingApp> {
    let mut h = harness_at([1440., 810.], false, profile);
    h.state_mut().reply_to_picker(shell::Pick::Song, path);
    wait_for_ui(&mut h, |app| app.session.song.is_some());
    h.state_mut().session.cancel();
    h.run();
    let session = &h.state().session;
    let doc = session.song.as_ref().unwrap();
    assert_eq!(doc.source.map_lines.iter().map(|line| line.time_ms).collect::<Vec<_>>(), expected);
    assert_eq!(doc.sheet.lines.iter().map(|line| line.time_ms - session.shift_ms).collect::<Vec<_>>(), expected);
    h
}

fn save_via_picker(h: &mut Harness<'_, TimingApp>, kind: shell::Pick, path: &std::path::Path, label: &str) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::CTRL, Key::S);
    wait_for_ui(h, |app| app.preview.as_ref().is_some_and(|p| p.impact.is_some()));
    h.state().preview.as_ref().unwrap().impact.as_ref().unwrap().as_ref().unwrap();
    h.run();
    assert!(!h.get_by_label(label).accesskit_node().is_disabled());
    // Supply the native dialog's result without opening a window.
    h.state_mut().reply_to_picker(kind, path.to_owned());
    wait_for_ui(h, |app| app.preview.is_none() && !app.session.saving() && path.is_file());
    h.run();
}

#[test]
fn later_saves_both_outputs_and_reopens_the_copy_without_a_draft() {
    use std::fs;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = env::temp_dir().join(format!("timing-roundtrip-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let set = root.join("set");
    fs::create_dir(&set).unwrap();
    let audio = set.join("taps.ogg");
    let bytes = include_bytes!("../../../tests/fixtures/audio-oracle/vorbis.ogg");
    fs::write(&audio, bytes).unwrap();
    let original = set.join("Pulse [Hard].osu");
    let copy = set.join("Pulse [Timing].osu");
    let archive = root.join("Pulse.osz");
    let map = "osu file format v14

[General]
AudioFilename: taps.ogg
SampleSet: Normal
Mode: 0

[Metadata]
Title:Two tempo check
Artist:Timing test
Creator:dawsu!
Version:Hard
BeatmapID:3412
BeatmapSetID:-1

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:5
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[Events]

[TimingPoints]
477,500,4,1,0,60,1,0
2477,-100,4,2,1,80,0,0
10477,400,4,1,0,80,1,0

[HitObjects]
100,100,977,1,0,0:0:0:0:
100,150,2477,2,0,L|240:150,1,140
200,175,10477,1,4,0:0:0:0:
245,280,11277,1,0,0:0:0:0:
";
    fs::write(&original, map).unwrap();
    let mut h = open_via_picker(root.join("edit"), original.clone(), [477., 10477.]);
    h.get_by_label("Later").click();
    h.run();
    save_via_picker(&mut h, shell::Pick::Map, &copy, "Save as .osu...");
    let saved = fs::read_to_string(&copy).unwrap();
    let (header, objects) = saved.split_once("[HitObjects]").unwrap();
    assert_eq!(objects, map.split_once("[HitObjects]").unwrap().1);
    let reds = header
        .split_once("[TimingPoints]")
        .unwrap()
        .1
        .lines()
        .filter(|row| row.split(',').nth(6) == Some("1"))
        .map(|row| row.split_once(',').unwrap().0.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(reds, [478., 10478.]);
    save_via_picker(&mut h, shell::Pick::Archive, &archive, "New .osz...");
    let packed = fs::read(archive).unwrap();
    assert!(packed.starts_with(b"PK\x03\x04"));
    for entry in [b"Timing.osu".as_slice(), b"audio.ogg".as_slice()] {
        assert!(packed.windows(entry.len()).any(|part| part == entry));
    }
    drop(h);
    drop(open_via_picker(root.join("reopen"), copy, [478., 10478.]));
    assert_eq!(fs::read_to_string(original).unwrap(), map);
    assert_eq!(fs::read(audio).unwrap(), bytes.as_slice());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_archive_keeps_metadata_until_the_same_path_is_reopened() {
    use std::{
        fs,
        sync::Arc,
        time::{Duration, Instant},
    };
    let mut h = harness([1280., 720.], false);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = env::temp_dir().join(format!("timing-retry-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let map = dir.join("Song.osu");
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/oracle-cases/before-first-line.osu"), &map).unwrap();
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/audio-oracle/xing-tagged.mp3"), dir.join("audio.mp3")).unwrap();
    open_staged(&mut h.state_mut().session, map.clone(), false);
    h.run();
    let source = h.state().session.song.as_ref().unwrap().source.clone();
    h.state_mut().open_preview();
    wait_for_ui(&mut h, |app| app.preview.as_ref().unwrap().impact.is_some());
    let p = h.state_mut().preview.as_mut().unwrap();
    p.artist = "Retry artist".into();
    p.title = "Retry title".into();
    let forbidden = dir.join("inside.osz");
    h.state_mut().reply_to_picker(shell::Pick::Archive, forbidden.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.state().session.error.is_none() {
        h.step();
        assert!(Instant::now() < deadline);
    }
    assert!(h.state().session.error.as_deref().unwrap().contains("outside"));
    assert!(!forbidden.exists());
    // The bottom panel uses the previous frame's height when placing the new error row.
    h.step();
    h.run();
    h.get_by_label("Dismiss").click();
    h.run();
    assert!(h.state().session.error.is_none(), "Dismiss left the export error active");
    assert!(h.query_by_label("Dismiss").is_none());
    h.get_by_label("Export...").click();
    h.run();
    assert!(h.state().preview.is_some(), "Export did not reopen the preview");
    wait_for_ui(&mut h, |app| app.preview.as_ref().unwrap().impact.is_some());
    let p = h.state().preview.as_ref().unwrap();
    assert_eq!((p.artist.as_str(), p.title.as_str()), ("Retry artist", "Retry title"));
    h.get_by_label("Close").click();
    h.run();
    h.state_mut().reply_to_picker(shell::Pick::Song, map.clone());
    wait_for_ui(&mut h, |app| app.session.song.as_ref().is_some_and(|doc| !Arc::ptr_eq(&source, &doc.source)));
    h.state_mut().session.cancel();
    h.state_mut().open_preview();
    wait_for_ui(&mut h, |app| app.preview.as_ref().unwrap().impact.is_some());
    let p = h.state().preview.as_ref().unwrap();
    assert_eq!((&p.artist, &p.title), (&source.artist, &source.title));
    drop(h);
    fs::remove_file(map).unwrap();
    fs::remove_file(dir.join("audio.mp3")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn switching_speed_discards_the_tap_suggestion() {
    let mut h = harness([1280., 720.], false);
    h.get_by_label("Try example").click();
    h.run();
    h.state_mut().hint = Some(120.);
    h.state_mut().session.message = "Tapped 120.00 BPM. Choose Use tap to set the tempo.".into();
    h.get_by_label("50%").click();
    h.run();
    assert_eq!(h.state().speed, 0.5);
    assert_eq!(h.state().hint, None);
    assert!(!h.state().session.message.contains("Use tap"));
    h.state_mut().hint = Some(100.);
    h.state_mut().session.message = "Saved.".into();
    h.get_by_label("75%").click();
    h.run();
    assert_eq!(h.state().hint, None);
    assert_eq!(h.state().session.message, "Saved.");
}

fn wait_for_comparison(h: &mut Harness<'_, TimingApp>) {
    wait_for_ui(h, |a| a.session.retime_progress().is_none());
    h.run();
    let s = &h.state().session;
    assert!(s.comparison().is_some(), "{:?}", s.retime_error());
    assert!(!s.retime_playing());
}

fn retime_example(size: [f32; 2], gpu: bool, selection: Option<(f64, f64)>) -> Harness<'static, TimingApp> {
    let mut h = harness(size, gpu);
    h.get_by_label("Try example").click();
    h.run();
    h.state_mut().timeline.selection = selection;
    let entry = h.get_by_label("Re-time...");
    assert!(entry.rect().right() <= size[0]);
    entry.click();
    wait_for_comparison(&mut h);
    for label in ["Current", "Auto", "Tight", "Flexible", "Steady", "Cancel", "Apply"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.top() >= 0. && rect.bottom() <= size[1] && rect.left() >= 0. && rect.right() <= size[0], "{label} {rect:?}");
    }
    h
}

#[test]
fn retime_selection_rescans_and_cancel_keeps_the_grid() {
    let mut h = retime_example([1000., 600.], false, Some((2400., 14950.)));
    let before = h.state().session.song.as_ref().unwrap().sheet.clone();
    let (a, b) = h.state().session.comparison().unwrap().range;
    assert_eq!((a, b), (2500., 14900.));
    h.key_press(Key::Space);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::CTRL, Key::S);
    h.run();
    assert!(!h.state().session.player.is_playing() && h.state().preview.is_none());
    h.get_by_label("Scan whole song").click();
    wait_for_comparison(&mut h);
    assert_eq!(h.state().session.comparison().unwrap().range, (0., 16000.));
    h.get_by_label("Scan Bass drum").click();
    h.step();
    assert_eq!(h.state().retime.as_ref().unwrap().focus, dawsu_timing_session::Focus::Bass);
    h.get_by_label("Cancel").click();
    h.run();
    let s = &h.state().session;
    assert!(h.state().retime.is_none() && s.comparison().is_none() && s.retime_progress().is_none());
    assert_eq!(s.song.as_ref().unwrap().sheet, before);
    assert!(!s.can_undo());
}

#[test]
fn retime_short_selection_explains_refusal_and_escape_keeps_the_song() {
    let mut h = harness([1000., 600.], false);
    h.get_by_label("Try example").click();
    h.run();
    h.state_mut().timeline.selection = Some((500., 700.));
    h.get_by_label("Re-time...").click();
    wait_for_ui(&mut h, |a| a.session.retime_error().is_some());
    h.run();
    let message = h.state().session.retime_error().unwrap();
    assert!(!message.is_empty() && h.query_by_label(message).is_some());
    assert!(h.state().session.comparison().is_none());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().retime.is_none() && !h.state().session.can_undo());
    h.state_mut().timeline.selection = None;
    h.get_by_label("Re-time...").click();
    wait_for_comparison(&mut h);
    assert_eq!(h.state().session.comparison().unwrap().range, (0., 16000.));
}

#[test]
fn retime_only_applies_the_chosen_grid_and_undo_restores_it() {
    let mut h = retime_example([1440., 810.], false, Some((2400., 14950.)));
    let s = &h.state().session;
    let before = s.song.as_ref().unwrap().sheet.clone();
    let steady = s.comparison().unwrap().choices.iter().find(|c| c.method == dawsu_timing_session::Method::Steady).unwrap();
    let expected = steady.sheet.clone().unwrap_or_else(|| panic!("{}", steady.note));
    assert_ne!(before, expected);
    h.get_by_label("Steady").click();
    h.run();
    assert_eq!(h.state().session.song.as_ref().unwrap().sheet, before);
    assert!(!h.state().session.retime_playing());
    h.get_by_label("Hear Steady").click();
    h.step();
    assert!(h.state().session.retime_playing());
    h.get_by_label("Hear current").click();
    h.step();
    assert!(h.state().session.retime_playing());
    h.get_by_label("Stop preview").click();
    h.run();
    assert!(!h.state().session.retime_playing());
    assert_eq!(h.state().session.song.as_ref().unwrap().sheet, before);
    h.get_by_label("Apply").click();
    h.run();
    assert!(h.state().retime.is_none());
    assert_eq!(h.state().session.song.as_ref().unwrap().sheet, expected);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().session.song.as_ref().unwrap().sheet, before);
    assert!(!h.state().session.can_undo());
}

#[test]
#[ignore = "Set DAWSU_TIMING_SHOTS to a scratch directory"]
fn render_timing_retime_kittest() {
    let dir = PathBuf::from(env::var_os("DAWSU_TIMING_SHOTS").expect("screenshot directory"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = retime_example([1000., 600.], true, Some((2400., 14950.)));
    h.get_by_label("Steady").click();
    h.run();
    h.render().unwrap().save(dir.join("retime-1000.png")).unwrap();
    drop(h);

    let mut h = harness([1280., 720.], true);
    h.get_by_label("Try example").click();
    h.run();
    h.state_mut().nudge = 12;
    h.get_by_label("Later").click();
    h.run();
    h.state_mut().timeline.selection = Some((2400., 14950.));
    h.get_by_label("Re-time...").click();
    wait_for_comparison(&mut h);
    for (method, preview) in [("Tight", "Tight lines"), ("Flexible", "Flexible lines")] {
        h.get_by_label(method).click();
        h.run();
        let _ = h.get_by_label(preview);
    }
    h.render().unwrap().save(dir.join("retime-1280.png")).unwrap();
}

fn drum_prompt(gpu: bool) -> Harness<'static, TimingApp> {
    let mut h = map_preview(gpu);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().preview.is_none());
    let button = h.get_by_label("Drums (AI)...");
    assert!(button.rect().right() <= 1000.);
    button.click();
    h.run();
    assert_eq!(h.state().session.drum_status(), dawsu_timing_session::DrumStatus::Off);
    let _ = h.get_by_label("Separate drums");
    h
}

#[test]
fn drum_monitor_requires_separate_download_consent_and_blocks_shortcuts() {
    use dawsu_timing_session::DrumStatus;
    let mut h = drum_prompt(false);
    let before = h.state().session.song.as_ref().unwrap().sheet.clone();
    h.key_press(Key::Space);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::CTRL, Key::S);
    h.run();
    assert!(h.state().preview.is_none() && !h.state().session.player.is_playing());
    let separate = h.get_by_label("Separate drums");
    let first_click = separate.rect().center();
    separate.click();
    wait_for_ui(&mut h, |a| a.session.drum_status() == DrumStatus::NeedsDownload);
    h.run();
    let download = h.get_by_label("Download and separate").rect();
    assert!(!download.contains(first_click));
    assert!(download.right() <= 1000. && download.bottom() <= 600.);
    h.get_by_label("Cancel").click();
    h.run();
    assert!(!h.state().drum_dialog);
    for label in ["Drum model...", "Follow", "Re-time...", "Export..."] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.right() <= 1000. && rect.bottom() <= 600., "{label} {rect:?}");
    }
    let doc = h.state().session.song.as_ref().unwrap();
    assert!(!doc.drum_solo() && std::ptr::eq(doc.display_waveform(), &doc.waveform));
    assert_eq!(doc.sheet, before);
    assert!(!h.state().session.player.is_playing());
}

#[test]
fn drum_monitor_is_disabled_for_the_example() {
    let mut h = harness([1000., 600.], false);
    h.get_by_label("Try example").click();
    h.run();
    h.get_by_label("Drums (AI)...").click();
    h.run();
    assert!(!h.state().drum_dialog);
    assert_eq!(h.state().session.drum_status(), dawsu_timing_session::DrumStatus::Off);
}

#[test]
#[ignore = "Set DAWSU_TIMING_SHOTS to a scratch directory"]
fn render_timing_drums_kittest() {
    let dir = PathBuf::from(env::var_os("DAWSU_TIMING_SHOTS").expect("screenshot directory"));
    std::fs::create_dir_all(&dir).unwrap();
    drum_prompt(true).render().unwrap().save(dir.join("drums-1000.png")).unwrap();
}

#[test]
#[ignore = "Requires DAWSU_TIMING_DRUM_PROOF with a prepared local model and disposable map"]
fn render_timing_drums_proof() {
    use dawsu_timing_session::DrumStatus;
    use std::time::{Duration, Instant};
    let Some(root) = env::var_os("DAWSU_TIMING_DRUM_PROOF").map(PathBuf::from) else { return };
    assert!(root.is_absolute() && root.parent().is_some() && root.join("prepared").is_dir());
    let shots = PathBuf::from(env::var_os("DAWSU_TIMING_SHOTS").expect("screenshot directory"));
    std::fs::create_dir_all(&shots).unwrap();
    let mut h = harness_at([1280., 720.], true, root.join("prepared"));
    open_staged(&mut h.state_mut().session, root.join("inputs/Check.osu"), true);
    h.state_mut().session.seek(5200.);
    h.run();
    let position = h.state().session.player.position_ms();
    let sheet = h.state().session.song.as_ref().unwrap().sheet.clone();
    h.state_mut().session.start_drums(false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    while matches!(h.state().session.drum_status(), DrumStatus::Running(_)) {
        assert!(Instant::now() < deadline, "Drum separation timed out");
        std::thread::sleep(Duration::from_millis(40));
        h.step();
    }
    assert_eq!(h.state().session.drum_status(), DrumStatus::Ready);
    h.run();
    let check = |app: &TimingApp, solo: bool| {
        let doc = app.session.song.as_ref().unwrap();
        assert_eq!(doc.drum_solo(), solo);
        assert_eq!(std::ptr::eq(doc.display_waveform(), &doc.waveform), !solo);
        assert_eq!(doc.sheet, sheet);
        assert_eq!(app.session.player.position_ms(), position);
    };
    check(h.state(), false);
    h.render().unwrap().save(shots.join("mix-1280.png")).unwrap();
    h.get_by_label("Bass drum").click();
    h.run();
    assert_eq!(h.state().filter, Filter::Bass);
    h.get_by_label("Drums").click();
    h.run();
    check(h.state(), true);
    h.render().unwrap().save(shots.join("drums-1280.png")).unwrap();
    h.get_by_label("Re-time...").click();
    wait_for_comparison(&mut h);
    let stats = |app: &TimingApp| {
        let c = app.session.comparison().unwrap();
        (c.range, c.current, c.choices.iter().map(|o| (o.method, o.stats)).collect::<Vec<_>>())
    };
    let before = stats(h.state());
    h.render().unwrap().save(shots.join("retime-drums-1280.png")).unwrap();
    h.get_by_label("Hear current").click();
    h.step();
    for (label, solo) in [("Preview mix", false), ("Preview drums", true)] {
        h.get_by_label(label).click();
        h.step();
        assert!(h.state().session.retime_playing());
        check(h.state(), solo);
        assert_eq!(h.state().filter, Filter::All);
        assert_eq!(stats(h.state()), before);
    }
    h.get_by_label("Stop preview").click();
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    h.get_by_label("Snare + hats").click();
    h.run();
    assert_eq!(h.state().filter, Filter::High);
    h.get_by_label("Mix").click();
    h.run();
    assert_eq!(h.state().filter, Filter::All);
    check(h.state(), false);
    h.get_by_label("Re-time...").click();
    wait_for_comparison(&mut h);
    assert_eq!(stats(h.state()), before);
    h.get_by_label("Cancel").click();
    h.run();
    h.get_by_label("Drums").click();
    h.run();
    check(h.state(), true);
    h.get_by_label("dawsu!").click();
    h.run();
    h.get_by_label("Unload isolated drums").click();
    h.run();
    assert_eq!(h.state().session.drum_status(), DrumStatus::Off);
    check(h.state(), false);
}
