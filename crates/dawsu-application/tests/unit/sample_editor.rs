use super::*;
use crate::sample_checks::encode_pcm16_wav;
use crate::tests::{poll_until, until};
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SliderSound};
use std::path::PathBuf;
use std::time::Duration;

fn sine_wav(freq: f64, frames: usize, amp: f32) -> Vec<u8> {
    let samples: Vec<f32> = (0..frames).map(|i| (2.0 * std::f64::consts::PI * freq * i as f64 / 44_100.0).sin() as f32 * amp).collect();
    encode_pcm16_wav(&samples, 44_100, 1).unwrap()
}

pub(crate) fn open_test_map(name: &str) -> (dawsu_test_support::Scratch, Application, PathBuf) {
    let scratch = dawsu_test_support::Scratch::new(name);
    let map_dir = scratch.path("mapset");
    std::fs::create_dir_all(&map_dir).unwrap();
    let osu_path = map_dir.join("test.osu");
    std::fs::write(map_dir.join("normal-hitclap.wav"), sine_wav(440.0, 4410, 0.4)).unwrap();
    std::fs::write(map_dir.join("normal-sliderslide.wav"), sine_wav(220.0, 4410, 0.3)).unwrap();
    let osu = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle: Test\nArtist: A\nCreator: C\nVersion: Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
    std::fs::write(&osu_path, osu).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.open_now(crate::OpenSource::Map(osu_path.clone()));
    until(&mut app, "the map", |app| app.document().is_some() && !app.has_active_background_jobs());
    (scratch, app, osu_path)
}

fn wait_for_render(app: &mut Application) -> SampleEditorSnapshot {
    poll_until(app, "the render", |app| app.sample_editor_snapshot().is_some_and(|snap| !snap.rendering && snap.metrics.is_some()));
    app.sample_editor_snapshot().unwrap()
}

#[test]
fn ranking_checks_follow_pending_bounce_and_undo() {
    fn short_sample(checks: &mut crate::rc_audit::Checks, app: &Application) -> bool {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(report) = checks.poll(app)
                && !checks.checking()
            {
                return report.findings.iter().any(|row| row.message.contains("under 25 ms"));
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let (_scratch, mut app, path) = open_test_map("rc-bounce");
    let original = std::fs::read(&path).unwrap();
    let mut checks = crate::rc_audit::Checks::default();
    assert!(!short_sample(&mut checks, &app));
    let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).unwrap();
    app.open_sample_editor_for_lane(row).unwrap();
    wait_for_render(&mut app);
    app.sample_editor_set_recipe(SampleEditRecipe { trim_start_ms: 85.0, ..Default::default() }, true);
    wait_for_render(&mut app);
    app.sample_editor_bounce_replace_lane(false).unwrap();
    assert!(short_sample(&mut checks, &app));
    app.undo_with_layout().unwrap();
    assert!(!short_sample(&mut checks, &app));
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[test]
fn recipe_edits_do_not_bump_view_state_token_and_bounce_reverts_in_one_undo() {
    let (_scratch, mut app, _osu) = open_test_map("se-bounce-undo");
    let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
    let before_clip_len = app.clip_for_lane(&clap).unwrap().samples.len();

    let rev_before = app.editor_view.view_revision;
    app.open_sample_editor_for_lane(row).unwrap();
    let snap1 = wait_for_render(&mut app);
    assert!(snap1.can_replace_lane);
    assert_eq!(app.editor_view.view_revision, rev_before, "opening sample editor must not bump Application::view_revision");

    let rev1 = app.sample_editor_revision();
    app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 6.0, trim_start_ms: 10.0, ..Default::default() }, true);
    let snap2 = wait_for_render(&mut app);
    assert!(app.sample_editor_revision() > rev1);
    assert_eq!(app.editor_view.view_revision, rev_before, "recipe edits must not bump Application::view_revision");
    assert!(snap2.metrics.unwrap().frames < before_clip_len);

    // Bounce & Replace lane updates lane + audio; single Ctrl+Z Undo restores original lane.
    let replaced = app.sample_editor_bounce_replace_lane(false).unwrap();
    assert_ne!(replaced, clap);
    assert!(app.clip_for_lane(&replaced).unwrap().samples.len() < before_clip_len);

    app.undo_with_layout().unwrap();
    assert_eq!(app.clip_for_lane(&clap).unwrap().samples.len(), before_clip_len);
}

#[test]
fn a_drag_that_changes_nothing_keeps_redo() {
    let (_scratch, mut app, osu) = open_test_map("se-empty-drag");
    app.open_sample_editor_for_file(&osu.with_file_name("normal-hitclap.wav")).unwrap();
    app.sample_editor_set_recipe(SampleEditRecipe { gain_db: 4.0, ..Default::default() }, true);
    app.sample_editor_undo();
    let unchanged = app.sample_editor_snapshot().unwrap().recipe;
    assert_eq!(unchanged.gain_db, 0.0);
    app.sample_editor_push_undo_checkpoint(unchanged);
    assert!(!app.sample_editor_snapshot().unwrap().can_undo, "there is nothing to undo");
    app.sample_editor_redo();
    assert_eq!(app.sample_editor_snapshot().unwrap().recipe.gain_db, 4.0, "Redo brings the edit back");
}

#[test]
fn uses_clip_for_lane_even_when_skin_only_enabled_and_refuses_slider_body_replace() {
    let (_scratch, mut app, _osu) = open_test_map("se-skin-slider");
    app.set_skin_sounds_only(true);
    let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
    app.open_sample_editor_for_lane(row).unwrap();
    let snap = wait_for_render(&mut app);
    // Our synthetic normal-hitclap.wav is exactly 4410 frames @ 44.1 kHz (~100 ms).
    assert!((snap.source_duration_ms - 100.0).abs() < 2.0, "expected mapset clip_for_lane (100 ms), got {}", snap.source_duration_ms);

    // Slider body lane must open read-only for replace.
    let slider = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Slider(SliderSound::Slide), index: CustomIndex::new(1) };
    if let Some(srow) = app.document().unwrap().composer.lanes.iter().position(|l| l == &slider) {
        app.open_sample_editor_for_lane(srow).unwrap();
        let ssnap = wait_for_render(&mut app);
        assert!(!ssnap.can_replace_lane);
        assert!(app.sample_editor_bounce_replace_lane(false).is_err());
    }
}

#[test]
fn close_document_tears_down_sample_editor_and_save_wav_writes_valid_file() {
    let (scratch, mut app, _osu) = open_test_map("se-close-save");
    let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
    app.open_sample_editor_for_lane(row).unwrap();
    let _ = wait_for_render(&mut app);
    app.sample_editor_play_from(0.0);
    assert!(app.sample_editor_snapshot().unwrap().is_playing);

    let out_wav = scratch.path("exported_edit.wav");
    app.sample_editor_bounce_save_wav(&out_wav, false).unwrap();
    let decoded = dawsu_audio::decode(&out_wav).unwrap();
    assert_eq!(decoded.sample_rate, 44_100);
    assert!(!decoded.samples.is_empty());

    app.close_document();
    assert!(!app.sample_editor_is_open());
    assert_eq!(app.playback.listen_owner, ListenOwner::None);
}

#[test]
fn phase_d2_and_d3_render_without_bumping_view_revision_and_bounce_cleanly() {
    let (scratch, mut app, _osu) = open_test_map("se-d2-d3-app");
    let clap = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane");
    let rev_before = app.editor_view.view_revision;
    app.open_sample_editor_for_lane(row).unwrap();
    let _ = wait_for_render(&mut app);

    // Phase D2: pitch + EQ + compressor renders with positive GR and zero view_revision bump.
    let mut eq_bands = default_eq_bands();
    eq_bands[1].gain_db = 4.0;
    app.sample_editor_set_recipe(
        SampleEditRecipe {
            pitch_semitones: 5.0,
            eq_bands,
            comp_enabled: true,
            comp_threshold_db: -24.0,
            comp_ratio: 6.0,
            comp_attack_ms: 1.0,
            ..Default::default()
        },
        true,
    );
    let snap_d2 = wait_for_render(&mut app);
    assert!(snap_d2.metrics.unwrap().comp_peak_gr_db > 1.0);
    assert_eq!(app.editor_view.view_revision, rev_before);

    // Phase D3: load Layer B from disk, apply offset, verify waveform + bounce + clear.
    let layer_b_path = scratch.path("layer_b.wav");
    std::fs::write(&layer_b_path, sine_wav(880.0, 4410, 0.3)).unwrap();
    app.sample_editor_load_layer_b_file(&layer_b_path).unwrap();
    let snap_lb = wait_for_render(&mut app);
    assert_eq!(snap_lb.layer_b_label.as_deref(), Some("layer_b.wav"));
    assert!(!snap_lb.layer_b_waveform.columns.is_empty());
    assert_eq!(app.editor_view.view_revision, rev_before);

    let mut layered_recipe = snap_lb.recipe.clone();
    layered_recipe.layer_b.offset_ms = 25.0;
    app.sample_editor_set_recipe(layered_recipe, true);
    let snap_off = wait_for_render(&mut app);
    assert!(snap_off.metrics.unwrap().duration_ms > 120.0);

    let replaced = app.sample_editor_bounce_replace_lane(false).unwrap();
    assert_ne!(replaced, clap);
    app.sample_editor_clear_layer_b();
    let snap_cleared = wait_for_render(&mut app);
    assert!(snap_cleared.layer_b_label.is_none());
    assert!(snap_cleared.layer_b_waveform.columns.is_empty());
}

#[test]
fn leading_silence_says_nothing_to_trim_only_for_a_fast_onset() {
    let scratch = dawsu_test_support::Scratch::new("se-leading-silence-nothing");
    let fast = scratch.path("fast.wav");
    std::fs::write(&fast, sine_wav(440.0, 4410, 0.4)).unwrap();
    let mut late_samples = vec![0.0f32; 2205];
    late_samples.extend((0..4410).map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4));
    let late = scratch.path("late.wav");
    std::fs::write(&late, encode_pcm16_wav(&late_samples, 44_100, 1).unwrap()).unwrap();
    let mut app = Application::headless();

    app.open_sample_editor_for_file(&fast).unwrap();
    assert!(!wait_for_render(&mut app).leading_silence_trims_nothing, "the box is off: no message");
    app.sample_editor_set_recipe(SampleEditRecipe { remove_leading_silence: true, ..Default::default() }, true);
    assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "a fast onset trims nothing");

    app.open_sample_editor_for_file(&late).unwrap();
    wait_for_render(&mut app);
    app.sample_editor_set_recipe(SampleEditRecipe { remove_leading_silence: true, ..Default::default() }, true);
    let snap = wait_for_render(&mut app);
    assert!(snap.metrics.unwrap().trim_start_frame > 0, "50 ms of silence is trimmed");
    assert!(!snap.leading_silence_trims_nothing, "a trimmed start shows no message");
}

fn leading_on() -> SampleEditRecipe {
    SampleEditRecipe { remove_leading_silence: true, ..Default::default() }
}

#[test]
fn leading_silence_message_stays_off_for_a_silent_render() {
    let scratch = dawsu_test_support::Scratch::new("se-leading-silence-silent");
    let path = scratch.path("silent.wav");
    std::fs::write(&path, encode_pcm16_wav(&[0.0f32; 4410], 44_100, 1).unwrap()).unwrap();
    let mut app = Application::headless();
    app.open_sample_editor_for_file(&path).unwrap();
    wait_for_render(&mut app);
    app.sample_editor_set_recipe(leading_on(), true);
    let snap = wait_for_render(&mut app);
    assert!(snap.metrics.unwrap().is_silent, "a file of zeros renders silent");
    assert!(!snap.leading_silence_trims_nothing, "a silent render shows no message");
}

#[test]
fn leading_silence_message_waits_for_the_render_to_end() {
    let scratch = dawsu_test_support::Scratch::new("se-leading-silence-rendering");
    let path = scratch.path("fast.wav");
    std::fs::write(&path, sine_wav(440.0, 4410, 0.4)).unwrap();
    let mut app = Application::headless();
    app.open_sample_editor_for_file(&path).unwrap();
    wait_for_render(&mut app);
    app.sample_editor_set_recipe(leading_on(), true);
    // No poll yet: the render is still running and the metrics are from the box-off render.
    let snap = app.sample_editor_snapshot().unwrap();
    assert!(snap.rendering && snap.metrics.is_some());
    assert!(!snap.leading_silence_trims_nothing, "a running render shows no message");
    assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "the finished render shows it");
}

#[test]
fn leading_silence_message_stays_off_after_a_render_error() {
    let scratch = dawsu_test_support::Scratch::new("se-leading-silence-error");
    let path = scratch.path("long.wav");
    // 16 s: stretched x4 it is over the 60 s maximum, so the render fails.
    std::fs::write(&path, sine_wav(440.0, 44_100 * 16, 0.4)).unwrap();
    let mut app = Application::headless();
    app.open_sample_editor_for_file(&path).unwrap();
    wait_for_render(&mut app);
    app.sample_editor_set_recipe(leading_on(), true);
    assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "a fast onset trims nothing");
    app.sample_editor_set_recipe(SampleEditRecipe { time_stretch: 4.0, ..leading_on() }, true);
    let snap = wait_for_render(&mut app);
    assert!(snap.error.is_some(), "the x4 stretch fails");
    assert!(!snap.leading_silence_trims_nothing, "a render error shows no message");
}

#[test]
fn leading_silence_message_shows_for_a_peak_between_minus_90_and_minus_60_db() {
    let scratch = dawsu_test_support::Scratch::new("se-leading-silence-quiet");
    let path = scratch.path("quiet.wav");
    // About -75 dB: not silent (-90 dB), but under the -60 dB onset level, so nothing is trimmed.
    std::fs::write(&path, sine_wav(440.0, 4410, 10f32.powf(-75.0 / 20.0))).unwrap();
    let mut app = Application::headless();
    app.open_sample_editor_for_file(&path).unwrap();
    wait_for_render(&mut app);
    app.sample_editor_set_recipe(leading_on(), true);
    let snap = wait_for_render(&mut app);
    let metrics = snap.metrics.unwrap();
    assert!(!metrics.is_silent, "-75 dB is not silent: {}", metrics.sample_peak_db);
    assert_eq!(metrics.trim_start_frame, 0, "no sample reaches the onset level");
    assert!(snap.leading_silence_trims_nothing, "a quiet sample with no onset trims nothing: the message shows");
}

#[test]
fn leading_silence_message_follows_a_manual_start_above_0() {
    let scratch = dawsu_test_support::Scratch::new("se-leading-silence-manual-start");
    let tone = |i: usize| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4;
    // 20 ms of silence, then a tone: a manual start of 30 ms is past it, one of 10 ms is not.
    let mut samples = vec![0.0f32; 882];
    samples.extend((0..4410).map(tone));
    let path = scratch.path("late.wav");
    std::fs::write(&path, encode_pcm16_wav(&samples, 44_100, 1).unwrap()).unwrap();
    let mut app = Application::headless();
    app.open_sample_editor_for_file(&path).unwrap();
    wait_for_render(&mut app);

    let leading =
        |trim_start_ms: f32, zero_cross_snap: bool| SampleEditRecipe { remove_leading_silence: true, trim_start_ms, zero_cross_snap, ..Default::default() };
    app.sample_editor_set_recipe(leading(30.0, false), true);
    assert!(wait_for_render(&mut app).leading_silence_trims_nothing, "snap off, start past the onset: nothing to trim");
    app.sample_editor_set_recipe(leading(10.0, false), true);
    assert!(!wait_for_render(&mut app).leading_silence_trims_nothing, "snap off, start before the onset: the silence is trimmed");
    app.sample_editor_set_recipe(leading(30.0, true), true);
    assert!(!wait_for_render(&mut app).leading_silence_trims_nothing, "snap on, start above 0: unclear, so no message");
}

#[test]
fn live_fx_updates_loop_playback_and_map_playback_without_mutating_persisted_lane_clip() {
    let (_scratch, mut app, _) = open_test_map("se-live-fx-loop-and-map");
    let clap = app
        .document()
        .unwrap()
        .composer
        .hitsounds()
        .moment(dawsu_hitsounding::MomentId(0))
        .hits()
        .find(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
        .expect("clap hit on moment 0")
        .clone();
    let clap_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &clap).expect("clap lane row");
    let original_len = app.clip_for_lane(&clap).unwrap().samples.len();

    app.open_sample_editor_for_lane(clap_row).unwrap();
    wait_for_render(&mut app);

    // 1. Start looped audition and change time_stretch -> looping playback hot-swaps to the new duration.
    app.sample_editor_set_looping(true);
    app.sample_editor_play_from(0.0);
    let initial_dur = app.editor_view.sample_editor.headless_playback.expect("headless loop active").2;
    assert!(app.editor_view.sample_editor.headless_playback.unwrap().3, "loop flag active");

    app.sample_editor_set_recipe(SampleEditRecipe { time_stretch: 2.0, ..Default::default() }, true);
    wait_for_render(&mut app);

    let updated = app.editor_view.sample_editor.headless_playback.expect("loop playback stays active after FX render");
    assert!(updated.3, "loop remains active");
    assert!(updated.2 > initial_dur * 1.8, "looping playback hot-swapped to 2x stretched clip: {initial_dur} -> {}", updated.2);

    // 2. Map playback (`playback_clip` / `scheduled_sounds`) and lane audition hear the live edited clip.
    let live_playback_len = app.listen_clip_for_lane(&clap).unwrap().samples.len();
    assert!(live_playback_len > original_len * 18 / 10, "live lane playback uses edited clip");
    let scheduled_clap_len =
        app.scheduled_sounds(app.document().unwrap()).into_iter().find(|s| s.clip.samples.len() == live_playback_len).map(|s| s.clip.samples.len());
    assert_eq!(scheduled_clap_len, Some(live_playback_len), "map playback schedule uses live edited clip");

    // Persisted clip used by Save/Export/Bounce is completely untouched.
    assert_eq!(app.clip_for_lane(&clap).unwrap().samples.len(), original_len);

    // 3. Toggling A/B Original switches map playback back to the original clip immediately.
    app.sample_editor_set_ab_original(true);
    assert_eq!(app.listen_clip_for_lane(&clap).unwrap().samples.len(), original_len);
    app.sample_editor_set_ab_original(false);
    assert_eq!(app.listen_clip_for_lane(&clap).unwrap().samples.len(), live_playback_len);

    // 4. Closing Sample Editor without bouncing reverts map playback to the original clip.
    app.close_sample_editor();
    assert_eq!(app.listen_clip_for_lane(&clap).unwrap().samples.len(), original_len);
}
