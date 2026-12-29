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
