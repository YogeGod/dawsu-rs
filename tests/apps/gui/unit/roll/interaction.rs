use super::*;

#[test]
fn highlight_audition_deduplicates_sorts_low_to_high_and_caps_at_six_voices() {
    let notes: Vec<Note> = [76u8, 60, 64, 67, 72, 60, 79, 84, 48]
        .into_iter()
        .enumerate()
        .map(|(index, pitch)| Note { index, start_ms: 1000.0, end_ms: 1200.0, pitch, velocity: 95, ..Note::default() })
        .collect();
    let indices: Vec<usize> = (0..notes.len()).collect();
    let mut asks = Vec::new();
    emit_highlight_audition(&notes, &indices, &mut asks);
    let pitches: Vec<u8> = asks
        .into_iter()
        .filter_map(|a| match a {
            Ask::Preview(p, _) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(pitches, vec![48, 60, 64, 67, 72, 76]);
}

/// Where notes at (start, pitch) land after a drag of `anchor` by `dx` ms and `rows_up` rows, Snap off.
fn dragged(notes: &[(f64, u8)], anchor: usize, dx: f64, rows_up: i32, scale: &'static str) -> Vec<(f64, u8)> {
    let roll = Roll { scale, fold: true, ..Roll::default() };
    let axis = RollAxis { top: 0.0, height: 400.0, row_height: 10.0, scroll_y: 0.0, pitches: roll.pitches() };
    let notes: Vec<Note> = notes
        .iter()
        .enumerate()
        .map(|(index, &(start_ms, pitch))| Note { index, start_ms, end_ms: start_ms + 100.0, pitch, velocity: 100, ..Note::default() })
        .collect();
    let indices: Vec<usize> = (0..notes.len()).collect();
    let view = TimeAxis { start: 0.0, zoom: 1.0 };
    let dy = f64::from(-rows_up) * axis.row_height;
    let moves = compute_multi_moves(anchor, &indices, &notes, dx, dy, &axis.pitches, view, &axis, &ks::SnapScene::default());
    // A note without a move stays where it is.
    notes.iter().map(|n| moves.iter().find(|m| m.0 == n.index).map_or((n.start_ms, n.pitch), |m| (m.1, m.2))).collect()
}

#[test]
fn dragged_notes_keep_their_distance_and_stop_at_the_edges() {
    assert_eq!(dragged(&[(1000.0, 24), (1000.0, 60)], 1, 50.0, 0, "chromatic"), [(1050.0, 24), (1050.0, 60)]);
    // A note outside the folded scale keeps its pitch, too.
    assert_eq!(dragged(&[(1000.0, 61), (1000.0, 60)], 1, 50.0, 0, "major"), [(1050.0, 61), (1050.0, 60)]);
    // A note below the roll moves as far as the one under the pointer.
    assert_eq!(dragged(&[(1000.0, 24), (1000.0, 60)], 1, 0.0, 2, "chromatic"), [(1000.0, 26), (1000.0, 62)]);
    // A chord on the top row stays, and one below it stops there as a whole.
    let chord = [(1000.0, 81), (1000.0, 83), (1000.0, 84)];
    assert_eq!(dragged(&chord, 0, 0.0, 3, "chromatic"), chord);
    {
        let chord = [(1000.0, 79), (1000.0, 81), (1000.0, 83)];
        assert_eq!(dragged(&chord, 0, 0.0, 3, "chromatic"), [(1000.0, 80), (1000.0, 82), (1000.0, 84)]);
    }
    // Notes stop as a whole at the start of the song.
    assert_eq!(dragged(&[(100.0, 60), (600.0, 64)], 1, -300.0, 0, "chromatic"), [(0.0, 60), (500.0, 64)]);
}
