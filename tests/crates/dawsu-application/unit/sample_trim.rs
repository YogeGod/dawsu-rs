use super::*;
use dawsu_test_support::Scratch;

fn hit(lead_frames: usize) -> Vec<f32> {
    let mut s = vec![0.0_f32; lead_frames];
    s.extend((0..2_000).map(|i| (i as f32 * 0.3).sin() * 0.8 * (-(i as f32) / 400.0).exp()));
    s
}

#[test]
fn the_lead_in_is_cut_up_to_the_hit() {
    // 48 kHz: 480 frames = 10 ms of silence; the first sound is frame 481 (sin(0) is 0).
    let s = hit(480);
    assert_eq!(lead_frames(&s, 1), 481);
    let stereo: Vec<f32> = s.iter().flat_map(|v| [*v, 0.0]).collect();
    assert_eq!(lead_frames(&stereo, 2), 481, "frames, not samples");
    assert_eq!(lead_frames(&hit(0), 1), 0, "no lead-in: nothing to cut");
    assert_eq!(lead_frames(&hit(3), 1), 0, "a few frames: on time");
    assert_eq!(lead_frames(&[0.0; 100], 1), 0, "silence stays as it is");
    let quiet = [vec![0.0; 480], (1..=960).map(|i| 0.005 * (i as f32 / 144.0).min(1.0)).collect()].concat();
    assert_eq!(lead_frames(&quiet, 1), 480, "a soft attack stays whole");
}

#[test]
fn a_late_sample_is_staged_as_a_trimmed_wav_and_an_on_time_one_is_not() {
    let scratch = Scratch::new("sample-trim");
    let late = scratch.path("pack/late kick.wav");
    std::fs::create_dir_all(late.parent().unwrap()).unwrap();
    std::fs::write(&late, encode_pcm16_wav(&hit(480), 48_000, 1).unwrap()).unwrap();
    let source_bytes = std::fs::read(&late).unwrap();
    let data = scratch.path("data");

    let staged = stage_trimmed(&data, &late).unwrap();
    assert!(staged.starts_with(data.join("trimmed")), "{}", staged.display());
    assert_eq!(staged.file_name().unwrap(), "late kick.wav");
    let clip = dawsu_audio::decode_with_cancel(&staged, &|| false).unwrap();
    let lead = clip.samples.iter().position(|v| v.abs() >= LEAD_SILENCE_LINEAR).unwrap();
    assert_eq!(lead, 0, "the hit now starts at once");
    assert_eq!(std::fs::read(&late).unwrap(), source_bytes, "the pack file never changes");
    assert_eq!(stage_trimmed(&data, &late).unwrap(), staged, "the same copy is reused");

    let on_time = scratch.path("pack/tight.wav");
    std::fs::write(&on_time, encode_pcm16_wav(&hit(0), 48_000, 1).unwrap()).unwrap();
    assert_eq!(stage_trimmed(&data, &on_time).unwrap(), on_time);
}

#[test]
fn the_setting_off_imports_the_original_and_a_staged_copy_is_known_without_a_decode() {
    let scratch = Scratch::new("sample-trim-off");
    let late = scratch.path("late.wav");
    std::fs::write(&late, encode_pcm16_wav(&hit(480), 48_000, 1).unwrap()).unwrap();
    let data = scratch.path("data");
    let mut app = crate::Application::with_data_root(data.clone());
    assert!(app.preferences().media_trim_to_attack, "on by default");
    let source = import_source(&app, late.clone(), false);
    assert!(source.trim);
    assert!(!import_source(&app, late.clone(), true).trim, "the map's own file is never cut");
    assert_eq!(staged_now(&data, &source), None, "not staged yet: a worker must decode it");

    let job = StageJob::start(data.clone(), vec![source.clone(), ImportSource { path: late.clone(), trim: false }]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let staged = loop {
        if let Some(staged) = job.try_take() {
            break staged;
        }
        assert!(std::time::Instant::now() < deadline, "the stage worker never answered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let trimmed = staged[0].clone().unwrap();
    assert_ne!(trimmed, late);
    assert_eq!(staged[1], Ok(late.clone()), "an uncut source comes back as it is, in order");
    assert_eq!(staged_now(&data, &source), Some(trimmed), "the staged copy is found with no decode");

    app.update_preferences(|p| p.media_trim_to_attack = false);
    let off = import_source(&app, late.clone(), false);
    assert_eq!(staged_now(&data, &off), Some(late));
}
