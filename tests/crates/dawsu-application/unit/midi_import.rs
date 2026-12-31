use super::*;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::OsuFile;

/// 120 BPM. Track 1 is Drums on channel 9 (GM Ch 10): Kick (36) at beat 0, Snare (38) at beat 1,
/// Hat (42) at beat 2. Track 2 is Synth on channel 0: C4 (60) at beat 0, C#4 (61) at beat 1.
fn synthesized_format1_midi() -> Vec<u8> {
    let division = TimeDivision::TicksPerQuarter(480);
    let track = |name: &str, channel: u8, length: u64, notes: &[(u64, u8, u8)]| {
        let note = |&(beat, pitch, velocity): &(u64, u8, u8)| {
            let (start_tick, end_tick) = (beat * 480, beat * 480 + length);
            let ms = |tick: u64| tick as f64 * 500.0 / 480.0;
            MidiNote { channel, pitch, velocity, start_tick, end_tick, start_ms: ms(start_tick), end_ms: ms(end_tick) }
        };
        let notes = notes.iter().map(note).collect();
        TimedTrack { index: 0, name: Some(name.into()), notes, program_changes: Vec::new(), sustain_events: Vec::new() }
    };
    let tracks = vec![track("Drums", 9, 120, &[(0, 36, 110), (1, 38, 100), (2, 42, 85)]), track("Synth", 0, 240, &[(0, 60, 95), (1, 61, 90)])];
    let tempo_map = MidiTempoMap::from_changes(division, [(0, 500_000)]);
    TimedMidi { format: MidiFormat::MultiTrack, division, tempo_map, time_signatures: Vec::new(), tracks }.to_bytes()
}

const EMPTY_MAP: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n1000,400,4,1,0,100,1,0\n\n[HitObjects]\n";

fn test_hitsounds(map: &str) -> Hitsounds {
    let file = OsuFile::read(map.as_bytes().to_vec()).file;
    match decompile(&file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(hs) => hs,
        _ => panic!("minimal osu file must decompile"),
    }
}

#[test]
fn inspects_synthesized_format_1_midi() {
    let bytes = synthesized_format1_midi();
    let hs = test_hitsounds(EMPTY_MAP);
    let result = inspect_midi_bytes("song.mid", "song.mid", &bytes, &hs, None).expect("inspect");

    assert_eq!(result.name, "song.mid");
    assert!((result.bpm - 120.0).abs() < 1e-6);
    assert_eq!(result.tracks.len(), 2);
    assert_eq!(result.note_count, 5);
    // Track 1 has 3 GM drum notes (36, 38, 42) that match skin lanes; Track 2 has C4/C#4 (60, 61).
    assert_eq!(result.mapped_count, 3);

    assert_eq!(result.tracks[0].index, 1);
    assert_eq!(result.tracks[0].name, "Drums");
    assert_eq!(result.tracks[0].channel, 9);
    assert!(result.tracks[0].is_drum);
    assert_eq!(result.tracks[0].note_count, 3);

    assert_eq!(result.tracks[1].index, 2);
    assert_eq!(result.tracks[1].name, "Synth");
    assert_eq!(result.tracks[1].channel, 0);
    assert!(!result.tracks[1].is_drum);
    assert_eq!(result.tracks[1].note_count, 2);
}

#[test]
fn imports_midi_notes_as_single_undo_step() {
    let bytes = synthesized_format1_midi();
    let hs = test_hitsounds(EMPTY_MAP);
    let mut composer = Composer::new(hs);
    // Beatmap at 150 BPM (400 ms per beat) starting at 1000 ms.
    composer.tempo = TempoMap::new(vec![TimingSection { start: SongTime::from_ms(1000.0), beat_length_ms: 400.0, beats_per_bar: 4 }]);

    let options = MidiImportOptions {
        path: "song.mid".into(),
        tracks: vec![1],
        use_beatmap_tempo: true,
        offset_ms: 0.0,
        snap: true,
        velocity_as_volume: false,
        picked_lanes: BTreeMap::new(),
    };

    let before_moments = composer.hitsounds().moments().len();
    let outcome = apply_midi_import_bytes(&mut composer, &bytes, &options, None).expect("import");

    assert_eq!(outcome.added, 3);
    assert_eq!(outcome.skipped, 0);
    assert_eq!(composer.history.steps(), vec!["Import MIDI"]);

    let placed_times: Vec<f64> = composer.hitsounds().moments().iter().map(|m| m.time().ms()).collect();
    // Beats 0, 1, 2 on 150 BPM starting at 1000 ms -> 1000, 1400, 1800 ms.
    assert_eq!(placed_times.len(), 3);
    assert!((placed_times[0] - 1000.0).abs() < 1e-6);
    assert!((placed_times[1] - 1400.0).abs() < 1e-6);
    assert!((placed_times[2] - 1800.0).abs() < 1e-6);

    // Single undo restores the document completely.
    composer.undo();
    assert_eq!(composer.hitsounds().moments().len(), before_moments);
    assert!(!composer.history.can_undo());
}

/// With a drum kit on, a note goes to the kit's drum, not to the skin lane with the same
/// General MIDI note, and a note the kit has no drum for is skipped.
#[test]
fn with_a_drum_kit_notes_go_to_its_drums_and_other_notes_are_skipped() {
    use dawsu_hitsounding::drums::{DrumKind, DrumRow};
    let osu = "osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n1000,400,4,1,2,100,1,0\n\n[HitObjects]\n256,192,9000,1,8,0:0:0:0:\n";
    let files = ["normal-hitnormal2.wav".to_string(), "normal-hitclap2.wav".to_string()];
    let Decompiled::Done(hs) = decompile(&OsuFile::read(osu.as_bytes().to_vec()).file, &files, &|| false, &mut |_, _| {}) else {
        panic!("the map must decompile")
    };
    let mut composer = Composer::new(hs);
    composer.tempo = TempoMap::new(vec![TimingSection { start: SongTime::from_ms(1000.0), beat_length_ms: 400.0, beats_per_bar: 4 }]);
    let row = |name: &str, file: &str, note: u8| DrumRow {
        id: name.into(),
        name: name.into(),
        lane: Some(format!("BeatmapFile|{file}")),
        slot: None,
        midi_note: Some(note),
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: DrumKind::from_name(name),
        color: None,
    };
    let rows = vec![row("Kick", &files[0], 36), row("Snare", &files[1], 38)];
    let kit = DrumMap { id: "kit".into(), name: "Kit".into(), rows, audio: Vec::new() };

    let bytes = synthesized_format1_midi();
    let seen = inspect_midi_bytes("song.mid", "song.mid", &bytes, composer.hitsounds(), Some(&kit)).unwrap();
    let options = MidiImportOptions {
        path: "song.mid".into(),
        tracks: vec![1],
        use_beatmap_tempo: true,
        offset_ms: 0.0,
        snap: true,
        velocity_as_volume: false,
        picked_lanes: BTreeMap::new(),
    };
    let outcome = apply_midi_import_bytes(&mut composer, &bytes, &options, Some(&kit)).unwrap();
    let placed: Vec<(f64, String)> = composer
        .hitsounds()
        .moments()
        .iter()
        .filter(|m| m.time().ms() < 9000.0)
        .flat_map(|m| m.hits().map(|lane| (m.time().ms(), crate::lane_name(lane))).collect::<Vec<_>>())
        .collect();
    assert_eq!(placed, [(1000.0, "normal-hitnormal2".to_string()), (1400.0, "normal-hitclap2".to_string())], "{outcome:?}");
    assert_eq!((outcome.added, outcome.skipped, seen.mapped_count), (2, 1, 2), "the hat has no drum in this kit");
    assert_eq!(seen.tracks[0].unmatched, BTreeMap::from([(42, 1)]));

    composer.undo();
    let picked = MidiImportOptions { picked_lanes: BTreeMap::from([(42, format!("BeatmapFile|{}", files[1]))]), ..options.clone() };
    let outcome = apply_midi_import_bytes(&mut composer, &bytes, &picked, Some(&kit)).unwrap();
    assert_eq!((outcome.added, outcome.skipped), (3, 0), "the hat goes to the drum the user picked");

    // The kick got another sound: its notes go there, not to the lane that lost its hits.
    composer.undo();
    let (old, new) = (drum_lane(composer.hitsounds(), &format!("BeatmapFile|{}", files[0])).unwrap().clone(), SampleIdentity::File("new kick.wav".into()));
    composer.apply("Replace the kick", |hits| {
        hits.ensure_virtual_lane(&new);
        hits.replace_lane(&old, new.clone());
    });
    apply_midi_import_bytes(&mut composer, &bytes, &options, Some(&kit)).unwrap();
    let kicks = |lane: &SampleIdentity| composer.hitsounds().moments().iter().filter(|m| m.time().ms() < 9000.0 && m.has_hit(lane)).count();
    assert_eq!((kicks(&old), kicks(&new)), (0, 1));
    assert!(drum_lane(composer.hitsounds(), "BeatmapFile|not in this map.wav").is_none());
}

#[test]
fn exports_hitsounds_and_keysounds_to_midi_and_roundtrips() {
    let map = "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
    let composer = Composer::new(test_hitsounds(map));

    let mut ks = dawsu_keysounding::KeysoundProject::new("audio.mp3", "Keysounds");
    let tid = ks.document.add_track("Lead Synth", 0, false);
    if let Some(track) = ks.document.tracks.iter_mut().find(|t| t.id == tid) {
        track.notes.push(dawsu_keysounding::KeysoundNote::new(500.0, 750.0, 64, 110));
    }

    let bytes = export_hitsounds_to_midi_bytes(&composer, 120.0, Some(&ks));
    let parsed = TimedMidi::parse(&bytes).expect("valid exported MIDI");
    assert!(parsed.tracks.len() >= 3);
    let hs_track = parsed.tracks.iter().find(|t| t.name.as_deref() == Some("Hitsounds")).unwrap();
    assert_eq!(hs_track.notes.len(), 2);
    assert_eq!(hs_track.notes[0].channel, 9);
    assert!(hs_track.notes.iter().any(|n| n.pitch == 39)); // Hand Clap
    assert!((hs_track.notes[0].start_ms - 1000.0).abs() < 2.0);

    let ks_track = parsed.tracks.iter().find(|t| t.name.as_deref() == Some("Lead Synth")).unwrap();
    assert_eq!(ks_track.notes.len(), 1);
    assert_eq!(ks_track.notes[0].pitch, 64);
    assert_eq!(ks_track.notes[0].velocity, 110);
    assert!((ks_track.notes[0].start_ms - 500.0).abs() < 2.0);
}
