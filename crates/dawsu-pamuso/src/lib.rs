//! pamuso, Nisico's C library for osu! maps, behind one safe call: timing lines and notes in, pamuso's
//! values and its own text for each line out. pamuso reads and writes two temp files, gone when the call ends.
//! What pamuso reads can differ from osu!; which lines count as its own is decided by `dawsu-osu-format`.

use std::ffi::{CStr, CString, c_char, c_int};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

/// `pamuso_timingpoint`.
#[repr(C)]
#[derive(Debug)]
pub struct TimingPoint {
    pub time: f64,
    pub beat_length: f64,
    pub meter: c_int,
    pub sample_set: c_int,
    pub sample_index: c_int,
    pub volume: c_int,
    pub uninherited: bool,
    pub effects: c_int,
}

/// `pamuso_position`.
#[repr(C)]
#[derive(Debug)]
pub struct Position {
    pub x: c_int,
    pub y: c_int,
}

/// `pamuso_hitsample_set`.
#[repr(C)]
#[derive(Debug)]
pub struct SampleSet {
    pub normal_set: c_int,
    pub addition_set: c_int,
}

/// `pamuso_hitsample`.
#[repr(C)]
#[derive(Debug)]
pub struct HitSample {
    pub set: SampleSet,
    pub index: c_int,
    pub volume: c_int,
    filename: *const c_char,
}

impl HitSample {
    /// The file name, empty when the line has none.
    pub fn filename(&self) -> &[u8] {
        if self.filename.is_null() {
            return &[];
        }
        // SAFETY: only pamuso makes this pointer, from `strdup`. The value is only reachable through a `Reading`, which keeps it alive.
        unsafe { CStr::from_ptr(self.filename) }.to_bytes()
    }
}

/// `pamuso_slider`. All zero for a line that is no slider.
#[repr(C)]
#[derive(Debug)]
pub struct Slider {
    _curve_type: c_char,
    _curve_points: *const Position,
    _curve_points_count: usize,
    pub slides: c_int,
    pub visual_length: f64,
    edge_sounds: *const c_int,
    edge_sounds_count: usize,
    edge_sets: *const SampleSet,
    edge_sets_count: usize,
}

impl Slider {
    pub fn edge_sounds(&self) -> &[c_int] {
        // SAFETY: pamuso's own pointer and count, kept alive by the `Reading` this value is reached through.
        unsafe { slice(self.edge_sounds, self.edge_sounds_count) }
    }

    pub fn edge_sets(&self) -> &[SampleSet] {
        // SAFETY: as in `edge_sounds`.
        unsafe { slice(self.edge_sets, self.edge_sets_count) }
    }
}

/// `pamuso_hitobject`.
#[repr(C)]
#[derive(Debug)]
pub struct HitObject {
    pub position: Position,
    pub hit_time: c_int,
    pub end_time: c_int,
    pub type_bits: c_int,
    pub hitsounds: c_int,
    pub slider: Slider,
    pub sample: HitSample,
}

/// `dawsu_pamuso_reading` in `csrc/reading.c`.
#[repr(C)]
struct RawReading {
    timing_points: *const TimingPoint,
    timing_points_count: usize,
    hit_objects: *const HitObject,
    hit_objects_count: usize,
    text: *const u8,
    text_length: usize,
}

unsafe extern "C" {
    fn dawsu_pamuso_read(text: *const c_char, length: usize, input: *const c_char, output: *const c_char, taken: *mut bool) -> *mut RawReading;
    fn dawsu_pamuso_free(reading: *mut RawReading);
}

/// # Safety
/// `count` is 0, or `first` points to that many values, which stay unchanged for `'a`.
unsafe fn slice<'a, T>(first: *const T, count: usize) -> &'a [T] {
    if count == 0 || first.is_null() {
        return &[];
    }
    // SAFETY: the caller's promise.
    unsafe { std::slice::from_raw_parts(first, count) }
}

/// Where pamuso has a line: its place among pamuso's values, and in the text pamuso wrote.
struct Place {
    index: usize,
    text: Range<usize>,
}

/// pamuso's values in its own memory, freed on drop.
struct Values(NonNull<RawReading>);

impl Values {
    fn raw(&self) -> &RawReading {
        // SAFETY: `dawsu_pamuso_read` returned it, nothing changes it, and only `drop` frees it.
        unsafe { self.0.as_ref() }
    }

    /// The map as pamuso wrote it. It may hold a cut UTF-8 letter.
    fn written(&self) -> &[u8] {
        // SAFETY: the C side sets pointer and length together.
        unsafe { slice(self.raw().text, self.raw().text_length) }
    }
}

impl Drop for Values {
    fn drop(&mut self) {
        // SAFETY: from `dawsu_pamuso_read`, and freed only here.
        unsafe { dawsu_pamuso_free(self.0.as_ptr()) }
    }
}

/// What pamuso made of the lines given to [`read`].
pub struct Reading {
    values: Values,
    timing_points: Vec<Option<Place>>,
    hit_objects: Vec<Option<Place>>,
}

impl Reading {
    /// Timing line `i` of those given, with pamuso's own text for it. `None` when pamuso did not get it.
    pub fn timing_point(&self, i: usize) -> Option<(&TimingPoint, &[u8])> {
        let place = self.timing_points.get(i)?.as_ref()?;
        // SAFETY: pamuso's own array and count.
        let all = unsafe { slice(self.values.raw().timing_points, self.values.raw().timing_points_count) };
        Some((all.get(place.index)?, self.values.written().get(place.text.clone())?))
    }

    /// Note `i` of those given, with pamuso's own text for it. `None` when pamuso did not get it.
    pub fn hit_object(&self, i: usize) -> Option<(&HitObject, &[u8])> {
        let place = self.hit_objects.get(i)?.as_ref()?;
        // SAFETY: pamuso's own array and count.
        let all = unsafe { slice(self.values.raw().hit_objects, self.values.raw().hit_objects_count) };
        Some((all.get(place.index)?, self.values.written().get(place.text.clone())?))
    }
}

/// Lets pamuso read these lines and write them back. Lines it cannot take are left out. `None` when it
/// gave up or did not find exactly the lines it got, when a temp file failed, and when no line was left.
///
/// `file` names the temp file that pamuso reads, such as `_abc.temp`; it is only asked when a line is left.
/// The answer goes to `_abc_answer.temp`. When one of them is there already, `_abc_2.temp` is tried, up to `_9`.
pub fn read(timing_points: &[&str], hit_objects: &[&str], file: impl FnOnce() -> PathBuf) -> Option<Reading> {
    let mut text = String::from("osu file format v14\n\n[TimingPoints]\n");
    let given_timing_points = add_lines(&mut text, timing_points, plain);
    text.push_str("\n[HitObjects]\n");
    let given_hit_objects = add_lines(&mut text, hit_objects, |line| plain(line) && !lacks_path(line));

    if !given_timing_points.contains(&true) && !given_hit_objects.contains(&true) {
        return None;
    }

    let values = read_and_write_back(&text, &file())?;
    let (timing_text, hit_object_text) = written_lines(values.written());
    let timing_points = places(&given_timing_points, timing_text, values.raw().timing_points_count)?;
    let hit_objects = places(&given_hit_objects, hit_object_text, values.raw().hit_objects_count)?;
    Some(Reading { values, timing_points, hit_objects })
}

/// pamuso's values for a whole map, and the map as pamuso writes it.
fn read_and_write_back(text: &str, file: &Path) -> Option<Values> {
    with_files(file, |input, output, taken| {
        // SAFETY: pointer and length of `text`, two paths that end with a zero, and a flag. All outlive the
        // call. The C side copies what it keeps.
        unsafe { dawsu_pamuso_read(text.as_ptr().cast(), text.len(), input.as_ptr(), output.as_ptr(), taken) }
    })
}

/// Runs `call` with the names of the two temp files, and with the next names while they are taken.
fn with_files(file: &Path, call: impl Fn(&CStr, &CStr, &mut bool) -> *mut RawReading) -> Option<Values> {
    let name = file.file_stem()?.to_str()?;
    for number in 1..=9 {
        let name = if number == 1 { name.to_string() } else { format!("{name}_{number}") };
        let path = |end: &str| CString::new(file.with_file_name(format!("{name}{end}.temp")).to_str()?).ok();
        let mut taken = false;
        let raw = call(&path("")?, &path("_answer")?, &mut taken);
        if !taken {
            return NonNull::new(raw).map(Values);
        }
    }
    None
}

/// Adds the lines that `takes` accepts to `text`; says for each line whether it was added.
fn add_lines(text: &mut String, lines: &[&str], takes: impl Fn(&str) -> bool) -> Vec<bool> {
    let mut added = Vec::with_capacity(lines.len());
    for line in lines {
        let take = takes(line);
        if take {
            text.push_str(line);
            text.push('\n');
        }
        added.push(take);
    }
    added
}

/// One line of plain text that pamuso counts as a record: with a comma, and no header or comment.
fn plain(line: &str) -> bool {
    line.contains(',') && !line.starts_with('[') && !line.starts_with("//") && !line.bytes().any(|b| b < 0x20)
}

/// May be a slider without a path. A single one makes pamuso's writer give up on the whole map.
fn lacks_path(line: &str) -> bool {
    let mut fields = line.split(',').skip(3);
    let circle = matches!(fields.next(), Some("1" | "5"));
    !circle && fields.nth(1).is_none_or(str::is_empty)
}

/// The places of the timing lines and of the notes in the text pamuso wrote.
fn written_lines(text: &[u8]) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (mut timing_points, mut hit_objects) = (Vec::new(), Vec::new());
    let mut section: &[u8] = b"";
    let mut start = 0;
    for line in text.split(|b| *b == b'\n') {
        let range = start..start + line.len();
        start = range.end + 1;
        if line.starts_with(b"[") {
            section = line;
        } else if line.contains(&b',') {
            match section {
                b"[TimingPoints]" => timing_points.push(range),
                b"[HitObjects]" => hit_objects.push(range),
                _ => {}
            }
        }
    }
    (timing_points, hit_objects)
}

/// Gives each line pamuso got its place. `None` when a count does not fit.
fn places(given: &[bool], written: Vec<Range<usize>>, count: usize) -> Option<Vec<Option<Place>>> {
    let expected = given.iter().filter(|g| **g).count();
    if count != expected || written.len() != expected {
        return None;
    }
    let mut written = written.into_iter().enumerate();
    Some(given.iter().map(|g| if *g { written.next().map(|(index, text)| Place { index, text }) } else { None }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    unsafe extern "C" {
        fn dawsu_pamuso_layout(i: usize) -> usize;
        fn dawsu_pamuso_read_content(
            content: *const c_char,
            content_length: usize,
            text: *const c_char,
            length: usize,
            input: *const c_char,
            output: *const c_char,
            taken: *mut bool,
        ) -> *mut RawReading;
    }

    fn size_of_field<T, F>(_: fn(&T) -> &F) -> usize {
        size_of::<F>()
    }

    macro_rules! layout {
        ($($type:ident { $($field:ident),* })*) => {
            vec![$((stringify!($type).to_string(), size_of::<$type>()), $(
                (format!("{}.{} position", stringify!($type), stringify!($field)), offset_of!($type, $field)),
                (format!("{}.{} size", stringify!($type), stringify!($field)), size_of_field(|v: &$type| &v.$field)),
            )*)*]
        };
    }

    /// Lets pamuso read a file with `content` although it was promised `text`.
    fn read_other_file(content: &str, text: &str, file: &Path) -> Option<Values> {
        with_files(file, |input, output, taken| {
            // SAFETY: as in `read_and_write_back`.
            unsafe {
                dawsu_pamuso_read_content(content.as_ptr().cast(), content.len(), text.as_ptr().cast(), text.len(), input.as_ptr(), output.as_ptr(), taken)
            }
        })
    }

    #[test]
    fn a_failed_read_gives_nothing_and_leaves_no_file() {
        let scratch = dawsu_test_support::Scratch::new("pamuso-failed-read");
        let file = scratch.path("_map.temp");
        let text = "osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,60,1,0\n\n[HitObjects]\n1,1,1,1,0,0:0:0:0:\n2,2,2,1,0,0:0:0:0:\n";
        assert_eq!(read_other_file(text, text, &file).unwrap().raw().hit_objects_count, 2);
        assert!(read_other_file(&text[..text.len() - 20], text, &file).is_none(), "shorter");
        assert!(read_other_file(&format!("{text}3,3,3,1,0,0:0:0:0:\n"), text, &file).is_none(), "longer");
        assert!(read_other_file(&text.replace("2,2,2,1", "2 2 2 1"), text, &file).is_none(), "other text of the same length");
        assert!(read_other_file("", text, &file).is_none(), "empty");
        // A slider without a path: pamuso reads the file, then gives up in its writer.
        assert!(read_and_write_back("osu file format v14\n\n[HitObjects]\n100,100,2000,2,0,,1,100\n", &file).is_none());
        assert!(dawsu_test_support::file_names(scratch.dir()).is_empty());
    }

    #[test]
    fn c_and_rust_agree_on_every_field() {
        let rust = layout! {
            RawReading { timing_points, timing_points_count, hit_objects, hit_objects_count, text, text_length }
            TimingPoint { time, beat_length, meter, sample_set, sample_index, volume, uninherited, effects }
            Position { x, y }
            SampleSet { normal_set, addition_set }
            HitSample { set, index, volume, filename }
            Slider { slides, visual_length, edge_sounds, edge_sounds_count, edge_sets, edge_sets_count }
            HitObject { position, hit_time, end_time, type_bits, hitsounds, slider, sample }
        };
        for (i, (name, value)) in rust.iter().enumerate() {
            // SAFETY: takes any number.
            assert_eq!(unsafe { dawsu_pamuso_layout(i) }, *value, "{name}");
        }
        // SAFETY: as above.
        assert_eq!(unsafe { dawsu_pamuso_layout(rust.len()) }, usize::MAX, "C has more fields than Rust");
    }
}
