//! With pamuso every map reads as with dawsu!'s own reader alone, and pamuso is asked only when it should be.

use super::super::{header_name, logical_text};
use crate::pamuso::tests::{Rng, damage, fixture_maps};
use crate::pamuso::{CALLS, TAKEN_OVER};
use crate::records::{self, HitObject, TimingPoint};
use crate::{OsuFile, Read, ReadWarning};
use std::time::Instant;

/// The way of dawsu! before pamuso: the own reader for every line.
fn own_reader_alone(bytes: Vec<u8>) -> (OsuFile, Vec<ReadWarning>) {
    let file = OsuFile::from_bytes(bytes);
    let mut out = Vec::new();
    for (n, (line, section)) in file.lines.iter().zip(file.sections()).enumerate() {
        let Some(section) = section else { continue };
        let Some(text) = logical_text(&line.content, Some(&section)) else { continue };
        if header_name(&text).is_some() {
            continue;
        }
        let result = match section.as_str() {
            "TimingPoints" => records::parse_timing_point(line.id, &text).map(|_| ()),
            "HitObjects" => records::parse_hit_object(line.id, &text).map(|_| ()),
            _ => Ok(()),
        };
        if let Err(reason) = result {
            out.push(ReadWarning { line_number: n + 1, section, reason });
        }
    }
    (file, out)
}

/// The own reader's values for every line, not from the memo.
fn own_values(file: &OsuFile) -> (Vec<TimingPoint>, Vec<HitObject>) {
    (
        file.records_in("TimingPoints").into_iter().filter_map(|(_, id, text)| records::parse_timing_point(id, &text).ok()).collect(),
        file.records_in("HitObjects").into_iter().filter_map(|(_, id, text)| records::parse_hit_object(id, &text).ok()).collect(),
    )
}

/// Compares both ways for one map. Returns the number of warnings.
fn assert_reads_the_same(bytes: Vec<u8>, name: &str) -> usize {
    let (old, old_warnings) = own_reader_alone(bytes.clone());
    let Read { file, warnings } = OsuFile::read(bytes);
    assert_eq!(warnings, old_warnings, "{name}");
    // As text, because a green line can hold NaN, which is not equal to itself.
    let own = format!("{:?}", own_values(&old));
    assert!(format!("{:?}", (file.timing_points(), file.hit_objects())) == own, "{name}: read");
    assert!(format!("{:?}", (old.timing_points(), old.hit_objects())) == own, "{name}: from_bytes");
    warnings.len()
}

/// What goes to the disk is what the file holds.
fn assert_writes_the_same(file: &OsuFile, what: &str) {
    assert!(file.bytes_to_write() == file.to_bytes(), "{what}");
}

/// The map with about every fourth line of its notes and timing lines damaged.
fn damaged_map(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut out = String::new();
    let mut in_records = false;
    for line in String::from_utf8_lossy(bytes).lines() {
        if line.starts_with('[') {
            in_records = matches!(line.trim_end(), "[TimingPoints]" | "[HitObjects]");
        } else if in_records && !line.is_empty() && rng.below(4) == 0 {
            out.push_str(&damage(rng, line));
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.into_bytes()
}

#[test]
fn test_maps_read_and_write_as_with_the_own_reader_alone() {
    for path in fixture_maps() {
        let (bytes, name) = (std::fs::read(&path).unwrap(), path.display().to_string());
        assert_reads_the_same(bytes.clone(), &name);
        assert_writes_the_same(&OsuFile::from_bytes(bytes), &name);
    }
    assert_writes_the_same(&OsuFile::from_bytes(Vec::new()), "an empty file");
    assert_reads_the_same(Vec::new(), "an empty file");
}

#[test]
fn damaged_maps_read_and_write_as_with_the_own_reader_alone() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut warnings = 0;
    for path in fixture_maps() {
        let bytes = std::fs::read(&path).unwrap();
        for round in 0..5 {
            let (damaged, name) = (damaged_map(&mut rng, &bytes), format!("{} damaged, round {round}", path.display()));
            warnings += assert_reads_the_same(damaged.clone(), &name);
            assert_writes_the_same(&OsuFile::from_bytes(damaged), &name);
        }
    }
    println!("Damaged maps: {warnings} warnings, the same both ways");
    assert!(warnings > 1000);
}

#[test]
fn real_maps_read_and_write_as_with_the_own_reader_alone() {
    let Some(maps) = dawsu_test_support::corpus_files() else { return };
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((name, path)) = maps.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let bytes = std::fs::read(path).unwrap();
                    assert_reads_the_same(bytes.clone(), name);
                    assert_writes_the_same(&OsuFile::from_bytes(bytes), name);
                }
            });
        }
    });
    println!("{} real maps read and written the same both ways", maps.len());
}

/// The median time of 21 reads in milliseconds.
fn median(bytes: &[u8], read: impl Fn(Vec<u8>)) -> f64 {
    let time = |_| {
        let bytes = bytes.to_vec();
        let start = Instant::now();
        read(bytes);
        start.elapsed().as_secs_f64() * 1000.0
    };
    let mut times: Vec<f64> = (0..21).map(time).collect();
    times.sort_by(f64::total_cmp);
    times[10]
}

/// Notes, timing lines and warnings of the biggest real maps. The limit counts for a release build only.
#[test]
fn the_biggest_real_maps_are_read_in_time() {
    let Some(maps) = dawsu_test_support::corpus_files() else { return };
    let maps: Vec<Vec<u8>> = maps.iter().map(|(_, path)| std::fs::read(path).unwrap()).collect();
    let records = |bytes: &Vec<u8>| {
        let start = bytes.windows(14).position(|part| part == b"[TimingPoints]").unwrap_or(bytes.len());
        bytes[start..].iter().filter(|b| **b == b'\n').count()
    };
    let largest = maps.iter().max_by_key(|bytes| bytes.len()).unwrap();
    let longest = maps.iter().max_by_key(|bytes| records(bytes)).unwrap();
    for (what, bytes) in [("Largest file", largest), ("Most notes and timing lines", longest)] {
        let new = median(bytes, |bytes| {
            let read = OsuFile::read(bytes);
            std::hint::black_box((read.file.timing_points(), read.file.hit_objects_shared(), read.warnings));
        });
        let old = median(bytes, |bytes| {
            let (file, warnings) = own_reader_alone(bytes);
            std::hint::black_box((file.timing_points(), file.hit_objects_shared(), warnings));
        });
        let (size, lines) = (bytes.len() / 1024, records(bytes));
        println!("{what} ({size} KB, {lines} lines): {new:.1} ms with pamuso, {old:.1} ms before, temp folder {}", std::env::temp_dir().display());
        assert!(cfg!(debug_assertions) || new < old + 20.0);
    }
}

const MAP: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[Events]\nSample,1000,0,\"a.wav\",70\n\n[TimingPoints]\n0,500,4,1,0,100,1,0 // red\n1000,-100,4,1,0,80,0,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,5,2,0:0:0:0:\n100,100,3000,2,0,B|200:100,1,100\n100,100,4000,2,0,L|200:100,1,100,0|0,0:0:0:0:a.wav|0:0,0:0:0:0:\n";

/// Every kind of edit, one after the other. `after` runs after each.
fn every_edit(file: &mut OsuFile, mut after: impl FnMut(&OsuFile, &str)) {
    let note = file.hit_objects()[0].line();
    let snapshot = file.snapshot_line(note).unwrap();
    file.set_field(note, 2, "1500").unwrap();
    after(file, "set_field");
    file.restore_line(snapshot);
    after(file, "restore_line");
    file.set_value("General", "SampleSet", "Soft").unwrap();
    after(file, "set_value");
    let mark = file.next_line_id();
    let green = file.insert_green_line("2000,-50,4,1,0,60,0,0");
    after(file, "insert_green_line");
    file.remove_green_line(green).unwrap();
    after(file, "remove_green_line");
    let added = file.insert_hit_object("256,192,2500,1,8,0:0:0:0:");
    after(file, "insert_hit_object");
    file.remove_hit_object(added).unwrap();
    after(file, "remove_hit_object");
    file.append_hit_objects(&["256,192,9000,1,0,0:0:0:0:".to_owned()]);
    after(file, "append_hit_objects");
    let sample = file.insert_storyboard_sample("Sample,2000,0,\"b.wav\",70");
    after(file, "insert_storyboard_sample");
    file.remove_storyboard_sample(sample).unwrap();
    after(file, "remove_storyboard_sample");
    file.remove_lines_added_since(mark);
    after(file, "remove_lines_added_since");
    file.remove_all_hit_objects();
    after(file, "remove_all_hit_objects");
}

#[test]
fn only_reading_from_the_disk_asks_pamuso() {
    CALLS.set(0);
    let mut file = OsuFile::read(MAP.as_bytes().to_vec()).file;
    assert_eq!(CALLS.replace(0), 1);
    assert_eq!((file.timing_points(), file.hit_objects()), own_values(&file));

    let in_memory = OsuFile::from_bytes(MAP.as_bytes().to_vec());
    assert_eq!((in_memory.timing_points(), in_memory.hit_objects()), own_values(&in_memory));
    every_edit(&mut file, |file, what| {
        assert_eq!((file.timing_points(), file.hit_objects()), own_values(file), "after {what}");
        let written = file.as_written();
        assert_eq!((written.timing_points(), written.hit_objects()), own_values(file), "as_written after {what}");
        assert_eq!(written.to_bytes(), file.to_bytes(), "after {what}");
    });
    assert_eq!(CALLS.get(), 0);
}

#[test]
fn every_edit_is_written_as_the_file_holds_it() {
    let mut file = OsuFile::read(MAP.as_bytes().to_vec()).file;
    assert_writes_the_same(&file, "read");
    every_edit(&mut file, |file, what| {
        CALLS.set(0);
        assert_writes_the_same(file, what);
        assert_eq!(CALLS.get(), 1, "bytes_to_write asks pamuso once, after {what}");
    });
}

/// Of `MAP` pamuso holds both timing lines and three of the four notes. It is not enough to ask pamuso:
/// what it answers has to be used.
#[test]
fn pamusos_values_and_texts_are_taken_over() {
    TAKEN_OVER.set(0);
    let file = OsuFile::read(MAP.as_bytes().to_vec()).file;
    assert_eq!(TAKEN_OVER.replace(0), 5, "read");
    file.bytes_to_write();
    assert_eq!(TAKEN_OVER.replace(0), 5, "bytes_to_write");
    file.to_bytes();
    let in_memory = OsuFile::from_bytes(MAP.as_bytes().to_vec());
    assert_eq!((in_memory.timing_points().len(), in_memory.hit_objects().len()), (2, 4));
    assert_eq!(TAKEN_OVER.get(), 0, "to_bytes and from_bytes");
}

#[test]
fn pamuso_gives_the_text_of_its_lines_without_what_it_adds() {
    let file = OsuFile::from_bytes(MAP.as_bytes().to_vec());
    let (timing_lines, note_lines) = (file.records_in("TimingPoints"), file.records_in("HitObjects"));
    let (timing_points, notes) = crate::pamuso::write(MAP.as_bytes(), &super::with_ids(&timing_lines), &super::with_ids(&note_lines));
    assert_eq!(timing_points[0].as_deref(), Some(&b"0,500,4,1,0,100,1,0"[..]), "without the comment");
    assert_eq!(notes[2].as_deref(), Some(&b"100,100,3000,2,0,B|200:100,1,100"[..]), "without empty fields");
    assert_eq!(notes[3], None, "a sound name on a slider end is not pamuso's");
    // A text that is not the start of its line is never used.
    let wrong = vec![b"something else".to_vec(); file.lines.len()];
    assert_eq!(file.join(&wrong), file.to_bytes());
}
