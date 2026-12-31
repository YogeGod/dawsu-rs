use super::*;

/// Tauri's midi test: tracks in order, the offset as a number (0 when it is none), the toast.
#[test]
fn the_import_sends_and_reports_as_tauri_s() {
    let args = import_args("E:/maps/song.mid", &[3, 0, 1], false, "-12", true, true);
    assert_eq!((args.tracks, args.use_beatmap_tempo, args.offset_ms, args.snap, args.velocity_as_volume), (vec![0, 1, 3], false, -12.0, true, true));
    assert_eq!(import_args("x", &[0], true, "abc", true, false).offset_ms, 0.0);
    assert_eq!(import_message(12, 3), "Added 12 hits (3 skipped). Press Ctrl+Z to undo.");
    assert_eq!(import_message(1, 0), "Added 1 hit. Press Ctrl+Z to undo.");
    // No hit added: no undo step was made, so the toast does not offer Ctrl+Z (UX review M2).
    assert_eq!(import_message(0, 0), "No hits added.");
    assert_eq!(import_message(0, 4), "No hits added (4 skipped).");
}

/// UX review L2: an offset that is no number is flagged (Import waits), not read as 0.
#[test]
fn the_offset_must_be_a_number() {
    assert_eq!(parse_offset(" -12 "), Some(-12.0));
    assert_eq!(parse_offset(""), Some(0.0));
    assert_eq!(parse_offset("abc"), None);
    assert_eq!(parse_offset("12ms"), None);
    assert_eq!(parse_offset("NaN"), None);
}

/// A one-track type-0 MIDI file: two kicks (note 36, channel 10) one beat apart.
fn two_kicks_midi(first: u8, second: u8) -> Vec<u8> {
    let track: Vec<u8> =
        [&[0x00, 0x99, 36, first][..], &[0x60, 0x89, 36, 0], &[0x83, 0x00, 0x99, 36, second], &[0x60, 0x89, 36, 0], &[0x00, 0xFF, 0x2F, 0]].concat();
    let mut out = b"MThd".to_vec();
    out.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0]);
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

/// R-MIDI-VELOCITY (owner decision Q-R-UX-DRUMS-1): with "Follow note velocity as volume" on,
/// a velocity-64 kick imports at 50% and a velocity-127 kick at 100%. Off, both get the default
/// volume. Undo takes the import back.
#[test]
fn follow_note_velocity_as_volume_sets_each_hit_volume() {
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map};
    use dawsu_test_support::Scratch;

    // The imported hits' volumes, whether undo removed them all, and the insert volume.
    let import = |follow: bool| -> (Vec<i32>, bool, i32) {
        let scratch = Scratch::new(if follow { "midi-velocity-on" } else { "midi-velocity-off" });
        let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Midi Velocity (Tests) [Test].osu");
        let midi = scratch.path("kicks.mid");
        std::fs::write(&midi, two_kicks_midi(64, 127)).unwrap();
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path);
        crate::smoke_tests::settle_jobs(&mut harness, "before the MIDI import");
        let app = &mut harness.state_mut().app;
        let imported = |app: &Application| -> Vec<i32> {
            let hitsounds = app.document().unwrap().composer.hitsounds();
            hitsounds.moments().iter().filter(|m| m.time().ms() >= 7999.0).flat_map(|m| m.hits().map(|lane| m.hit_volume(lane))).collect()
        };
        assert!(imported(app).is_empty(), "the map has no hit after 8 s before the import");
        let hits = app.document().unwrap().composer.hitsounds();
        let info = dawsu_application::inspect_midi_file(&midi, hits, None).expect("the file reads");
        let tracks: Vec<usize> = info.tracks.iter().map(|t| t.index).collect();
        let options = import_args(&info.path, &tracks, true, "8000", true, follow);
        let outcome = app.apply_midi_import(&options, None).expect("the import runs");
        assert_eq!(outcome.added, 2, "both kicks are added");
        let volumes = imported(app);
        let insert = app.document().unwrap().composer.insert_volume.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100);
        app.command("undo");
        (volumes, imported(app).is_empty(), insert)
    };
    let (on, on_undone, _) = import(true);
    assert_eq!(on, [50, 100], "switch on: velocity 64 is 50%, velocity 127 is 100%");
    assert!(on_undone, "undo removes the imported hits");
    let (off, off_undone, insert) = import(false);
    assert_eq!(off, [insert, insert], "switch off: both kicks use the insert volume");
    assert_ne!(off, [50, 100], "switch off: velocity is not used");
    assert!(off_undone, "undo removes the imported hits");
}
