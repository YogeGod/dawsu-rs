use super::*;
use std::fs;

const MAP: &str = include_str!("../../tests/project-fixture.osu");

#[test]
fn review406_r4_sample_rate_follows_the_map_history_only() {
    let s = Scratch::new("match-samples-keysounds");
    let (mut app, _) = open_text(&s, "hard.osu", MAP);
    app.set_samples_match_playback_rate(true);
    app.set_keysounds_playback(true);
    assert!(!app.can_edit_sample_rate());
    app.set_samples_match_playback_rate(false);
    assert!(app.samples_match_playback_rate());
    app.set_keysounds_playback(false);
    assert!(app.can_edit_sample_rate());
    app.command("undo");
    assert!(!app.samples_match_playback_rate() && !app.has_dirty_beatmap());
}

#[test]
fn sample_rate_matching_save_reopen_undo_and_switch() {
    let s = Scratch::new("match-samples-save");
    let other = s.path("easy.osu");
    let other_bytes = MAP.replace("Version:Hard", "Version:Easy");
    fs::write(&other, &other_bytes).unwrap();
    let text = MAP.replace("\r\n", "\n");
    let (mut app, path) = open_text(&s, "hard.osu", &text);
    let saved = text.replace("Mode:0", "Mode:0\nSamplesMatchPlaybackRate: 1");
    let save = |app: &mut Application| save_through_summary(app, s.path("backups"));
    assert!(!app.samples_match_playback_rate());
    app.set_speed(0.5);
    app.seek(1250.);
    app.set_samples_match_playback_rate(true);
    assert_eq!((app.playback_speed(), app.position_ms()), (0.5, 1250.));
    assert_eq!(fs::read(&path).unwrap(), text.as_bytes());
    save(&mut app);
    assert_eq!(fs::read(&path).unwrap(), saved.as_bytes());
    assert!(!app.is_dirty());
    save(&mut app);
    assert_eq!(fs::read(&path).unwrap(), saved.as_bytes());
    app.command("undo");
    assert!(app.is_dirty() && !app.samples_match_playback_rate());
    save(&mut app);
    assert_ne!(Document::read(&path).unwrap().file.general("SamplesMatchPlaybackRate").as_deref(), Some("1"));
    app.command("redo");
    assert!(app.is_dirty() && app.samples_match_playback_rate());
    save(&mut app);
    assert_eq!(fs::read(&other).unwrap(), other_bytes.as_bytes());
    drop(app);
    let mut restarted = Application::headless_with_projects(s.path("data"));
    open(&mut restarted, &path);
    assert!(restarted.samples_match_playback_rate() && !restarted.is_dirty());
    open(&mut restarted, &other);
    assert!(!restarted.samples_match_playback_rate() && !restarted.is_dirty());
}

#[test]
fn sample_rate_matching_is_one_edit_and_preserves_existing_line_spacing() {
    let s = Scratch::new("match-samples-disable");
    let text = MAP.replace("\r\n", "\n").replace("Mode:0", "Mode:0\nSamplesMatchPlaybackRate: 0\nSamplesMatchPlaybackRate:   1").replace('\n', "\r\n");
    let (mut app, path) = open_text(&s, "hard.osu", &text);
    assert!(app.samples_match_playback_rate());
    app.set_samples_match_playback_rate(true);
    assert!(!app.is_dirty());
    app.set_samples_match_playback_rate(false);
    app.set_samples_match_playback_rate(false);
    assert!(app.has_dirty_beatmap());
    app.command("undo");
    assert!(app.samples_match_playback_rate() && !app.is_dirty());
    app.command("redo");
    save_through_summary(&mut app, s.path("backups"));
    assert_eq!(fs::read_to_string(path).unwrap(), text.replace("Rate:   1", "Rate:   0"));
}

#[test]
fn sample_rate_matching_honours_lazer_integer_values_without_reformatting_them() {
    // The pinned LegacyBeatmapDecoder compares the parsed integer to 1.
    for (value, enabled) in [("01", true), ("+1", true), ("2", false), ("true", false)] {
        let s = Scratch::new("match-samples-integer");
        let text = MAP.replace("\r\n", "\n").replace("Mode:0", &format!("Mode:0\nSamplesMatchPlaybackRate: {value}"));
        let (mut app, path) = open_text(&s, "hard.osu", &text);
        assert_eq!(app.samples_match_playback_rate(), enabled, "{value}");
        save_through_summary(&mut app, s.path("backups"));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        app.set_samples_match_playback_rate(!enabled);
        save_through_summary(&mut app, s.path("backups"));
        let updated = Document::read(&path).unwrap();
        assert_eq!(updated.composer.hitsounds().samples_match_playback_rate(), !enabled);
    }
}

#[test]
fn sample_rate_matching_solo_hears_the_closed_setting_without_editing_it() {
    let s = Scratch::new("match-samples-solo");
    let other = s.path("easy.osu");
    let bytes = MAP.replace("Version:Hard", "Version:Easy").replace("Mode:0", "Mode:0\nSamplesMatchPlaybackRate: 1");
    fs::write(&other, &bytes).unwrap();
    let (mut app, _) = open_text(&s, "hard.osu", MAP);
    app.request_mapset_overview(true, None);
    until(&mut app, "solo rows", |a| !a.mapset_overview_in_flight() && a.mapset_overview().rows.len() == 2);
    app.set_overview_solo(Some(other.clone())).unwrap();
    until(&mut app, "solo cues", |a| !a.jobs.async_jobs.mapset_overview.playback.job_running());
    assert!(app.samples_match_playback_rate() && !app.can_edit_sample_rate());
    app.set_samples_match_playback_rate(false);
    assert!(app.samples_match_playback_rate() && !app.is_dirty());
    app.set_overview_solo(None).unwrap();
    assert!(!app.samples_match_playback_rate() && app.can_edit_sample_rate());
    assert_eq!(fs::read_to_string(other).unwrap(), bytes);
}

#[test]
fn sample_rate_matching_copy_keeps_the_target_setting() {
    let s = Scratch::new("match-samples-target");
    let none = MAP.replace("Version:Hard", "Version:Easy");
    let source = MAP.replace("Mode:0", "Mode:0\nSamplesMatchPlaybackRate: 1");
    let (app, _) = open_text(&s, "hard.osu", &source);
    let target = s.path("easy.osu");
    fs::write(&target, none.replace("1000,1,8,", "1000,1,0,")).unwrap();
    let plan = output::copy(&output::Source::from_document(app.document().unwrap()), std::slice::from_ref(&target), &Default::default(), &|| false).unwrap();
    plan.apply(&s.path("backups"), &|| false).unwrap();
    assert!(fs::read_to_string(&target).unwrap().contains("1000,1,8,"));
    assert_eq!(Document::read(&target).unwrap().file.general("SamplesMatchPlaybackRate"), None);
}
