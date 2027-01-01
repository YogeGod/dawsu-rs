//! `OsuFile::hit_objects` is parsed once and kept until an edit (perf/hit-placement): after every
//! kind of edit it must equal a fresh parse of the edited file.

use dawsu_osu_format::{HitObject, OsuFile};

const MAP: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,5,2,0:0:0:0:\n100,100,3000,2,0,B|200:100,1,100\n";

/// A fresh parse of `file`'s current text, with `file`'s line ids.
fn fresh(file: &OsuFile) -> Vec<HitObject> {
    file.as_written().hit_objects()
}

fn assert_current(file: &OsuFile, what: &str) {
    assert_eq!(file.hit_objects(), fresh(file), "after {what}");
    assert_eq!(&*file.hit_objects_shared(), fresh(file).as_slice(), "shared, after {what}");
}

#[test]
fn hit_objects_follow_every_edit() {
    let mut file = OsuFile::read(MAP.as_bytes().to_vec()).file;
    assert_eq!(file.hit_objects().len(), 3);
    assert_current(&file, "read");

    let first = file.hit_objects()[0].line();
    file.set_field(first, 2, "1500").unwrap();
    assert_eq!(file.hit_objects()[0].time(), 1500.0);
    assert_current(&file, "set_field");

    let added = file.insert_hit_object("256,192,4000,1,8,0:0:0:0:");
    assert_eq!(file.hit_objects().len(), 4);
    assert_current(&file, "insert_hit_object");

    let snapshot = file.snapshot_line(first).unwrap();
    file.set_field(first, 4, "4").unwrap();
    file.hit_objects();
    file.restore_line(snapshot);
    assert_eq!(file.hit_objects()[0].hitsound(), 0);
    assert_current(&file, "restore_line");

    file.remove_hit_object(added).unwrap();
    assert_eq!(file.hit_objects().len(), 3);
    assert_current(&file, "remove_hit_object");

    let mark = file.append_hit_objects(&["256,192,5000,1,0,0:0:0:0:".to_owned()])[0];
    assert_eq!(file.hit_objects().len(), 4);
    file.remove_lines_added_since(mark);
    assert_current(&file, "remove_lines_added_since");

    file.set_value("General", "Mode", "0").unwrap();
    assert_current(&file, "set_value");

    file.remove_all_hit_objects();
    assert!(file.hit_objects().is_empty());
    assert!(file.hit_objects_shared().is_empty());

    {
        let mut file = OsuFile::read(MAP.as_bytes().to_vec()).file;
        let before = file.hit_objects();
        let copy = file.clone();
        file.remove_all_hit_objects();
        assert_eq!(copy.hit_objects(), before, "a copy keeps its own notes");
        assert!(file.hit_objects().is_empty(), "a copy keeps its own notes");
    }
}
