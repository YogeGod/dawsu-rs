//! Which lines count as pamuso's: those it writes back letter for letter, with values that osu! allows.
//! For every other line the answer is `None`, and `records` has to read it. A number format with a comma,
//! a failed temp file or a bug in pamuso can so only make fewer lines count, never change a value.

use crate::LineId;
use crate::number::{MAX_COORDINATE_VALUE, MAX_PARSE_VALUE};
use crate::records::{HitObject, HitSample, ObjectKind, SliderFields, TimingPoint, slider_nodes};
use dawsu_foundation::digest::sha256_hex;
use std::path::PathBuf;
use std::sync::OnceLock;

const CIRCLE: i32 = 1;
const SLIDER: i32 = 2;
const SPINNER: i32 = 8;
const HOLD: i32 = 128;

static TEMP_FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// The folder for the temp files that pamuso reads and writes. The first call counts. Without one it is
/// the system's temp folder.
pub fn set_temp_folder(folder: PathBuf) {
    let _ = TEMP_FOLDER.set(folder);
}

/// The temp file for a map: `_<checksum of the map>.temp`.
fn temp_file(map: &[u8]) -> PathBuf {
    let folder = TEMP_FOLDER.get().cloned().unwrap_or_else(std::env::temp_dir);
    let file = folder.join(format!("_{}.temp", sha256_hex(map)));
    #[cfg(test)]
    FILE.set(Some(file.clone()));
    file
}

/// Whether a file with this name is one of pamuso's temp files: `_`, a checksum, and `.temp` at the end.
/// Between them can be a number and `_answer`.
pub fn is_temp_file(name: &str) -> bool {
    let checksum = name.strip_prefix('_').and_then(|name| name.strip_suffix(".temp")).and_then(|name| name.as_bytes().get(..64));
    checksum.is_some_and(|checksum| checksum.iter().all(u8::is_ascii_hexdigit))
}

/// One entry per line given, `None` for a line that is not pamuso's.
type PerLine<T> = Vec<Option<T>>;

/// The timing lines and notes of `map` as pamuso reads them, in the order given.
pub(crate) fn read(map: &[u8], timing_points: &[(LineId, &str)], hit_objects: &[(LineId, &str)]) -> (PerLine<TimingPoint>, PerLine<HitObject>) {
    each(map, timing_points, hit_objects, |values, _| values, |values, _| values)
}

/// The timing lines and notes of `map` as pamuso writes them, without the empty fields it adds at the end.
pub(crate) fn write(map: &[u8], timing_points: &[(LineId, &str)], hit_objects: &[(LineId, &str)]) -> (PerLine<Vec<u8>>, PerLine<Vec<u8>>) {
    each(map, timing_points, hit_objects, |_, text| text.to_vec(), |_, text| text.to_vec())
}

/// Asks pamuso once. For each line it holds, `timing` or `note` gets the values and pamuso's text for the line.
fn each<T, N>(
    map: &[u8],
    timing_points: &[(LineId, &str)],
    hit_objects: &[(LineId, &str)],
    timing: impl Fn(TimingPoint, &[u8]) -> T,
    note: impl Fn(HitObject, &[u8]) -> N,
) -> (PerLine<T>, PerLine<N>) {
    fn texts<'a>(lines: &[(LineId, &'a str)]) -> Vec<&'a str> {
        lines.iter().map(|(_, text)| *text).collect()
    }
    #[cfg(test)]
    CALLS.set(CALLS.get() + 1);
    let Some(reading) = dawsu_pamuso::read(&texts(timing_points), &texts(hit_objects), || temp_file(map)) else {
        return (timing_points.iter().map(|_| None).collect(), hit_objects.iter().map(|_| None).collect());
    };
    let timing_points = timing_points.iter().enumerate().map(|(i, (id, line))| {
        let (values, written) = reading.timing_point(i)?;
        if same_timing_line(line, written) { Some(timing(timing_point(*id, line, values)?, &written[..line.len()])) } else { None }
    });
    let hit_objects = hit_objects.iter().enumerate().map(|(i, (id, line))| {
        let (values, written) = reading.hit_object(i)?;
        if same_note(line, written) { Some(note(hit_object(*id, line, values)?, &written[..line.len()])) } else { None }
    });
    (timing_points.collect(), hit_objects.collect())
}

/// What pamuso adds after the line itself, starting with a comma. `None` when it changed a letter.
fn added<'a>(line: &str, written: &'a [u8]) -> Option<&'a [u8]> {
    // The one whole number that pamuso can hold and osu! refuses.
    if line.contains("-2147483648") {
        return None;
    }
    written.strip_prefix(line.as_bytes()).filter(|rest| rest.is_empty() || rest.starts_with(b","))
}

/// The line itself, or the line plus pamuso's defaults for the fields it leaves out. More than eight fields
/// mean a number format with a comma: `1000,5,4,1,0,60,1,0` is then read with the time 1000.5.
fn same_timing_line(line: &str, written: &[u8]) -> bool {
    added(line, written).is_some() && written.split(|b| *b == b',').count() == 8
}

/// The line itself, or the line plus empty fields and an empty sample.
fn same_note(line: &str, written: &[u8]) -> bool {
    added(line, written).is_some_and(|rest| rest.split(|b| *b == b',').all(|field| field.is_empty() || field == b"0:0:0:0:"))
}

fn timing_point(line: LineId, text: &str, values: &dawsu_pamuso::TimingPoint) -> Option<TimingPoint> {
    let fields = text.split(',').count();
    let allowed = |v: f64| v.abs() <= MAX_PARSE_VALUE; // false for NaN
    if !allowed(values.time) || !allowed(values.beat_length) {
        return None;
    }
    Some(TimingPoint {
        line,
        time: values.time,
        beat_length: values.beat_length,
        meter: (fields > 2 && values.meter != 0).then_some(values.meter),
        sample_set: (fields > 3).then_some(values.sample_set),
        sample_index: (fields > 4).then_some(values.sample_index),
        volume: (fields > 5).then_some(values.volume),
        uninherited: values.uninherited,
        // pamuso keeps only these two bits. It writes a line with any other bit differently, so none gets here.
        effects: (fields > 7).then_some(i32::from(values.effects.kiai) | i32::from(values.effects.omit_barline) << 3),
        field_count: fields,
    })
}

fn hit_object(line: LineId, text: &str, values: &dawsu_pamuso::HitObject) -> Option<HitObject> {
    let fields: Vec<&str> = text.split(',').collect();
    let (x, y, type_bits) = (values.position.x, values.position.y, values.type_bits);
    let allowed = |v: f64| v.abs() <= MAX_COORDINATE_VALUE; // false for NaN
    if fields.len() < 5 || type_bits < 0 || !allowed(x.into()) || !allowed(y.into()) {
        return None;
    }
    let filled = |i: usize| fields.get(i).is_some_and(|field| !field.is_empty());
    let end = f64::from(values.end_time);
    // Exactly one kind: osu! and pamuso read a line with two kinds differently.
    let (kind, hit_sample) = match type_bits & (CIRCLE | SLIDER | SPINNER | HOLD) {
        CIRCLE if fields.len() <= 6 => (ObjectKind::Circle, sample(fields.get(5), 4, values)?),
        SPINNER if (6..=7).contains(&fields.len()) => (ObjectKind::Spinner { end }, sample(fields.get(6), 4, values)?),
        // The end time stands before the sample, in the same field.
        HOLD if fields.len() == 6 && filled(5) => (ObjectKind::Hold { end }, sample(fields.get(5), 5, values)?),
        SLIDER if (7..=11).contains(&fields.len()) => {
            let slider = &values.slider;
            if slider.slides > 9000 || !allowed(slider.visual_length) {
                return None;
            }
            let edge_set = |set: &dawsu_pamuso::SampleSet| {
                Some(HitSample { normal_set: set.normal_set, addition_set: set.addition_set, index: 0, volume: 0, filename: None })
            };
            let kind = ObjectKind::Slider(SliderFields {
                curve: fields[5].to_string(),
                slides: slider.slides,
                length: (fields.len() > 7).then_some(slider.visual_length),
                edge_sounds: filled(8).then(|| slider.edge_sounds().iter().map(i32::to_string).collect()),
                edge_sets: filled(9).then(|| slider.edge_sets().iter().take(slider_nodes(slider.slides)).map(edge_set).collect()),
            });
            (kind, sample(fields.get(10), 4, values)?)
        }
        _ => return None,
    };
    Some(HitObject {
        line,
        x: x as f32,
        y: y as f32,
        time: f64::from(values.hit_time),
        type_bits,
        hitsound: values.hitsounds,
        kind,
        hit_sample,
        field_count: fields.len(),
    })
}

/// The sample of a note whose sample field is `field`: `Some(None)` when it has none. `None` when it is
/// not whole, that is without exactly `colons` colons, or has a volume osu! would change.
fn sample(field: Option<&&str>, colons: usize, values: &dawsu_pamuso::HitObject) -> Option<Option<HitSample>> {
    let Some(field) = field.filter(|field| !field.is_empty()) else { return Some(None) };
    let sample = &values.sample;
    if field.matches(':').count() != colons || sample.volume < 0 {
        return None;
    }
    let filename = std::str::from_utf8(sample.filename()).ok()?.to_string();
    Some(Some(HitSample {
        normal_set: sample.set.normal_set,
        addition_set: sample.set.addition_set,
        index: sample.index,
        volume: sample.volume,
        filename: Some(filename),
    }))
}

#[cfg(test)]
thread_local! {
    /// How often this thread asked pamuso, for the tests.
    pub(crate) static CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many lines this thread took over from pamuso, as values or as text, for the tests.
    pub(crate) static TAKEN_OVER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The temp file of the last call that needed one, for the tests.
    pub(crate) static FILE: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-osu-format/unit/pamuso/tests.rs"]
pub(crate) mod tests;
