use super::*;

fn note(start_ms: f64, end_ms: f64, pitch: u8, velocity: u8) -> KeysoundNote {
    KeysoundNote::new(start_ms, end_ms, pitch, velocity)
}

#[test]
fn quantize_notes_snaps_start_and_preserves_duration() {
    let notes = vec![note(112.0, 312.0, 60, 100), note(240.0, 340.0, 62, 100)];
    let full = quantize_notes(&notes, None, 125.0, 0.0, 1.0);
    assert!((full[0].start_ms - 125.0).abs() < 1e-6);
    assert!((full[0].end_ms - 325.0).abs() < 1e-6);
    assert!((full[1].start_ms - 250.0).abs() < 1e-6);
    assert!((full[1].end_ms - 350.0).abs() < 1e-6);

    // Partial strength (50%) on index 0 only.
    let half = quantize_notes(&notes, Some(&[0]), 125.0, 0.0, 0.5);
    assert!((half[0].start_ms - 118.5).abs() < 1e-6);
    assert_eq!(half[1], notes[1]);
}

#[test]
fn transpose_notes_shifts_and_clamps_to_midi_bounds() {
    let notes = vec![note(0.0, 100.0, 60, 100), note(100.0, 200.0, 125, 100), note(200.0, 300.0, 2, 100)];
    let up = transpose_notes(&notes, None, 12);
    assert_eq!(up[0].pitch, 72);
    assert_eq!(up[1].pitch, 127);

    let down = transpose_notes(&notes, Some(&[2]), -12);
    assert_eq!(down[0].pitch, 60);
    assert_eq!(down[2].pitch, 0);
}

#[test]
fn trim_overlaps_shortens_overlapping_same_pitch_only() {
    let notes = vec![note(0.0, 400.0, 60, 100), note(200.0, 500.0, 60, 100), note(100.0, 450.0, 64, 100)];
    let trimmed = trim_overlaps(&notes);
    assert_eq!(trimmed.len(), 3);
    let c4_first = trimmed.iter().find(|n| n.pitch == 60 && n.start_ms == 0.0).unwrap();
    assert_eq!(c4_first.end_ms, 200.0);
    let e4 = trimmed.iter().find(|n| n.pitch == 64).unwrap();
    assert_eq!(e4.end_ms, 450.0);
}

#[test]
fn set_velocity_clamps_and_targets_selection() {
    let notes = vec![note(0.0, 100.0, 60, 80), note(100.0, 200.0, 62, 80)];
    let edited = set_velocity(&notes, Some(&[0]), 0);
    assert_eq!(edited[0].velocity, 1);
    assert_eq!(edited[1].velocity, 80);

    let all_max = set_velocity(&notes, None, 200);
    assert_eq!(all_max[0].velocity, 127);
    assert_eq!(all_max[1].velocity, 127);
}

#[test]
fn strum_notes_offsets_chords_and_preserves_durations() {
    let notes = vec![
        note(100.0, 300.0, 60, 100),
        note(102.0, 302.0, 64, 100),
        note(104.0, 304.0, 67, 100),
        note(500.0, 700.0, 60, 100),
        note(500.0, 700.0, 67, 100),
        note(900.0, 1000.0, 72, 100), // single note untouched
    ];
    let up = strum_notes(&notes, None, 15.0, StrumDirection::Up, 10.0);
    assert_eq!(up[0].start_ms, 100.0);
    assert_eq!(up[0].pitch, 60);
    assert_eq!(up[1].start_ms, 115.0);
    assert_eq!(up[1].pitch, 64);
    assert_eq!(up[1].duration_ms(), 200.0);
    assert_eq!(up[2].start_ms, 130.0);
    assert_eq!(up[2].pitch, 67);
    assert_eq!(up[5].start_ms, 900.0);

    let alt = strum_notes(&notes, None, 10.0, StrumDirection::Alternate, 10.0);
    // Second chord alternates to Down (pitch 67 first at 500, pitch 60 second at 510).
    let second_chord: Vec<_> = alt.iter().filter(|n| n.start_ms >= 500.0 && n.start_ms < 600.0).collect();
    assert_eq!(second_chord[0].pitch, 67);
    assert_eq!(second_chord[0].start_ms, 500.0);
    assert_eq!(second_chord[1].pitch, 60);
    assert_eq!(second_chord[1].start_ms, 510.0);
}

#[test]
fn humanise_notes_is_deterministic_bounded_and_preserves_duration() {
    let notes = vec![note(10.0, 210.0, 60, 100), note(200.0, 400.0, 64, 5), note(400.0, 600.0, 67, 125)];
    let h1 = humanise_notes(&notes, None, 20.0, 15, 42);
    let h2 = humanise_notes(&notes, None, 20.0, 15, 42);
    assert_eq!(h1, h2);
    for orig in &notes {
        let matching = h1.iter().find(|n| n.pitch == orig.pitch).unwrap();
        assert!((matching.duration_ms() - 200.0).abs() < 1e-6);
        assert!(matching.start_ms >= 0.0);
        assert!(matching.velocity >= 1 && matching.velocity <= 127);
    }
}

#[test]
fn apply_velocity_ramp_interpolates_linear_curved_and_reverse_drags() {
    let notes = vec![note(0.0, 100.0, 60, 50), note(500.0, 600.0, 62, 50), note(1000.0, 1100.0, 64, 50), note(1500.0, 1600.0, 67, 99)];
    let linear = apply_velocity_ramp(&notes, 0.0, 1000.0, 20, 120, 0.0);
    assert_eq!(linear[0].velocity, 20);
    assert_eq!(linear[1].velocity, 70);
    assert_eq!(linear[2].velocity, 120);
    assert_eq!(linear[3].velocity, 99, "outside range untouched");

    let ease_in = apply_velocity_ramp(&notes, 0.0, 1000.0, 20, 120, 1.0);
    assert_eq!(ease_in[1].velocity, 45); // t^2 at 0.5 -> 0.25 * 100 + 20

    let reverse = apply_velocity_ramp(&notes, 1000.0, 0.0, 120, 20, 0.0);
    assert_eq!(reverse[0].velocity, 20);
    assert_eq!(reverse[1].velocity, 70);
    assert_eq!(reverse[2].velocity, 120);
}

#[test]
fn set_velocities_updates_clamps_and_ignores_oob() {
    let notes = vec![note(0.0, 100.0, 60, 50), note(200.0, 300.0, 64, 80), note(400.0, 500.0, 67, 100)];
    let updated = set_velocities(&notes, &[(0, 0), (2, 200), (0, 35), (99, 77)]);
    assert_eq!(updated[0].velocity, 35, "last write wins");
    assert_eq!(updated[1].velocity, 80, "untouched note preserved");
    assert_eq!(updated[2].velocity, 127, "clamped to MIDI max 127");
    assert_eq!(updated[0].start_ms, 0.0);
    assert_eq!(updated[2].pitch, 67);

    let clamped_low = set_velocities(&notes, &[(1, 0)]);
    assert_eq!(clamped_low[1].velocity, 1, "clamped to MIDI min 1");
}

#[test]
fn split_notes_at_repeated_edges_and_velocity_adjust_preserve_invariants() {
    let mut a = note(100.0, 500.0, 60, 80);
    a.color = Some("#ff5500".into());
    let b = note(150.0, 550.0, 64, 125);
    let split_both = split_notes_at(&[a.clone(), b.clone()], &[0, 1], 300.0, 7, 20.0);
    assert_eq!(split_both.len(), 4);
    assert_eq!(split_both[0].color.as_deref(), Some("#ff5500"));
    assert_eq!(split_both[0].split_group, split_both[2].split_group, "note a halves share group");
    assert_eq!(split_both[1].split_group, split_both[3].split_group, "note b halves share group");
    assert_ne!(split_both[0].split_group, split_both[1].split_group);

    let repeated = split_notes_repeated(&[a.clone()], &[0], 100.0, 9, 20.0);
    assert_eq!(repeated.len(), 4);
    assert_eq!((repeated[0].start_ms, repeated[0].end_ms), (100.0, 200.0));
    assert_eq!((repeated[3].start_ms, repeated[3].end_ms), (400.0, 500.0));

    let nudged = nudge_note_edges(&[a.clone()], &[0], 395.0, 0.0, 20.0);
    assert_eq!((nudged[0].start_ms, nudged[0].end_ms), (480.0, 500.0));

    let vel = adjust_velocities(&[a, b], Some(&[0, 1]), 5);
    assert_eq!(vel[0].velocity, 85);
    assert_eq!(vel[1].velocity, 127);
}
