use super::*;
use dawsu_test_support::Scratch;

fn finished(app: &mut Application) -> Result<DownloadedSoundFont, String> {
    loop {
        if let Some(result) = app.take_free_soundfont() {
            return result;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn a_free_instrument_is_there_after_its_download_and_a_failed_one_is_not() {
    let scratch = Scratch::new("free-soundfont");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let font = &FREE_SOUNDFONTS[1];
    assert_eq!(app.free_soundfont_file(font), None);
    assert!(app.download_free_soundfont(FREE_SOUNDFONTS.len(), 7).is_err(), "there is no such SoundFont");

    app.fetch_free_soundfont(1, 7, |_, _, _, _| Err("no internet".into())).unwrap();
    assert_eq!(finished(&mut app), Err("Glass bells: no internet".into()));
    assert_eq!(app.free_soundfont_file(font), None);

    let (go, wait) = mpsc::channel::<()>();
    app.fetch_free_soundfont(1, 7, move |font, folder, got, _| {
        got.store(font.size / 2, Ordering::Relaxed);
        wait.recv().unwrap();
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("Glass-20191227.sfz"), "<region> sample=a.flac").map_err(|e| e.to_string())
    })
    .unwrap();
    assert!(app.download_free_soundfont(0, 7).is_err(), "one download at a time");
    while app.free_soundfont_progress().is_some_and(|(_, part)| part == 0.0) {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(app.free_soundfont_progress().is_some_and(|(font, part)| font == 1 && (part - 0.5).abs() < 0.01));
    go.send(()).unwrap();
    let done = finished(&mut app).unwrap();
    assert_eq!(app.free_soundfont_file(font), Some(done.path));
    assert_eq!(done.track, None, "no map is open to load it in");
    assert_eq!(app.free_soundfont_progress(), None);
}

#[test]
fn a_cancelled_download_says_nothing_more() {
    let scratch = Scratch::new("free-soundfont-cancel");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let (told, stopped) = mpsc::channel();
    app.fetch_free_soundfont(0, 1, move |_, _, _, cancel| {
        while !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        told.send(()).unwrap();
        Err("Cancelled".into())
    })
    .unwrap();
    app.cancel_free_soundfont();
    stopped.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(app.take_free_soundfont(), None);
    assert!(app.error().is_none());
}

/// Run by hand before a release: the real files, played by dawsu!'s own sampler.
#[test]
#[ignore = "downloads 50 MB from GitHub"]
fn the_free_instruments_download_and_play() {
    let scratch = Scratch::new("free-soundfont-real");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    for (index, font) in FREE_SOUNDFONTS.iter().enumerate() {
        app.download_free_soundfont(index, 1).unwrap();
        let path = finished(&mut app).unwrap().path;
        let summary = app.inspect_soundfont_file(&path).unwrap();
        let instrument = dawsu_audio_instruments::SampleInstrument::load(&path).unwrap();
        let (low, high) = (summary.key_low.unwrap(), summary.key_high.unwrap());
        for pitch in [low, low.midpoint(high), high] {
            let sound = crate::keysound_session::render_soundfont_chord(&instrument, 0, &[pitch], 100, 400.0, 44_100, &mut Default::default()).unwrap();
            let peak = sound.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            eprintln!("{}: {} regions, key {pitch} peaks at {peak:.2}", font.name, summary.region_count);
            assert!(peak > 0.01 && peak <= 2.0, "{}: key {pitch} peaks at {peak}", font.name);
        }
    }
}

#[test]
fn every_free_instrument_has_one_fixed_address() {
    for font in &FREE_SOUNDFONTS {
        assert!(font.url().starts_with("https://github.com/freepats/") && font.url().contains("/download/v1.0.0/"), "{}", font.url());
        assert!(font.sha256.len() == 64 && font.sha256.bytes().all(|b| b.is_ascii_hexdigit()) && font.size > 1_000_000);
    }
}
