use super::*;
use crate::model::{Bookmark, KeysoundNote};

const SAMPLE_OSU: &str = "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title:Test Song
Artist:Test Artist
Creator:Mapper
Version:Normal
BeatmapID:12345

[Difficulty]
SliderMultiplier:1.4

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:
256,192,1500,1,0,0:0:0:0:
256,192,2000,2,0,L|396:192,1,140
64,192,3000,128,0,3500:0:0:0:0:
";

fn parse_sample_map() -> OsuFile {
    OsuFile::read(SAMPLE_OSU.as_bytes().to_vec()).file
}

#[test]
fn generates_keysounds_difficulty_with_custom_filenames_and_deduplicated_manifest() {
    let reference = parse_sample_map();
    let original_bytes = reference.to_bytes();

    let mut doc = KeysoundDocument::default();
    let track_id = doc.add_track("Piano", 0, false);
    doc.tracks[0].instrument.program = Some(0);
    // Two notes with identical pitch/velocity/duration bucket -> must share 1 manifest entry.
    doc.tracks[0].notes.push(KeysoundNote::new(1000.0, 1250.0, 60, 100));
    doc.tracks[0].notes.push(KeysoundNote::new(1502.0, 1752.0, 60, 100));
    // Slider head (2000ms) and slider tail (2500ms, since length=140, SM=1.4, beat_length=500 -> span=500ms).
    doc.tracks[0].notes.push(KeysoundNote::new(2000.0, 2200.0, 64, 90));
    doc.tracks[0].notes.push(KeysoundNote::new(2500.0, 2700.0, 67, 90));
    // Mania hold note head (3000ms).
    doc.tracks[0].notes.push(KeysoundNote::new(3000.0, 3500.0, 72, 110));
    // Unsynced note far from any object.
    doc.tracks[0].notes.push(KeysoundNote::new(9000.0, 9200.0, 60, 100));
    // Editor bookmark that must never be written into the beatmap (Invariant 3).
    doc.bookmarks.push(Bookmark { time_ms: 1000.0, label: "Drop".into() });

    let settings = ExportSettings::default();
    let plan = plan_generate_keysounds(&doc, &reference, "Test Artist - Test Song (Mapper) [Normal].osu", &settings);

    // Invariant 5: reference map is untouched.
    assert_eq!(reference.to_bytes(), original_bytes);

    // Generated map metadata & filename.
    assert_eq!(plan.file.value("Metadata", "Version").as_deref(), Some("Keysounds"));
    assert_eq!(plan.file.value("Metadata", "BeatmapID").as_deref(), Some("0"));
    assert_eq!(plan.file_name, "Test Artist - Test Song (Mapper) [Keysounds].osu");

    // Invariant 3: no bookmarks written to the generated map.
    assert!(plan.file.value("Editor", "Bookmarks").is_none());

    // Non-goal 1: no storyboard samples added.
    assert!(plan.file.storyboard_samples().is_empty());

    // Sync counts: 5 synced, 1 unsynced.
    assert_eq!(plan.sync.synced.len(), 5);
    assert_eq!(plan.sync.unsynced.len(), 1);
    assert_eq!(plan.sync.unsynced[0].start_ms, 9000.0);

    // Deduplicated manifest: 5 synced notes, 4 unique sample files (first two circles share one).
    assert_eq!(plan.manifest.len(), 4);
    let shared = plan.manifest.iter().find(|e| e.pitch == 60).expect("pitch 60 manifest entry");
    assert_eq!(shared.track_id, track_id);
    assert_eq!(shared.usage_count, 2);

    // Verify osu!lazer-compatible placement on parsed output objects.
    let objects = plan.file.hit_objects();
    assert_eq!(objects.len(), 4);

    // Circle 1 & 2 carry the same custom filename and custom index 0.
    let c0 = objects[0].hit_sample().expect("circle 0 sample");
    let c1 = objects[1].hit_sample().expect("circle 1 sample");
    assert_eq!(c0.index, 0);
    assert_eq!(c0.filename.as_deref(), Some(shared.filename.as_str()));
    assert_eq!(c1.filename.as_deref(), Some(shared.filename.as_str()));

    // Slider carries custom filenames in its longer edgeSets node entries.
    let slider = objects[2].slider().expect("slider");
    let edge_sets = slider.edge_sets.as_ref().expect("slider edge_sets");
    assert_eq!(edge_sets.len(), 2);
    let head = edge_sets[0].as_ref().expect("slider head entry");
    let tail = edge_sets[1].as_ref().expect("slider tail entry");
    assert_eq!(head.index, 0);
    assert!(head.filename.as_deref().is_some_and(|f| f.contains("_p064_")));
    assert!(tail.filename.as_deref().is_some_and(|f| f.contains("_p067_")));

    // Mania hold note carries custom filename on its head sample and preserves end time.
    assert_eq!(objects[3].hold_end(), Some(3500.0));
    let hold_sample = objects[3].hit_sample().expect("hold sample");
    assert_eq!(hold_sample.index, 0);
    assert!(hold_sample.filename.as_deref().is_some_and(|f| f.contains("_p072_")));
}

#[test]
fn bounced_sample_rings_until_the_sustain_pedal_comes_up() {
    let reference = parse_sample_map();
    let plan_with = |spans: Vec<crate::model::SustainSpan>| {
        let mut doc = KeysoundDocument::default();
        doc.add_track("Piano", 0, false);
        // Released at 1250 ms while the pedal is down (900..1800 ms).
        doc.tracks[0].notes.push(KeysoundNote::new(1000.0, 1250.0, 60, 100));
        // Released before the pedal goes down: not held.
        doc.tracks[0].notes.push(KeysoundNote::new(2000.0, 2200.0, 64, 90));
        doc.tracks[0].sustain_spans = spans;
        plan_generate_keysounds(&doc, &reference, "a [Normal].osu", &ExportSettings::default())
    };
    let dry = plan_with(Vec::new());
    let held = plan_with(vec![crate::model::SustainSpan { start_ms: 900.0, end_ms: 1800.0 }, crate::model::SustainSpan { start_ms: 2300.0, end_ms: 2600.0 }]);
    let duration = |plan: &GeneratePlan, pitch: u8| plan.manifest.iter().find(|e| e.pitch == pitch).map(|e| e.duration_ms).expect("manifest entry");
    assert_eq!(duration(&dry, 60), 250.0);
    assert_eq!(duration(&held, 60), 800.0, "the note rings until the pedal comes up at 1800 ms");
    assert_eq!(duration(&held, 64), duration(&dry, 64), "a note released before the pedal is not held");

    // Sound only: the same notes land on the same objects; only the sample name differs.
    let placed = |plan: &GeneratePlan| plan.sync.synced.iter().map(|s| (s.note_index, s.target, s.target_time_ms)).collect::<Vec<_>>();
    assert_eq!(placed(&held), placed(&dry));
    assert_eq!(held.file.hit_objects().len(), dry.file.hit_objects().len());
    for (a, b) in held.file.hit_objects().iter().zip(dry.file.hit_objects()) {
        assert_eq!(a.time(), b.time());
    }
}

#[test]
fn velocity_and_duration_bucketing_is_deterministic_and_bounded() {
    assert_eq!(quantize_velocity(1, 16), 8);
    assert_eq!(quantize_velocity(127, 16), 127);
    assert_eq!(quantize_duration_ms(12.0, 50.0), 50);
    assert_eq!(quantize_duration_ms(126.0, 50.0), 150);

    let settings = ExportSettings::default();
    let (f1, _, _) = sample_filename(1, 60, 100, 240.0, &settings);
    let (f2, _, _) = sample_filename(1, 60, 100, 260.0, &settings);
    assert_eq!(f1, f2);
    assert!(f1.ends_with(".wav"));
}

/// One track with a chord of these pitches at 1000 to 1250 ms.
fn chord_doc(pitches: &[u8]) -> KeysoundDocument {
    let mut doc = KeysoundDocument::default();
    doc.add_track("Piano", 0, false);
    doc.tracks[0].notes = pitches.iter().map(|&pitch| KeysoundNote::new(1000.0, 1250.0, pitch, 100)).collect();
    doc
}

#[test]
fn flatten_polyphonic_chord_generates_polyphonic_manifest_entry_distinct_from_top_note_only() {
    use crate::chords::{ChordResolution, resolve_all_chords};
    let reference = parse_sample_map();

    let mut flat_doc = chord_doc(&[60, 64, 67]);
    assert_eq!(resolve_all_chords(&mut flat_doc, &reference, 10.0, ChordResolution::FlattenPolyphonic), 1);
    let flat_plan = plan_generate_keysounds(&flat_doc, &reference, "ref.osu", &ExportSettings::default());
    assert_eq!(flat_plan.manifest.len(), 1);
    assert_eq!(flat_plan.manifest[0].chord_pitches, vec![60, 64, 67]);
    assert!(flat_plan.manifest[0].filename.contains("chord_c4_e4_g4"));

    let mut top_doc = chord_doc(&[60, 64, 67]);
    assert_eq!(resolve_all_chords(&mut top_doc, &reference, 10.0, ChordResolution::TopNoteOnly), 1);
    let top_plan = plan_generate_keysounds(&top_doc, &reference, "ref.osu", &ExportSettings::default());
    assert_eq!(top_plan.manifest.len(), 1);
    assert_eq!(top_plan.manifest[0].chord_pitches, vec![67]);
    assert!(top_plan.manifest[0].filename.contains("_p067_"));
}

/// The matcher as it was before the windowed search: every note scans every slot.
fn naive_match(doc: &KeysoundDocument, slots: &[MapSlot], tolerance: f64) -> Vec<(u64, usize, Option<usize>)> {
    let mut used = vec![false; slots.len()];
    let any_solo = doc.tracks.iter().any(|t| t.solo);
    let mut candidates = Vec::new();
    for track in &doc.tracks {
        if track.muted || (any_solo && !track.solo) {
            continue;
        }
        for (note_index, note) in track.notes.iter().enumerate() {
            if !note.muted {
                candidates.push((track, note_index, note));
            }
        }
    }
    candidates.sort_by(|a, b| a.2.start_ms.total_cmp(&b.2.start_ms).then_with(|| a.0.id.cmp(&b.0.id)).then_with(|| a.2.pitch.cmp(&b.2.pitch)));
    candidates
        .into_iter()
        .map(|(track, note_index, note)| {
            let mut best: Option<(usize, f64)> = None;
            for (slot_idx, slot) in slots.iter().enumerate() {
                if used[slot_idx] {
                    continue;
                }
                let diff = (slot.time_ms - note.start_ms).abs();
                if diff <= tolerance && best.is_none_or(|(_, best_diff)| diff < best_diff) {
                    best = Some((slot_idx, diff));
                }
            }
            if let Some((slot_idx, _)) = best {
                used[slot_idx] = true;
            }
            (track.id, note_index, best.map(|(slot_idx, _)| slot_idx))
        })
        .collect()
}

/// A small deterministic generator, so the randomised tests need no extra crate.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % bound
    }
}

fn map_with_objects(lines: &[String]) -> OsuFile {
    let head = SAMPLE_OSU.split("[HitObjects]").next().unwrap();
    OsuFile::read(format!("{head}[HitObjects]\n{}\n", lines.join("\n")).into_bytes()).file
}

#[test]
fn windowed_matcher_picks_the_same_slots_as_the_full_scan() {
    let mut rng = Lcg(7);
    for round in 0..60 {
        // Circles and repeating sliders on a coarse grid: equal times, and slider nodes that
        // land after later objects, both happen often.
        let mut time = 0u64;
        let lines: Vec<String> = (0..40)
            .map(|_| {
                time += rng.next(4) * 5;
                if rng.next(4) == 0 { format!("256,192,{time},2,0,L|396:192,{},140", 1 + rng.next(3)) } else { format!("256,192,{time},1,0,0:0:0:0:") }
            })
            .collect();
        let slots = extract_map_slots(&map_with_objects(&lines));

        let mut doc = KeysoundDocument::default();
        for t in 0..3 {
            doc.add_track(format!("T{t}"), 0, false);
            for _ in 0..30 {
                let start = rng.next(time + 600) as f64 + rng.next(4) as f64 * 2.5;
                let mut note = KeysoundNote::new(start, start + 100.0, 48 + rng.next(24) as u8, 100);
                note.muted = rng.next(10) == 0;
                doc.tracks[t].notes.push(note);
            }
            doc.tracks[t].sort_notes();
        }
        doc.tracks[1].muted = round % 5 == 0;
        doc.tracks[2].solo = round % 7 == 0;

        for tolerance in [0.0, 2.5, 10.0, 40.0] {
            let (matches, _) = match_notes(&doc, &slots, tolerance, false);
            let got: Vec<(u64, usize, Option<usize>)> = matches.iter().map(|m| (m.0.id, m.1, m.3)).collect();
            assert_eq!(got, naive_match(&doc, &slots, tolerance), "round {round}, tolerance {tolerance}");
        }
    }
}

#[test]
fn sync_flags_agree_with_the_generate_plan_and_leave_out_unconsidered_notes() {
    let reference = parse_sample_map();
    let mut doc = KeysoundDocument::default();
    let lead = doc.add_track("Lead", 0, false);
    let muted_track = doc.add_track("Muted", 1, false);
    doc.tracks[0].notes.push(KeysoundNote::new(1000.0, 1250.0, 60, 100)); // on an object
    doc.tracks[0].notes.push(KeysoundNote::new(1700.0, 1800.0, 62, 100)); // 200 ms from any object
    let mut silent = KeysoundNote::new(1500.0, 1600.0, 64, 100);
    silent.muted = true;
    doc.tracks[0].notes.push(silent);
    doc.tracks[1].muted = true;
    doc.tracks[1].notes.push(KeysoundNote::new(2000.0, 2100.0, 60, 100));

    let settings = ExportSettings::default();
    let flags = sync_flags(&doc, &reference, &settings);
    assert_eq!(flags.get(&(lead, 0)), Some(&true));
    assert_eq!(flags.get(&(lead, 1)), Some(&false));
    assert_eq!(flags.get(&(lead, 2)), None, "a muted note is never considered");
    assert_eq!(flags.get(&(muted_track, 0)), None, "a muted track is never considered");

    let plan = plan_generate_keysounds(&doc, &reference, "ref.osu", &settings);
    let synced: Vec<(u64, usize)> = plan.sync.synced.iter().map(|s| (s.track_id, s.note_index)).collect();
    let flagged: Vec<(u64, usize)> = flags.iter().filter(|(_, on)| **on).map(|(key, _)| *key).collect();
    assert_eq!(flagged, synced);
}

#[test]
fn matching_five_thousand_notes_to_five_thousand_objects_stays_near_linear() {
    let lines: Vec<String> = (0..5000).map(|i| format!("256,192,{},1,0,0:0:0:0:", i * 100)).collect();
    let slots = extract_map_slots(&map_with_objects(&lines));
    assert_eq!(slots.len(), 5000);
    let mut doc = KeysoundDocument::default();
    doc.add_track("Lead", 0, false);
    for i in 0..5000 {
        let start = i as f64 * 100.0 + 3.0;
        doc.tracks[0].notes.push(KeysoundNote::new(start, start + 50.0, 60, 100));
    }
    let (matches, comparisons) = match_notes(&doc, &slots, 10.0, true);
    assert_eq!(matches.iter().filter(|m| m.3.is_some()).count(), 5000);
    // The full scan made 25,000,000 comparisons here.
    assert!(comparisons <= 5000 * 8, "{comparisons} slot comparisons");
}

#[test]
fn unmuted_polyphonic_chord_auto_flattens_without_muting_or_resolver() {
    let reference = parse_sample_map();
    let doc = chord_doc(&[60, 64, 67]);
    let tid = doc.tracks[0].id;

    let settings = ExportSettings::default();
    let flags = sync_flags(&doc, &reference, &settings);
    assert_eq!(flags.get(&(tid, 0)), Some(&true));
    assert_eq!(flags.get(&(tid, 1)), Some(&true));
    assert_eq!(flags.get(&(tid, 2)), Some(&true));
    assert!(doc.tracks[0].notes.iter().all(|n| !n.muted));

    let plan = plan_generate_keysounds(&doc, &reference, "ref.osu", &settings);
    assert_eq!(plan.sync.synced.len(), 3);
    assert!(plan.sync.unsynced.is_empty());
    assert_eq!(plan.manifest.len(), 1);
    assert_eq!(plan.manifest[0].chord_pitches, vec![60, 64, 67]);
    assert_eq!(plan.manifest[0].usage_count, 1);
    assert!(plan.manifest[0].filename.contains("chord_c4_e4_g4"));
}

#[test]
fn mania_multi_column_chord_keeps_independent_column_slots() {
    let mania = OsuFile::read(
        b"osu file format v14\n[General]\nMode:3\n[Difficulty]\nCircleSize:4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n\
              64,192,1000,1,0,0:0:0:0:\n\
              192,192,1000,1,0,0:0:0:0:\n\
              320,192,1000,1,0,0:0:0:0:\n"
            .to_vec(),
    )
    .file;
    let doc = chord_doc(&[60, 64, 67]);

    let plan = plan_generate_keysounds(&doc, &mania, "mania.osu", &ExportSettings::default());
    assert_eq!(plan.manifest.len(), 3, "3 simultaneous mania columns stay independent");
    assert!(plan.manifest.iter().all(|e| e.chord_pitches.len() == 1));
}

#[test]
fn mania_overflow_chord_flattens_only_overflow_slot() {
    let mania = OsuFile::read(
        b"osu file format v14\n[General]\nMode:3\n[Difficulty]\nCircleSize:4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n\
              64,192,1000,1,0,0:0:0:0:\n\
              192,192,1000,1,0,0:0:0:0:\n"
            .to_vec(),
    )
    .file;
    let doc = chord_doc(&[60, 64, 67, 72]);

    let plan = plan_generate_keysounds(&doc, &mania, "mania.osu", &ExportSettings::default());
    assert_eq!(plan.sync.synced.len(), 4);
    assert_eq!(plan.manifest.len(), 2);
    let single = plan.manifest.iter().find(|e| e.chord_pitches.len() == 1).expect("column 0 single voice");
    let chord = plan.manifest.iter().find(|e| e.chord_pitches.len() == 3).expect("column 1 overflow chord");
    assert_eq!(single.chord_pitches, vec![60]);
    assert_eq!(chord.chord_pitches, vec![64, 67, 72]);
}

#[test]
fn flatten_chords_false_keeps_one_note_per_slot() {
    let reference = parse_sample_map();
    let doc = chord_doc(&[60, 64]);

    let settings = ExportSettings { flatten_chords: false, ..ExportSettings::default() };
    let plan = plan_generate_keysounds(&doc, &reference, "ref.osu", &settings);
    assert_eq!(plan.sync.synced.len(), 1);
    assert_eq!(plan.sync.unsynced.len(), 1);
    assert_eq!(plan.manifest.len(), 1);
    assert_eq!(plan.manifest[0].chord_pitches, vec![60]);
}

#[test]
fn singular_hitsound_export_keeps_chords_separate_includes_unsynced_and_honors_sustain() {
    let mut doc = KeysoundDocument::default();
    let active_id = doc.add_track("Lead", 0, false);
    doc.tracks[0].notes.push(KeysoundNote::new(1000.0, 1200.0, 60, 100));
    doc.tracks[0].notes.push(KeysoundNote::new(1000.0, 1200.0, 64, 100));
    doc.tracks[0].notes.push(KeysoundNote::new(7777.0, 7977.0, 67, 90));
    doc.tracks[0].sustain_spans.push(crate::model::SustainSpan { start_ms: 1000.0, end_ms: 1650.0 });
    let muted_id = doc.add_track("Muted", 0, false);
    doc.tracks[1].muted = true;
    doc.tracks[1].notes.push(KeysoundNote::new(1000.0, 1200.0, 72, 100));
    let _ = (active_id, muted_id);

    let settings = ExportSettings { flatten_chords: true, ..ExportSettings::default() };
    let plan = plan_export_singular_hitsounds(&doc, &settings);
    assert_eq!(plan.placements.len(), 3, "unsynced notes must be included and muted track excluded");
    assert_eq!(plan.manifest.len(), 3, "chords must produce separate singular files even when flatten_chords is true");
    assert!(plan.manifest.iter().all(|e| e.chord_pitches.len() == 1));
    assert_eq!(plan.manifest[0].duration_ms, 650.0, "sustain pedal must extend singular note duration");
}
