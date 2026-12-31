//! pamuso's lines against dawsu!'s own reader, which stays the judge of every value.

use super::read;
use crate::{LineId, OsuFile, records};
use std::ffi::{CStr, c_char, c_int};
use std::path::{Path, PathBuf};

/// How many lines were compared, and how many of them pamuso held. A wrong value fails the test at once.
#[derive(Default)]
struct Sum {
    lines: usize,
    held: usize,
}

impl Sum {
    fn percent(&self) -> f64 {
        100.0 * self.held as f64 / self.lines.max(1) as f64
    }

    fn print(&self, what: &str) {
        println!("{what}: {} lines, held by pamuso {} ({:.2} %), wrong 0", self.lines, self.held, self.percent());
    }

    /// Reads the lines with both readers. Returns how many of these pamuso held.
    fn compare(&mut self, timing_points: &[String], hit_objects: &[String], name: &str) -> usize {
        fn with_ids(lines: &[String]) -> Vec<(LineId, &str)> {
            lines.iter().enumerate().map(|(i, line)| (LineId(i as u64), line.as_str())).collect()
        }
        let (timing_points, hit_objects) = (with_ids(timing_points), with_ids(hit_objects));
        let (new_timing_points, new_hit_objects) = read(&own_name(name), &timing_points, &hit_objects);
        assert_eq!((new_timing_points.len(), new_hit_objects.len()), (timing_points.len(), hit_objects.len()));
        let mut held = 0;
        for ((id, line), new) in timing_points.iter().zip(new_timing_points) {
            if let Some(new) = new {
                assert_eq!(Ok(new), records::parse_timing_point(*id, line), "{name}: `{line}`");
                held += 1;
            }
        }
        for ((id, line), new) in hit_objects.iter().zip(new_hit_objects) {
            if let Some(new) = new {
                assert_eq!(Ok(new), records::parse_hit_object(*id, line), "{name}: `{line}`");
                held += 1;
            }
        }
        self.lines += timing_points.len() + hit_objects.len();
        self.held += held;
        held
    }
}

/// Stands for the bytes of a map: tests that run at the same time get temp files of their own.
fn own_name(name: &str) -> Vec<u8> {
    format!("{name} {} {:?}", std::process::id(), std::thread::current().id()).into_bytes()
}

/// A line as `file.rs` gives it to the own reader: without a comment, `None` when nothing is left.
pub(crate) fn logical(content: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(content);
    let text = match text.find("//") {
        Some(i) => &text[..i],
        None => &text,
    };
    let text = text.trim_end();
    (!text.trim().is_empty() && !(text.starts_with('[') && text.ends_with(']'))).then(|| text.to_string())
}

/// The timing lines and the notes of a map.
fn map_lines(path: &Path) -> (Vec<String>, Vec<String>) {
    let file = OsuFile::read(std::fs::read(path).unwrap()).file;
    let (mut timing_points, mut hit_objects) = (Vec::new(), Vec::new());
    let mut section = Vec::new();
    for line in file.lines() {
        if line.content().starts_with(b"[") {
            section = line.content().trim_ascii_end().to_vec();
        } else if let Some(text) = logical(line.content()) {
            match section.as_slice() {
                b"[TimingPoints]" => timing_points.push(text),
                b"[HitObjects]" => hit_objects.push(text),
                _ => {}
            }
        }
    }
    (timing_points, hit_objects)
}

fn compare_map(sum: &mut Sum, path: &Path) {
    let (timing_points, hit_objects) = map_lines(path);
    sum.compare(&timing_points, &hit_objects, &path.display().to_string());
}

/// Every map in `tests/fixtures`, folders included.
pub(crate) fn fixture_maps() -> Vec<PathBuf> {
    let mut folders = vec![dawsu_test_support::workspace_root().join("tests/fixtures")];
    let mut maps = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.path().extension().is_some_and(|e| e == "osu") {
                maps.push(entry.path());
            }
        }
    }
    maps.sort();
    maps
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

fn holds_timing_line(line: &str) -> bool {
    Sum::default().compare(&owned(&[line]), &[], line) == 1
}

fn holds_note(line: &str) -> bool {
    Sum::default().compare(&[], &owned(&[line]), line) == 1
}

// The lines of the maps that the two plan reviews and the owner's own cases asked about.
const TIMING_CASES: &[&str] = &[
    "0,500",
    "0,500,4,1,0,60,1,0",
    "10,500,4",
    "20,500,0,1,0,60,1,0",
    "1000,-100,4,2.5,0,70,0,0",
    "1100,-100,4,2,1,70, 1,0",
    "1200,NaN,4,2,1,70,1,0",
    "1300,NaN,4,2,1,70,0,0",
    "1400,nan,4,2,1,70,0,0",
    "1500,-100.000000,4,2,1,70,0,0",
    "1600.75,-66.66666666666667,4,2,1,70,0,0",
    "1700,0.00005,4,2,1,70,0,0",
    "1800,-100,4,2,1,70,0,0,9",
    "1900,-100,4,2,1,70,0,0",
];
const NOTE_CASES: &[&str] = &[
    "256,192,500,1,0,0:0:0:0:",
    "256,192,600,1,0,0:0:0:0:a\u{1a}b.wav",
    "256,192,800,1,0,0:0:0:0:a\0b.wav",
    "256.5,192.25,1000.75,1,0,0:0:0:0:",
    "100,100,2000,2,0,B|150:150|200:200|P|250:250|300:200,1,140,0|0,0:0|0:0,0:0:0:0:",
    "100,100,3000,2,0,L|200:100,2,100,0|0|0,0:0:0:0:piano-c4.wav||1:2:3:40:piano-e4.wav,0:0:0:0:",
    "100,100,1000,2,0,L|200:100,1,100,0|0,0:0:0:0:piano-c4.wav|0:0:0:0:piano-e4.wav,0:0:0:0:",
    "256,192,500,1.0,0,0:0:0:0:",
    "256,192,1100,1,0",
    "256,192,1200,1,0,0:0:0",
    "256,192,1300,1,0,0:0:0:70:kick.wav",
    "100,100,2000,2,0,,1,100",
    "100,100,2100,2,0,L|200:100,1000000000,100",
    "100,100,2200,138,0,L|200:100,1,100",
    "100,100,2300,3,0,L|200:100,1,100",
    "100,100,2400,2,0,B|1e30:NaN|3:4,1,100",
    "100,100,2500,2,0,L|200:100,1,100,2.5|8,0:0|0:0,0:0:0:0:",
    "100,100,2600,2,0,L|200:100,2,100,0|0|0,1:2||3:4,0:0:0:0:",
    "100,100,2700,2,0,L|200:100,1,100,0|0,0:0:0:0:piano-c4.wav|0:0:0:0:piano-e4.wav,0:0:0:0:",
    "100,100,2800,2,0,B|260:270|L|300:300,1,100",
    "100,100,2900,2,0,L|200:100,1,100",
    "256,192,3000,12,0,3500.5,0:0:0:0:",
    "64,192,3600,128,0,4000.875:1:2:7:30:kick.wav",
    "64,192,3700,128,0,4100:1:2:7:30:kick.wav",
    "64,192,3800,128,0",
    "200000,192,3900,1,0,0:0:0:0:",
    "256,192,4000,0,0,0:0:0:0:",
    "256,192,99999999999,1,0,0:0:0:0:",
    "256,192",
];

#[test]
fn the_cases_of_the_reviews_have_no_wrong_value() {
    let mut sum = Sum::default();
    sum.compare(&owned(TIMING_CASES), &owned(NOTE_CASES), "review cases");
    sum.print("Review cases");
    assert!(sum.held > 0);
}

#[test]
fn pamuso_holds_normal_lines_of_every_kind() {
    for line in ["0,500", "0,500,4,1,0,60,1,0", "1900,-66.6666666666667,4,2,1,70,0,1"] {
        assert!(holds_timing_line(line), "{line}");
    }
    for line in [
        "256,192,1100,1,0",
        "256,192,1300,5,8,1:2:3:70:太鼓 🥁.wav",
        "256,192,3000,12,0,3500,0:0:0:0:",
        "64,192,3700,128,0,4100:1:2:7:30:kick.wav",
        "100,100,2900,2,0,L|200:100,1,100",
        "100,100,2900,6,2,P|150:80|200:100,2,100.5,2|0|8,1:2|0:0|3:1,1:2:0:0:",
    ] {
        assert!(holds_note(line), "{line}");
    }
}

/// osu! refuses -2147483648, which pamuso reads and writes back like any other number.
#[test]
fn the_lowest_whole_number_is_not_pamusos() {
    for line in ["0,500,4,-2147483648,0,60,1,0", "0,500,4,1,0,60,1,-2147483648", "-2147483648,500,4,1,0,60,1,0"] {
        assert!(!holds_timing_line(line), "{line}");
    }
    for line in [
        "256,192,-2147483648,1,0,0:0:0:0:",
        "256,192,500,1,-2147483648,0:0:0:0:",
        "256,192,500,1,0,-2147483648:0:0:0:",
        "256,192,500,8,0,-2147483648,0:0:0:0:",
        "100,100,2900,2,0,L|200:100,-2147483648,100",
        "100,100,2900,2,0,L|200:100,1,100,0|0,-2147483648:0|0:0,0:0:0:0:",
    ] {
        assert!(!holds_note(line), "{line}");
    }
}

#[test]
fn the_test_maps_have_no_wrong_value() {
    let mut sum = Sum::default();
    let maps = fixture_maps();
    for path in &maps {
        compare_map(&mut sum, path);
    }
    sum.print(&format!("{} test maps", maps.len()));
    assert!(maps.len() > 30 && sum.percent() > 90.0);
}

#[test]
fn the_real_maps_have_no_wrong_value() {
    let Some(maps) = dawsu_test_support::corpus_files() else { return };
    let mut sum = Sum::default();
    for (_, path) in &maps {
        compare_map(&mut sum, path);
    }
    sum.print(&format!("{} real maps", maps.len()));
    assert!(sum.percent() >= 99.0);
}

/// A small random number generator (xorshift), so that every run damages the same lines the same way.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}

/// The line with one to three faults: a field replaced, removed or doubled, a letter removed or added.
pub(crate) fn damage(rng: &mut Rng, line: &str) -> String {
    const FIELDS: &[&str] = &[
        "",
        " 5",
        "5 ",
        "+5",
        "007",
        "1.0",
        "1e3",
        "-0",
        "0",
        "-1",
        "99999999999",
        "-99999999999",
        "-2147483648",
        "2147483647",
        "nan",
        "NaN",
        "inf",
        "0x10",
        "3",
        "12",
        "130",
        "255",
        "9001",
        "131073",
        "0.1",
        "1000.5",
        "abc",
        "1:2",
        "0:0:0:0:",
        "1:2:3:40:kick.wav",
        "2|0",
        "B|1:2|L|3:4",
    ];
    const LETTERS: &[u8] = b" 0123456789-+.,,::||//eENaBCLP\"[]x";
    let mut line = line.to_string();
    for _ in 0..1 + rng.below(3) {
        let mut fields: Vec<&str> = line.split(',').collect();
        let mut letters: Vec<char> = line.chars().collect();
        let i = rng.below(fields.len());
        line = match rng.below(6) {
            0 | 1 => {
                fields[i] = FIELDS[rng.below(FIELDS.len())];
                fields.join(",")
            }
            2 => {
                fields.remove(i);
                fields.join(",")
            }
            3 => {
                fields.insert(i, fields[i]);
                fields.join(",")
            }
            4 if !letters.is_empty() => {
                letters.remove(rng.below(letters.len()));
                letters.into_iter().collect()
            }
            _ => {
                letters.insert(rng.below(letters.len() + 1), LETTERS[rng.below(LETTERS.len())] as char);
                letters.into_iter().collect()
            }
        };
    }
    line
}

/// Compares 200,000 damaged lines of the test maps.
fn compare_damaged_lines(what: &str) {
    let (mut timing_points, mut hit_objects) = (owned(TIMING_CASES), owned(NOTE_CASES));
    for path in fixture_maps() {
        let (more_timing_points, more_hit_objects) = map_lines(&path);
        timing_points.extend(more_timing_points);
        hit_objects.extend(more_hit_objects);
    }
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut damaged = |lines: &[String], count: usize| -> Vec<String> {
        let mut out = Vec::new();
        while out.len() < count {
            let line = &lines[rng.below(lines.len())];
            out.extend(logical(damage(&mut rng, line).as_bytes()));
        }
        out
    };
    let mut sum = Sum::default();
    while sum.lines < 200_000 {
        let held = sum.compare(&damaged(&timing_points, 1000), &damaged(&hit_objects, 1000), "damaged lines");
        assert!(held > 0, "pamuso gave up on a whole round");
    }
    sum.print(what);
}

#[test]
fn damaged_lines_have_no_wrong_value() {
    compare_damaged_lines("Damaged lines");
}

/// Switches the whole process to a number format with a decimal comma. `false` when the system has none.
fn use_decimal_comma() -> bool {
    unsafe extern "C" {
        fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
    }
    const NAMES: [&CStr; 5] = [c"de-DE", c"de_DE.UTF-8", c"de_DE", c"fr_FR.UTF-8", c"fr_FR"];
    // LC_NUMERIC is 1 on Linux, 4 on Windows and macOS.
    let numeric = if cfg!(target_os = "linux") { 1 } else { 4 };
    // SAFETY: the names end with a zero, and no other thread of the process uses C's number format meanwhile.
    NAMES.iter().any(|name| unsafe { !setlocale(numeric, name.as_ptr()).is_null() })
}

/// Runs the test `name` of this file again in a process of its own. `true`: this is that process.
fn is_own_process(name: &str) -> bool {
    const CHILD: &str = "DAWSU_PAMUSO_OWN_PROCESS";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("pamuso::tests::{name}");
        let child = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name, "--nocapture"]).env(CHILD, "1").output().unwrap();
        println!("{}{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
        assert!(child.status.success());
        return false;
    }
    true
}

/// In its own process, because the number format belongs to the whole process.
#[test]
fn a_decimal_comma_changes_no_value() {
    if !is_own_process("a_decimal_comma_changes_no_value") {
        return;
    }
    if !use_decimal_comma() {
        println!("skipped: this system has no number format with a decimal comma");
        return;
    }
    assert!(!holds_timing_line("0,333.33,4,1,0,60,1,0"), "the decimal comma is not in use");
    // Read as the time 1000.5, and written back with the same letters.
    assert!(!holds_timing_line("1000,5,4,1,0,60,1,0"));
    let mut sum = Sum::default();
    sum.compare(&owned(TIMING_CASES), &owned(NOTE_CASES), "review cases");
    for path in fixture_maps() {
        compare_map(&mut sum, &path);
    }
    for (_, path) in dawsu_test_support::corpus_files().unwrap_or_default() {
        compare_map(&mut sum, &path);
    }
    sum.print("Decimal comma, maps");
    compare_damaged_lines("Decimal comma, damaged lines");
}

#[test]
fn only_names_with_a_checksum_are_temp_files() {
    let checksum = dawsu_test_support::sha256_hex(b"map");
    for name in ["_{}.temp", "_{}_answer.temp", "_{}_9.temp", "_{}_9_answer.temp"] {
        assert!(crate::is_temp_file(&name.replace("{}", &checksum)), "{name}");
    }
    for name in ["_{}", "{}.temp", "_{}.osu", "__{}.temp"] {
        assert!(!crate::is_temp_file(&name.replace("{}", &checksum)), "{name}");
    }
    assert!(!crate::is_temp_file("_left.temp") && !crate::is_temp_file(&format!("_{}.temp", &checksum[1..])));
    assert!(!crate::is_temp_file(&format!("_{}.temp", "太".repeat(30))));
}

/// In its own process, because the first folder counts for the whole process.
#[test]
fn the_temp_file_is_named_after_the_map_in_the_folder_that_was_set() {
    if !is_own_process("the_temp_file_is_named_after_the_map_in_the_folder_that_was_set") {
        return;
    }
    let scratch = dawsu_test_support::Scratch::new("pamuso-own-folder");
    let folder = scratch.path("temp");
    std::fs::create_dir(&folder).unwrap();
    crate::set_temp_folder(folder.clone());
    crate::set_temp_folder(scratch.path("a later call"));

    let map = b"osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,60,1,0\n\n[HitObjects]\n256,192,500,1,0,0:0:0:0:\n".to_vec();
    let file_of = |bytes: &[u8]| Some(folder.join(format!("_{}.temp", dawsu_test_support::sha256_hex(bytes))));
    let mut file = OsuFile::read(map.clone()).file;
    assert_eq!(super::FILE.take(), file_of(&map), "read");
    let note = file.hit_objects()[0].line();
    file.set_field(note, 2, "600").unwrap();
    assert_eq!(file.bytes_to_write(), file.to_bytes());
    assert_eq!(super::FILE.take(), file_of(&file.to_bytes()), "bytes_to_write names the file after the edited map");
    OsuFile::read(b"osu file format v14\n\n[General]\nMode: 0\n".to_vec());
    assert_eq!(super::FILE.take(), None, "no line for pamuso, no checksum and no file");
    assert!(holds_timing_line("0,500,4,1,0,60,1,0"));
    assert!(dawsu_test_support::file_names(&folder).is_empty());

    // Without the folder the own reader takes every line.
    std::fs::remove_dir(&folder).unwrap();
    assert!(!holds_timing_line("0,500,4,1,0,60,1,0"));
    let without = OsuFile::read(map.clone());
    let own = OsuFile::from_bytes(map);
    assert!(without.warnings.is_empty());
    assert_eq!((without.file.timing_points(), without.file.hit_objects()), (own.timing_points(), own.hit_objects()));
    assert_eq!(without.file.bytes_to_write(), own.to_bytes());
}
