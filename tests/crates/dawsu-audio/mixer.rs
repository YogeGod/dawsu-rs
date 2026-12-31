use dawsu_audio::{AudioClip, FxStripSpec, Mixer, MixerFxGraph, STRIP_DRY, STRIP_HITSOUNDS, STRIP_MASTER, STRIP_SONG, ScheduledSound, Shape};
use std::sync::Arc;

fn clip(samples: Vec<f32>) -> Arc<AudioClip> {
    Arc::new(AudioClip { samples, channels: 1, sample_rate: 1000 })
}
#[test]
fn audio_clock_pause_seek_and_a_cue_use_output_frames() {
    let mut m = Mixer::new(1000);
    m.song = Some(clip(vec![0.2; 20]));
    m.cues = vec![ScheduledSound { at_ms: 2.0, end_ms: None, clip: clip(vec![0.3, 0.4]), gain: 1.0, strip_id: 0, shape: Default::default() }];
    m.playing = true;
    let mut output = [0.0; 4];
    m.render(&mut output, 1);
    assert_eq!(output, [0.2, 0.2, 0.5, 0.6]);
    assert_eq!(m.position_ms, 4.0);
    m.playing = false;
    m.render(&mut output, 1);
    assert_eq!(output, [0.0; 4]);
    assert_eq!(m.position_ms, 4.0);
    m.seek(2.0);
    m.playing = true;
    m.render(&mut output[..1], 1);
    assert_eq!(output[0], 0.5);
}
#[test]
fn final_output_is_bounded_and_loop_restarts_cues() {
    let mut m = Mixer::new(1000);
    m.song = Some(clip(vec![2.0; 10]));
    m.cycle = Some((0.0, 2.0));
    m.playing = true;
    let mut output = [0.0; 5];
    m.render(&mut output, 1);
    assert!(output.iter().all(|x| *x <= 1.0 && *x >= -1.0));
    assert_eq!(m.position_ms, 1.0);
}
#[test]
fn seeking_into_overlapping_and_looped_samples_reconstructs_active_audio() {
    let mut m = Mixer::new(1000);
    m.cues = vec![
        ScheduledSound { at_ms: 0.0, end_ms: None, clip: clip(vec![0.1; 10]), gain: 1.0, strip_id: 0, shape: Default::default() },
        ScheduledSound { at_ms: 2.0, end_ms: Some(8.0), clip: clip(vec![0.2, 0.3]), gain: 1.0, strip_id: 0, shape: Default::default() },
    ];
    m.seek(5.0);
    m.playing = true;
    let mut output = [0.0; 5];
    m.render(&mut output, 1);
    for (a, b) in output.iter().zip([0.4, 0.3, 0.4, 0.1, 0.1]) {
        assert!((a - b).abs() < 1e-6);
    }
}

#[test]
fn a_cut_stops_a_sound_and_the_sides_have_their_own_gain() {
    let shape = Shape { sides: [1.0, 0.6], cut_ms: Some(3.0), choke_frames: None };
    let cue = |end_ms| ScheduledSound { at_ms: 1.0, end_ms, clip: clip(vec![0.5; 10]), gain: 1.0, strip_id: 0, shape };
    let render = |cue: ScheduledSound, from: f64, frames: usize, channels: usize| {
        let mut m = Mixer::new(1000);
        m.cues = vec![cue];
        m.seek(from);
        m.playing = true;
        let mut output = vec![0.0; frames * channels];
        m.render(&mut output, channels);
        output
    };
    // The effects path plays the same.
    let with_effects = |cue: ScheduledSound, frames: usize, channels: usize| {
        let strip = |id, outputs| FxStripSpec { id, inserts: vec![], outputs };
        let strips = vec![
            strip(STRIP_DRY, vec![(STRIP_HITSOUNDS, 1.0)]),
            strip(STRIP_HITSOUNDS, vec![(STRIP_MASTER, 1.0)]),
            strip(STRIP_SONG, vec![(STRIP_MASTER, 1.0)]),
            strip(STRIP_MASTER, vec![]),
        ];
        let mut m = Mixer::new(1000);
        m.set_fx_graph(Some(Box::new(MixerFxGraph::new(1000, strips).unwrap())));
        m.cues = vec![cue];
        m.playing = true;
        let mut output = vec![0.0; frames * channels];
        m.render(&mut output, channels);
        output
    };
    let near = |a: Vec<f32>, b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(near(render(cue(None), 0.0, 5, 2), &[0.0, 0.0, 0.5, 0.3, 0.5, 0.3, 0.0, 0.0, 0.0, 0.0]));
    assert!(near(render(cue(None), 2.0, 2, 2), &[0.5, 0.3, 0.0, 0.0]), "a start in the middle of it");
    assert!(near(render(cue(None), 4.0, 2, 2), &[0.0; 4]), "a start after the cut");
    assert!(near(render(cue(None), 0.0, 4, 1), &[0.0, 0.4, 0.4, 0.0]), "one speaker plays the mean of both sides");
    assert!(near(render(cue(Some(5.0)), 0.0, 6, 1), &[0.0, 0.4, 0.4, 0.4, 0.4, 0.0]), "a slide has an end of its own");
    assert!(near(with_effects(cue(None), 5, 2), &[0.0, 0.0, 0.5, 0.3, 0.5, 0.3, 0.0, 0.0, 0.0, 0.0]));
    assert!(near(with_effects(cue(None), 4, 1), &[0.0, 0.4, 0.4, 0.0]));
}
