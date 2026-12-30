//! The song list in a window: one test for each way it is used.

use super::*;
use crate::Native;
use crate::smoke_tests::{build_harness_with_size, drag, step_until};
use dawsu_application::songs_filter::{GroupMode, SortMode};
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::time::Duration;

const SIZE: egui::Vec2 = vec2(1280.0, 800.0);
const WAIT: Duration = Duration::from_secs(20);

/// One difficulty: `hits` circles, one each half second, the first `whistles` of them whistles.
fn difficulty(folder: &Path, version: &str, hits: usize, whistles: usize) -> PathBuf {
    let title = folder.file_name().unwrap().to_string_lossy().into_owned();
    let objects: String = (0..hits).map(|i| format!("256,192,{},1,{},0:0:0:0:\n", 500 + i * 500, if i < whistles { 2 } else { 0 })).collect();
    let osu = format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nPreviewTime: -1\nMode: 0\n\n[Metadata]\nTitle:{title}\nArtist:Tester\nCreator:Kettlefish\nVersion:{version}\nBeatmapID:0\nBeatmapSetID:-1\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,70,1,0\n\n[HitObjects]\n{objects}"
    );
    std::fs::create_dir_all(folder).unwrap();
    let path = folder.join(format!("Tester - {title} (Kettlefish) [{version}].osu"));
    std::fs::write(&path, osu).unwrap();
    path
}

/// Songs named Alpha, Bravo and Charlie: hitsounds up to 6 s of 20, none, and all of them.
fn three(scratch: &Scratch) -> PathBuf {
    let songs = scratch.path("Songs");
    difficulty(&songs.join("Alpha"), "Hitsounds", 40, 12);
    difficulty(&songs.join("Alpha"), "Hard", 40, 0);
    difficulty(&songs.join("Bravo"), "Hard", 40, 0);
    difficulty(&songs.join("Bravo"), "Normal", 20, 0);
    difficulty(&songs.join("Charlie"), "Hitsounds", 40, 40);
    songs
}

/// The songs from A to Z: the folders of a test are all as new, so by date their order could change.
fn list(scratch: &Scratch, songs: PathBuf, recent: Vec<PathBuf>) -> Harness<'static, Native> {
    let mut harness = build_harness_with_size(scratch, SIZE);
    harness.state_mut().start.filters.sort = SortMode::Artist;
    harness.state_mut().app.update_preferences(|p| {
        p.songs_folder = songs;
        p.recent = recent;
    });
    step_until(&mut harness, WAIT, |n| n.start.library.result.is_some() && n.start.recent.songs.iter().all(|s| !s.checking));
    settle(&mut harness);
    harness
}

/// Until every folder on screen is read.
fn settle(harness: &mut Harness<'_, Native>) {
    // Twice: a map is unfolded, and its folder read, only after the check that it still exists.
    for _ in 0..2 {
        harness.run_steps(3);
        step_until(harness, WAIT, |n| {
            let checking = n.start.recent.rows.iter().any(|row| row.checking);
            !checking && !n.app.mapset_peeks_in_flight() && !n.start.library.is_searching() && !n.app.listed_song().loading
        });
    }
    harness.run_steps(3);
}

fn has(harness: &Harness<'_, Native>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

fn click(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_label(label).click();
    settle(harness);
}

fn press(harness: &mut Harness<'_, Native>, key: egui::Key) {
    harness.key_press(key);
    settle(harness);
}

/// The left button goes down and up at `at`, one step for each.
fn press_and_release(harness: &mut Harness<'_, Native>, at: egui::Pos2) {
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        harness.step();
    }
}

/// The unfolded song's folder name.
fn open(harness: &Harness<'_, Native>) -> Option<String> {
    let folder = harness.state().start.list.open_folder()?;
    Some(folder.file_name().unwrap().to_string_lossy().into_owned())
}

fn row_top(harness: &Harness<'_, Native>, song: &str) -> f32 {
    harness.get_by_label(&format!("Song: {song}")).rect().min.y
}

#[test]
fn the_newest_songs_come_first_until_another_order_is_picked() {
    let mut filters = Filters::default();
    assert_eq!(filters.request().sort, SortMode::DateAdded);
    filters.sort = SortMode::Title;
    filters.clear();
    assert_eq!(filters.request().sort, SortMode::DateAdded, "Clear goes back to it");
}

#[test]
fn only_the_songs_on_screen_are_made_and_read() {
    let scratch = Scratch::new("list-many");
    let songs = crate::smoke_tests::start_songs_height::songs_folder(&scratch, 300);
    let mut harness = list(&scratch, songs, vec![]);
    let made = |h: &Harness<'_, Native>| (h.state().start.list.drawn, h.state().start.list.folders.len());
    assert_eq!(harness.state().start.library.result.as_ref().unwrap().len(), 300, "every song is in the list, not the first 50");
    let (drawn, read) = made(&harness);
    assert!((10..=18).contains(&drawn) && read <= drawn, "{drawn} rows made, {read} folders read");
    // Far down the list too.
    harness.event(egui::Event::PointerMoved(pos2(600.0, 400.0)));
    for _ in 0..12 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -800.0),
            modifiers: Default::default(),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.run_steps(2);
    }
    settle(&mut harness);
    let (drawn, read) = made(&harness);
    assert!((10..=18).contains(&drawn) && read <= drawn, "{drawn} rows made, {read} folders read");
    assert!(harness.query_by_label("Song: Height Probe 00").is_none(), "the first row is far off screen");
}

#[test]
fn a_click_unfolds_a_song_where_it_is_and_another_click_folds_it() {
    let scratch = Scratch::new("list-unfold");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    assert_eq!(open(&harness), None, "nothing unfolds by itself without a recent map");
    let before = row_top(&harness, "Bravo");
    click(&mut harness, "Song: Bravo");
    assert_eq!(open(&harness).as_deref(), Some("Bravo"));
    let picture = harness.get_by_label("Close song: Bravo").rect();
    assert!((picture.min.y - before).abs() < 1.0, "it unfolds where its row was: {} and {before}", picture.min.y);
    assert!(has(&harness, "Open [Hard]") && has(&harness, "Open [Normal]"));
    assert!(row_top(&harness, "Charlie") > picture.max.y + 60.0, "the next song is under its difficulties");
    // The song above another one folds up, and that one stays under the pointer.
    let charlie = row_top(&harness, "Charlie");
    click(&mut harness, "Song: Charlie");
    let top = harness.get_by_label("Close song: Charlie").rect().min.y;
    assert!(top <= charlie + 1.0 && open(&harness).as_deref() == Some("Charlie"), "{top} {charlie}");
    click(&mut harness, "Close song: Charlie");
    assert_eq!(open(&harness), None);
    assert!(has(&harness, "Song: Charlie"));
}

#[test]
fn a_double_click_opens_the_mapset() {
    let scratch = Scratch::new("list-double");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    let at = harness.get_by_label("Song: Alpha").rect().left_center() + vec2(120.0, 0.0);
    harness.event(egui::Event::PointerMoved(at));
    for _ in 0..2 {
        press_and_release(&mut harness, at);
    }
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    assert!(harness.state().app.document().unwrap().path.to_string_lossy().contains("[Hitsounds]"), "the hitsound difficulty opens");
    harness.run_steps(3);
    // The list let go of its sounds and pictures.
    let start = &harness.state().start;
    assert!(!start.shown && start.thumbs.is_empty() && start.list.folders.is_empty());
    assert!(harness.state().app.listed_song().song.is_none());
}

/// The first click folds the song above, so another row or a button slides under the pointer
/// before the second one.
#[test]
fn a_double_click_opens_the_song_it_started_on() {
    for (label, opens) in [("Song: Bravo", Some("Bravo")), ("Song: Charlie", Some("Charlie")), ("Close song: Alpha", Some("Alpha")), ("Listen: Charlie", None)]
    {
        let scratch = Scratch::new("list-double-moving");
        let songs = three(&scratch);
        let recent = songs.join("Alpha").join("Tester - Alpha (Kettlefish) [Hitsounds].osu");
        let mut harness = list(&scratch, songs, vec![recent]);
        harness.ctx.all_styles_mut(|style| style.animation_time = 0.1);
        settle(&mut harness);
        assert_eq!(open(&harness).as_deref(), Some("Alpha"), "the last opened song is unfolded");
        let rect = harness.get_by_label(label).rect();
        let at = if label.starts_with("Listen") { rect.center() } else { rect.left_center() + vec2(140.0, 0.0) };
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        for _ in 0..2 {
            press_and_release(&mut harness, at);
            harness.run_steps(6);
        }
        match opens {
            Some(song) => {
                step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
                let path = harness.state().app.document().unwrap().path.clone();
                assert_eq!(path.parent().unwrap().file_name().unwrap(), song, "{label}: {path:?}");
            }
            None => {
                harness.run_steps(30);
                assert!(harness.state().app.document().is_none() && !harness.state().app.is_busy(), "{label}: it only listens");
            }
        }
    }
}

/// Recent has the difficulty you had open, the Songs folder the one with the hitsounds.
#[test]
fn a_double_click_in_the_songs_folder_opens_what_that_row_opens() {
    let scratch = Scratch::new("list-double-section");
    let songs = three(&scratch);
    let hard = |song: &str| songs.join(song).join(format!("Tester - {song} (Kettlefish) [Hard].osu"));
    // Bravo comes first and is unfolded, so Alpha has a row in both.
    let recent = vec![hard("Bravo"), hard("Alpha")];
    let mut harness = list(&scratch, songs, recent);
    let rows: Vec<Rect> = harness.query_all_by_label("Song: Alpha").map(|n| n.rect()).collect();
    assert_eq!(rows.len(), 2);
    let below = rows.iter().max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let at = below.left_center() + vec2(140.0, 0.0);
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for _ in 0..2 {
        press_and_release(&mut harness, at);
        harness.run_steps(4);
    }
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    let path = harness.state().app.document().unwrap().path.clone();
    assert!(path.to_string_lossy().contains("[Hitsounds]"), "{path:?}");
}

#[test]
fn a_song_low_in_the_window_scrolls_into_sight_as_it_unfolds() {
    for motion in [0.0, 0.1] {
        let scratch = Scratch::new("list-low");
        let songs = crate::smoke_tests::start_songs_height::songs_folder(&scratch, 60);
        let mut harness = list(&scratch, songs, vec![]);
        harness.ctx.all_styles_mut(|style| style.animation_time = motion);
        harness.run_steps(3);
        let view = harness.state().start.list.view.unwrap();
        let rows = harness.query_all_by_label_contains("Song: ").map(|n| n.rect()).filter(|r| r.bottom() <= view.bottom());
        let lowest = rows.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        assert!(view.bottom() - lowest.bottom() < lines::ROW_H, "{lowest:?} in {view:?}");
        let at = lowest.left_center() + vec2(140.0, 0.0);
        harness.event(egui::Event::PointerMoved(at));
        press_and_release(&mut harness, at);
        settle(&mut harness);
        harness.run_steps(30);
        let shown = harness.state().start.list.open_rect.unwrap();
        assert!(shown.bottom() <= view.bottom() + 0.5 && shown.top() >= view.top() - 0.5, "motion {motion}: {shown:?} in {view:?}");
        // The wheel is free again.
        assert!(!harness.state().start.list.reveal);
    }
}

#[test]
fn enter_waits_for_the_songs_a_search_finds() {
    let scratch = Scratch::new("list-search-enter");
    let songs = three(&scratch);
    let recent = vec![songs.join("Alpha").join("Tester - Alpha (Kettlefish) [Hitsounds].osu")];
    let mut harness = list(&scratch, songs, recent);
    assert_eq!(open(&harness).as_deref(), Some("Alpha"));
    // The search starts in the frame that has the key, so its result cannot be there.
    harness.state_mut().start.filters.query = "bravo".into();
    harness.key_press(egui::Key::Enter);
    settle(&mut harness);
    harness.run_steps(5);
    assert!(harness.state().app.document().is_none() && !harness.state().app.is_busy(), "not the song from before the search");
    assert_eq!(open(&harness).as_deref(), Some("Bravo"), "the first song it found");
    // It is given up for a window over the list, and for another song.
    harness.state_mut().prefs.show_tab("folders");
    harness.run_steps(3);
    harness.state_mut().start.list.enter_waits = true;
    harness.run_steps(3);
    assert!(!harness.state().start.list.enter_waits && !harness.state().app.is_busy() && harness.state().app.document().is_none());
    let mut list = List::default();
    list.enter_waits = true;
    list.choose(&harness.ctx, lines::Section::Found, scratch.path("Songs/Alpha"), None);
    assert!(!list.enter_waits);
}

#[test]
fn arrows_go_through_the_songs_and_enter_opens_one() {
    let scratch = Scratch::new("list-keys");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    press(&mut harness, egui::Key::ArrowDown);
    assert_eq!(open(&harness).as_deref(), Some("Alpha"));
    press(&mut harness, egui::Key::ArrowDown);
    press(&mut harness, egui::Key::ArrowDown);
    assert_eq!(open(&harness).as_deref(), Some("Charlie"));
    press(&mut harness, egui::Key::ArrowDown);
    assert_eq!(open(&harness).as_deref(), Some("Charlie"), "the last song");
    press(&mut harness, egui::Key::ArrowUp);
    assert_eq!(open(&harness).as_deref(), Some("Bravo"));
    harness.key_press(egui::Key::Enter);
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    assert!(harness.state().app.document().unwrap().path.to_string_lossy().contains("[Hard]"), "without hitsounds: the one with the most hits");
}

#[test]
fn keys_stay_with_the_window_that_is_over_the_list() {
    let scratch = Scratch::new("list-keys-window");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    harness.state_mut().prefs.show_tab("folders");
    harness.run_steps(3);
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(3);
    assert_eq!(open(&harness), None);
}

#[test]
fn a_search_keeps_the_unfolded_song_and_typing_does_not_play_it() {
    let scratch = Scratch::new("list-search");
    let songs = three(&scratch);
    let recent = vec![songs.join("Bravo").join("Tester - Bravo (Kettlefish) [Normal].osu")];
    let mut harness = list(&scratch, songs, recent);
    assert_eq!(open(&harness).as_deref(), Some("Bravo"), "the last opened song is unfolded");
    assert!(has(&harness, "Recent"));
    harness.ctx.memory_mut(|m| m.request_focus(toolbar::search_id()));
    harness.run_steps(2);
    harness.event(egui::Event::Text("bra vo".into()));
    harness.key_press(egui::Key::Space);
    harness.run_steps(2);
    assert!(!harness.state().app.listed_song().listening, "Space writes a space here");
    harness.state_mut().start.filters.query = "bravo".into();
    settle(&mut harness);
    assert!(!has(&harness, "Recent") && !has(&harness, "Song: Alpha"));
    assert!(has(&harness, "Close song: Bravo"), "it is still unfolded, now in the Songs folder");
    harness.state_mut().start.filters.query = "no such song".into();
    settle(&mut harness);
    assert!(harness.query_by_label_contains("No matching mapsets").is_some());
    harness.get_by_label("Clear search").click();
    settle(&mut harness);
    assert!(has(&harness, "Recent") && has(&harness, "Close song: Bravo"));
    assert_eq!(harness.state().start.filters.query, "");
}

#[test]
fn recent_opens_the_difficulty_you_had_open() {
    let scratch = Scratch::new("list-recent");
    let songs = three(&scratch);
    let hard = songs.join("Alpha").join("Tester - Alpha (Kettlefish) [Hard].osu");
    let gone = songs.join("Gone").join("Tester - Gone (Kettlefish) [Hard].osu");
    let mut harness = list(&scratch, songs, vec![gone, hard]);
    assert!(has(&harness, song_row::LOCATE), "a map that moved can be found again");
    assert_eq!(open(&harness), None, "the first one is gone, so nothing unfolds by itself");
    press(&mut harness, egui::Key::ArrowDown);
    assert_eq!(open(&harness).as_deref(), Some("Alpha"));
    click(&mut harness, open_song::OPEN);
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    assert!(harness.state().app.document().unwrap().path.to_string_lossy().contains("[Hard]"));
}

#[test]
fn the_open_map_is_shown_again_without_reading_it_anew() {
    let scratch = Scratch::new("list-again");
    let songs = three(&scratch);
    let hard = songs.join("Bravo").join("Tester - Bravo (Kettlefish) [Hard].osu");
    let mut harness = list(&scratch, songs, vec![hard.clone()]);
    click(&mut harness, open_song::OPEN);
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    harness.state_mut().app.command("selectAll");
    harness.state_mut().app.command("delete");
    assert!(harness.state().app.is_dirty());
    let generation = harness.state().app.document_generation();
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.state_mut().start.home = true;
    settle(&mut harness);
    click(&mut harness, open_song::OPEN);
    let native = harness.state();
    assert!(!native.start.home && !native.overview.is_editor(), "the Overview of the open map");
    assert_eq!(native.app.document_generation(), generation);
    assert!(native.app.is_dirty() && !native.app.has_pending_open(), "no question about unsaved changes");
}

#[test]
fn a_click_on_a_difficulty_opens_that_one() {
    let scratch = Scratch::new("list-row");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    click(&mut harness, "Song: Bravo");
    harness.get_by_label("Open [Normal]").click();
    step_until(&mut harness, WAIT, |n| n.app.document().is_some() && !n.app.is_busy());
    assert!(harness.state().app.document().unwrap().path.to_string_lossy().contains("[Normal]"));
}

#[test]
fn a_difficulty_or_a_mapset_deleted_after_the_index_does_not_show() {
    let scratch = Scratch::new("list-deleted");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs.clone(), vec![]);
    std::fs::remove_file(songs.join("Bravo").join("Tester - Bravo (Kettlefish) [Normal].osu")).unwrap();
    std::fs::remove_dir_all(songs.join("Charlie")).unwrap();
    harness.state_mut().app.recheck_mapset_peeks();
    settle(&mut harness);
    click(&mut harness, "Song: Bravo");
    assert!(has(&harness, "Open [Hard]") && !has(&harness, "Open [Normal]"));
    let start = &harness.state().start;
    let list = start.library.result.as_ref().unwrap();
    let row = list.rows().find(|row| row.entry().title == "Bravo").unwrap();
    let known = song::Facts::of(&row, harness.state().app.mapset_peek(&row.folder_path()));
    assert_eq!(known.difficulties.iter().map(|d| d.version.as_str()).collect::<Vec<_>>(), ["Hard"], "nor a bar for it on the closed row");
    // Deleted mapsets are passed over by the arrow keys.
    press(&mut harness, egui::Key::ArrowDown);
    assert_eq!(open(&harness).as_deref(), Some("Bravo"));
}

#[test]
fn starters_make_the_hitsound_difficulty_from_the_picked_timing() {
    let scratch = Scratch::new("list-starters");
    let songs = three(&scratch);
    let folder = songs.join("Bravo");
    let mut harness = list(&scratch, songs, vec![]);
    click(&mut harness, "Song: Alpha");
    assert!(!has(&harness, open_song::STARTERS[1].1), "this one has a hitsound difficulty");
    assert!(has(&harness, open_song::CREATE), "but can get another one");
    click(&mut harness, "Song: Bravo");
    for (_, text, _) in open_song::STARTERS {
        assert!(has(&harness, text), "{text}");
    }
    click(&mut harness, open_song::STARTERS[1].1);
    step_until(&mut harness, Duration::from_secs(30), |n| !n.app.is_busy() && n.app.document().is_some());
    let made: Vec<String> =
        std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("[Hitsounds]")).collect();
    assert_eq!(made.len(), 1, "{made:?}");
}

#[test]
fn an_unsaved_copy_is_on_its_song() {
    let scratch = Scratch::new("list-recovery");
    let songs = three(&scratch);
    let map = songs.join("Charlie").join("Tester - Charlie (Kettlefish) [Hitsounds].osu");
    let mut harness = list(&scratch, songs, vec![]);
    {
        let mut editor = Application::headless_with_projects(scratch.path("data"));
        editor.request_open(map);
        let end = std::time::Instant::now() + WAIT;
        while editor.document().is_none() || editor.is_busy() {
            assert!(std::time::Instant::now() < end, "the map did not open");
            editor.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        editor.command("selectAll");
        editor.command("delete");
        editor.write_recovery_copy().unwrap().expect("a copy of unsaved work");
    }
    harness.state_mut().start.disk = None;
    harness.state_mut().start.list = List::default();
    step_until(&mut harness, WAIT, |n| n.start.recent.songs.iter().any(|s| s.unsaved.is_some() && !s.checking));
    settle(&mut harness);
    assert_eq!(open(&harness).as_deref(), Some("Charlie"), "it comes first and is unfolded");
    assert!(has(&harness, "Restore [Hitsounds]"));
    click(&mut harness, "Discard");
    step_until(&mut harness, WAIT, |n| n.start.recent.songs.is_empty());
    settle(&mut harness);
    assert!(!has(&harness, "Restore [Hitsounds]"));
}

#[test]
fn everything_of_the_old_start_screen_has_a_place() {
    let scratch = Scratch::new("list-everything");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    for label in [top_actions::OPEN_FILE, top_actions::OPEN_FROM_OSU, top_actions::PRACTICE, "Folders…", "Filters", "Any stars"] {
        assert!(has(&harness, label), "{label}");
    }
    click(&mut harness, "Filters");
    for label in ["All modes", "osu!catch", "Show converted maps", "My maps", "Hide offline maps", "Refresh"] {
        assert!(harness.query_all_by_label(label).next().is_some(), "{label}");
    }
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    click(&mut harness, "Folders…");
    assert!(harness.state().prefs.open && harness.state().prefs.tab == "folders");
}

#[test]
fn from_stays_under_to_in_the_star_filter() {
    let scratch = Scratch::new("list-stars");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    click(&mut harness, "Any stars");
    // From is over To; both are 220 wide.
    let slider = |harness: &Harness<'_, Native>, at: usize| {
        let mut sliders: Vec<Rect> = harness.query_all_by_role(egui::accesskit::Role::Slider).map(|n| n.rect()).collect();
        sliders.retain(|rect| (rect.width() - 220.0).abs() < 1.0);
        sliders.sort_by(|a, b| a.top().total_cmp(&b.top()));
        sliders[at]
    };
    let to = slider(&harness, 1);
    drag(&mut harness, egui::PointerButton::Primary, to.right_center() - vec2(8.0, 0.0), to.center());
    let from = slider(&harness, 0);
    drag(&mut harness, egui::PointerButton::Primary, from.left_center() + vec2(8.0, 0.0), from.right_center());
    let (from, to) = harness.state().start.filters.stars;
    assert!(to < 9.0 && (to - from - 0.1).abs() < 0.01, "From stops 0.1 under To: {from} to {to}");
}

#[test]
fn groups_open_and_close() {
    let scratch = Scratch::new("list-groups");
    let songs = three(&scratch);
    let mut harness = list(&scratch, songs, vec![]);
    harness.state_mut().start.filters.group = GroupMode::Title;
    settle(&mut harness);
    let groups: Vec<String> = harness.state().start.library.result.as_ref().unwrap().groups.iter().map(|g| g.title.clone()).collect();
    assert_eq!(groups.len(), 3, "{groups:?}");
    click(&mut harness, &format!("Group: {}", groups[2]));
    assert!(has(&harness, "Song: Charlie") && !has(&harness, "Song: Alpha"));
}

/// egui took a song under Recent and the same one in the Songs folder for one row.
#[test]
fn a_song_in_both_lists_is_two_rows() {
    let scratch = Scratch::new("list-both");
    let songs = three(&scratch);
    let map = |song: &str| songs.join(song).join(format!("Tester - {song} (Kettlefish) [Hard].osu"));
    let recent = vec![map("Alpha"), map("Bravo")];
    let mut harness = list(&scratch, songs, recent);
    settle(&mut harness);
    for label in ["Song: Bravo", "Listen: Bravo"] {
        assert_eq!(harness.query_all_by_label(label).count(), 2, "{label}");
    }
}

#[test]
fn a_tall_window_and_a_small_one_draw_without_an_error() {
    for size in [vec2(1024.0, 640.0), vec2(2560.0, 1440.0)] {
        let scratch = Scratch::new("list-sizes");
        let songs = three(&scratch);
        let recent = vec![songs.join("Alpha").join("Tester - Alpha (Kettlefish) [Hitsounds].osu")];
        let mut harness = build_harness_with_size(&scratch, size);
        harness.state_mut().app.update_preferences(|p| (p.songs_folder, p.recent) = (songs, recent));
        step_until(&mut harness, WAIT, |n| n.start.library.result.is_some());
        settle(&mut harness);
        assert!(has(&harness, open_song::OPEN), "{size:?}");
        let button = harness.get_by_label(open_song::OPEN).rect();
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(button), "{size:?}: {button:?}");
        assert!(harness.state().app.error().is_none());
    }
}

fn osu_files(folder: &Path) -> usize {
    std::fs::read_dir(folder).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "osu")).count()
}

/// The starters write a file at once, so the line over them says which and where.
#[test]
fn the_starters_say_which_file_they_make_and_where() {
    for size in [vec2(1280.0, 720.0), vec2(1600.0, 900.0)] {
        let scratch = Scratch::new("list-starter-words");
        let songs = three(&scratch);
        let mut harness = list(&scratch, songs, vec![]);
        harness.set_size(size);
        click(&mut harness, "Song: Bravo");
        let line = harness.get_by_label_contains("creates [Hitsounds] in \"Bravo\"").rect();
        let starter = harness.get_by_label(open_song::STARTERS[0].1).rect();
        assert!(line.bottom() <= starter.top() && starter.top() - line.bottom() < 16.0, "{line:?} over {starter:?}");
        assert!(line.right() <= size.x);
    }
}

/// The dialog names the next free difficulty, makes nothing when it is closed, and after a click a
/// message has the name the file got.
#[test]
fn another_hitsound_difficulty_is_named_before_and_after() {
    let scratch = Scratch::new("list-starter-dialog");
    let songs = three(&scratch);
    let folder = songs.join("Alpha");
    let mut harness = list(&scratch, songs, vec![]);
    let dialog = |harness: &mut Harness<'_, Native>| {
        click(harness, "Song: Alpha");
        click(harness, open_song::CREATE);
        click(harness, "Create another hitsound diff…");
        harness.run_steps(20);
    };
    dialog(&mut harness);
    assert!(harness.query_by_label_contains("creates [Hitsounds 2] in \"Alpha\"").is_some());
    press(&mut harness, egui::Key::Escape);
    assert_eq!(osu_files(&folder), 2, "closing makes nothing");
    click(&mut harness, open_song::CREATE);
    // The choices are still unfolded.
    harness.run_steps(20);
    // Someone else takes the name meanwhile.
    difficulty(&folder, "Hitsounds 2", 3, 0);
    harness.get_by_label_contains(open_song::STARTERS[0].1).click();
    step_until(&mut harness, Duration::from_secs(30), |n| !n.app.is_busy() && n.app.document().is_some());
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Created [Hitsounds 3]").is_some());
    assert_eq!(osu_files(&folder), 4);
}

#[test]
fn a_starter_that_fails_says_so_and_stays_on_the_songs() {
    let scratch = Scratch::new("list-starter-fails");
    let songs = three(&scratch);
    let folder = songs.join("Bravo");
    let mut harness = list(&scratch, songs, vec![]);
    click(&mut harness, "Song: Bravo");
    std::fs::remove_dir_all(&folder).unwrap();
    harness.get_by_label(open_song::STARTERS[1].1).click();
    harness.run_steps(2);
    step_until(&mut harness, WAIT, |n| !n.app.is_busy());
    assert!(harness.state().app.error().is_some() && harness.state().app.document().is_none());
    assert!(harness.query_by_label_contains("Created [").is_none());
}

#[test]
fn the_setup_step_says_that_it_opens_the_practice_map() {
    for size in [vec2(1280.0, 720.0), vec2(1600.0, 900.0)] {
        let scratch = Scratch::new("list-practice-words");
        let songs = three(&scratch);
        let mut harness = list(&scratch, songs, vec![]);
        harness.set_size(size);
        harness.run_steps(3);
        assert_eq!(top_actions::PRACTICE, "Open practice map");
        assert!(has(&harness, top_actions::PRACTICE), "{size:?}");
        harness.get_by_label_contains("Setup ").click();
        harness.run_steps(3);
        harness.get_by_label_contains("First map: Open practice map").click();
        harness.run_steps(2);
        assert!(harness.state().start.practice_tried, "{size:?}");
    }
}

/// The index and the last object only tell about how long a song is.
#[test]
fn a_song_that_is_not_read_yet_has_a_guessed_length() {
    let scratch = Scratch::new("list-length");
    let songs = three(&scratch);
    let harness = list(&scratch, songs, vec![]);
    let texts: Vec<String> =
        harness.output().shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None }).collect();
    assert!(texts.iter().any(|t| t == "~0:22") && !texts.iter().any(|t| t == "0:22"), "{texts:?}");
}
