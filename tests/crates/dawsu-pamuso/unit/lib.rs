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
        unsafe { dawsu_pamuso_read_content(content.as_ptr().cast(), content.len(), text.as_ptr().cast(), text.len(), input.as_ptr(), output.as_ptr(), taken) }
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
        Effects { kiai, omit_barline }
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
