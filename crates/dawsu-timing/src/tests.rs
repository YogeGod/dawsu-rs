use super::*;
use std::cell::{Cell, RefCell};

const RATE: u32 = 8_000;

fn run(samples: &[f32], channels: usize, rate: u32) -> Result<Analysis, String> {
    analyze(samples, channels, rate, &|| false, &|_| {})
}

#[test]
fn a_line_knows_its_speed() {
    let line = Line::new(120.0, 400.0, 3);
    assert_eq!(line.bpm(), 150.0);
    assert_eq!(line, Line { time_ms: 120.0, beat_ms: 400.0, meter: 3, omit_first_bar: false });
}

#[test]
fn broken_sound_is_refused_with_a_reason() {
    assert!(run(&[], 1, RATE).unwrap_err().contains("no sound"));
    assert!(run(&[0.0; 4], 0, RATE).unwrap_err().contains("frames"));
    assert!(run(&[0.0; 5], 2, RATE).unwrap_err().contains("frames"));
    assert!(run(&[0.0; 4], 1, 7_999).unwrap_err().contains("7999"));
    assert!(run(&[0.0; 4], 1, 384_001).unwrap_err().contains("384001"));
    for broken in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(run(&[0.0, broken], 1, RATE).unwrap_err().contains("broken"));
    }
}

#[test]
fn stopping_is_not_a_refusal() {
    let sound = vec![0.0; RATE as usize];
    assert_eq!(analyze(&sound, 1, RATE, &|| true, &|_| {}).unwrap_err(), CANCELLED);
    // A stop that is reported only once still counts.
    let asked = Cell::new(0);
    let once = || {
        asked.set(asked.get() + 1);
        asked.get() == 2
    };
    assert_eq!(analyze(&sound, 1, RATE, &once, &|_| {}).unwrap_err(), CANCELLED);
}

#[test]
fn stopping_at_a_stage_boundary_does_not_report_completion() {
    let last = Cell::new(0.0);
    let result = analyze(&[0.0; 80], 1, RATE, &|| last.get() >= 0.8, &|done| last.set(done));
    assert_eq!(result.unwrap_err(), CANCELLED);
    assert_eq!(last.get(), 0.8);
}

#[test]
fn compact_lines_need_ordered_whole_times_and_a_playable_interval() {
    let first = Line::new(-1., 100. - 1e-7, 4);
    assert!(analysis::valid(&[first, Line::new(400., 2000., 3)]));
    assert!(!analysis::valid(&[]));
    for bad in [first, Line::new(0.5, 400., 4), Line::new(1., f64::NAN, 4), Line::new(1., 2001., 4), Line::new(1., 400., 0)] {
        assert!(!analysis::valid(&[first, bad]));
    }
}

#[test]
fn silence_and_a_single_sample_have_no_beat() {
    for frames in [1, 40, 1_600, RATE as usize * 8] {
        let seen = RefCell::new(Vec::new());
        let found = analyze(&vec![0.0; frames * 2], 2, RATE, &|| false, &|done| seen.borrow_mut().push(done)).unwrap();
        assert!(found.lines.is_empty() && found.pulse.is_empty() && found.margins.is_empty());
        let seen = seen.into_inner();
        assert!(seen.is_sorted() && seen.first() == Some(&0.0) && seen.last() == Some(&1.0), "{seen:?}");
    }
}
