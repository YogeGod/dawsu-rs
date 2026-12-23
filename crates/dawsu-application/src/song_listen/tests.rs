use super::*;
use crate::Preferences;
use dawsu_test_support::Scratch;
use std::time::Duration;

/// A mapset folder with one difficulty and, unless `song` is empty, a quiet WAV of `seconds`.
fn mapset(scratch: &Scratch, name: &str, song: &str, seconds: u32, preview: &str) -> PathBuf {
    let folder = scratch.path("Songs").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    if !song.is_empty() {
        write_song(&folder.join("audio.wav"), seconds);
    }
    let map = folder.join("A - S (m) [Hard].osu");
    let audio = if song.is_empty() { String::new() } else { format!("AudioFilename: {song}\n") };
    std::fs::write(&map, format!("osu file format v14\n\n[General]\n{audio}{preview}Mode: 0\n\n[Metadata]\nVersion:Hard\n\n[HitObjects]\n")).unwrap();
    map
}

/// 8 kHz mono, a click each second.
fn write_song(path: &Path, seconds: u32) {
    let (rate, frames) = (8_000u32, 8_000 * seconds);
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + frames * 2).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((frames * 2).to_le_bytes());
    wav.extend((0..frames).flat_map(|i| (if i % rate < 40 { 20_000i16 } else { 0 }).to_le_bytes()));
    std::fs::write(path, wav).unwrap();
}

fn app(scratch: &Scratch) -> Application {
    Application::create(Preferences::default(), false, None, None, false, scratch.path("data"))
}

fn until(app: &mut Application, what: &str, mut done: impl FnMut(&Application) -> bool) {
    for _ in 0..5000 {
        app.poll();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn listening_starts_at_the_preview_point_and_leaving_frees_the_song() {
    let scratch = Scratch::new("song-listen");
    let map = mapset(&scratch, "Set", "audio.wav", 10, "PreviewTime: 3000\n");
    let mut app = app(&scratch);
    app.show_listed_song(Some(&map));
    assert!(app.listed_song().loading && app.has_active_background_jobs(), "read on a worker");
    app.toggle_listed_song();
    assert!(app.listed_song().listening && app.listed_song().position_ms.is_none(), "it starts once it is read");
    until(&mut app, "the song", |a| a.is_listed_song_playing());
    let view = app.listed_song();
    let song = view.song.unwrap();
    assert!((song.duration_ms - 10_000.0).abs() < 50.0 && song.preview_ms == 3000.0, "{} {}", song.duration_ms, song.preview_ms);
    assert!(!song.bins.is_empty() && !song.levels.levels.is_empty(), "with its waveform");
    assert!((3000.0..5000.0).contains(&view.position_ms.unwrap()), "{:?}", view.position_ms);
    let clip = Arc::downgrade(&app.playback.song_listen.read.as_ref().unwrap().clip);
    // The same song again, in another frame: nothing starts over.
    app.show_listed_song(Some(&map));
    assert!(app.is_listed_song_playing());
    app.show_listed_song(None);
    assert!(!app.is_listed_song_playing() && app.listed_song().song.is_none());
    assert!(clip.upgrade().is_none(), "the song left the memory");
}

#[test]
fn listen_stops_and_starts_and_ends_with_the_song() {
    let scratch = Scratch::new("song-listen-toggle");
    let map = mapset(&scratch, "Set", "audio.wav", 10, "PreviewTime: 1000\n");
    let mut app = app(&scratch);
    app.show_listed_song(Some(&map));
    until(&mut app, "the song", |a| !a.listed_song().loading);
    assert!(!app.listed_song().listening, "nobody asked to hear it");
    app.toggle_listed_song();
    assert!(app.is_listed_song_playing());
    app.toggle_listed_song();
    assert!(!app.listed_song().listening && app.listed_song().song.is_some());
    // From a click on the waveform near the end: it plays to the end and stops there.
    app.play_listed_song(9_900.0);
    assert!(app.is_listed_song_playing());
    until(&mut app, "the end", |a| !a.listed_song().listening);
}

#[test]
fn another_song_takes_over_and_only_one_is_in_memory() {
    let scratch = Scratch::new("song-listen-next");
    let maps = ["One", "Two", "Three"].map(|name| mapset(&scratch, name, "audio.wav", 4, "PreviewTime: 500\n"));
    let mut app = app(&scratch);
    app.show_listed_song(Some(&maps[0]));
    app.toggle_listed_song();
    until(&mut app, "the first song", |a| a.is_listed_song_playing());
    let first = Arc::downgrade(&app.playback.song_listen.read.as_ref().unwrap().clip);
    app.show_listed_song(Some(&maps[1]));
    assert!(!app.is_listed_song_playing() && app.listed_song().listening, "it waits for the next song");
    assert!(first.upgrade().is_none(), "the first song left the memory");
    app.show_listed_song(Some(&maps[2]));
    until(&mut app, "the third song", |a| a.is_listed_song_playing());
    assert_eq!(app.playback.song_listen.folder, maps[2].parent().map(path_key));
}

#[test]
fn without_a_preview_point_it_starts_at_two_fifths() {
    assert_eq!(preview_start(Some(-1.0), 10_000.0), 4_000.0);
    assert_eq!(preview_start(None, 10_000.0), 4_000.0);
    assert_eq!(preview_start(Some(20_000.0), 10_000.0), 4_000.0, "past the end");
    assert_eq!(preview_start(Some(f64::NAN), 10_000.0), 4_000.0);
    assert_eq!(preview_start(Some(0.0), 10_000.0), 0.0);
}

#[test]
fn a_song_outside_the_folder_or_missing_says_why() {
    let scratch = Scratch::new("song-listen-outside");
    std::fs::create_dir_all(scratch.path("Songs")).unwrap();
    write_song(&scratch.path("Songs/secret.wav"), 1);
    let mut app = app(&scratch);
    for (name, song, words) in [
        ("Outside", "../secret.wav", "is not in the mapset's folder"),
        ("Missing", "gone.mp3", "is not in the mapset's folder"),
        ("None", "", "names no song file"),
    ] {
        let map = mapset(&scratch, name, song, 1, "");
        app.show_listed_song(Some(&map));
        app.toggle_listed_song();
        until(&mut app, "the answer", |a| !a.listed_song().loading);
        let view = app.listed_song();
        assert!(view.error.is_some_and(|e| e.contains(words)), "{name}: {:?}", view.error);
        assert!(!view.listening && view.song.is_none(), "{name}");
    }
}

#[test]
fn the_open_maps_song_is_not_read_twice() {
    let scratch = Scratch::new("song-listen-open");
    let map = mapset(&scratch, "Set", "audio.wav", 4, "PreviewTime: 500\n");
    let clip = dawsu_audio::decode(&map.with_file_name("audio.wav")).unwrap();
    // The open map's folder has the Windows `\\?\` prefix; the list's has not.
    let open = (map.parent().unwrap().canonicalize().unwrap(), "audio.wav".to_string(), Arc::clone(&clip));
    let read = read(&map, Some(open), &AtomicBool::new(false)).unwrap();
    assert!(Arc::ptr_eq(&read.clip, &clip) && !read.song.bins.is_empty(), "the same clip, with a waveform of its own");
}
