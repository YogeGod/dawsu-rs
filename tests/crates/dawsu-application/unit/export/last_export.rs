use super::*;

const WRITTEN: &[u8] = b"osu file format v14\r\n[HitObjects]\r\n1,2,3,1,8,0:0:0:0:\r\n";

fn own() -> OwnChanges {
    OwnChanges::from_entries([((12, 0), Parts::CLAP), ((40, 1), Parts::VOLUME)])
}

#[test]
fn a_record_reads_back_as_it_was_written() {
    let record = encode(WRITTEN, &own()).unwrap();
    let (file, changes) = decode(&record).unwrap();
    assert_eq!(file.to_bytes(), WRITTEN);
    assert_eq!(changes, own());
    assert_eq!(checked(&record).unwrap(), record);
}

#[test]
fn a_damaged_or_newer_record_counts_as_none() {
    let record = encode(WRITTEN, &own()).unwrap();
    for at in [record.len() - 5, 12] {
        let mut damaged = record.clone();
        damaged[at] ^= 1;
        assert!(decode(&damaged).is_none(), "byte {at}");
    }
    assert!(decode(&record[..record.len() - 1]).is_none(), "cut off");
    assert!(decode(b"").is_none());
    let text = String::from_utf8(record).unwrap();
    assert!(decode(text.replacen("\"version\":1", "\"version\":2", 1).as_bytes()).is_none(), "newer");
    assert!(checked(text.replacen("\"version\":1", "\"version\":2", 1).as_bytes()).unwrap_err().contains("Unsupported version"));
    assert!(decode(text.replacen("[12,0,8]", "[12,0,128]", 1).as_bytes()).is_none(), "a part this version does not know");
}

#[test]
fn records_belong_to_a_mapset_and_a_name_without_case() {
    let (data, a, b) = (Path::new("data"), Path::new("maps/a"), Path::new("maps/b"));
    let record = |mapset: &Path, name: &str| path(data, &mapset.join(name)).unwrap();
    assert_eq!(record(a, "X [Hard].osu"), record(a, "x [hard].OSU"));
    assert_ne!(record(a, "X [Hard].osu"), record(a, "X [Easy].osu"));
    assert_ne!(record(a, "X [Hard].osu"), record(b, "X [Hard].osu"));
}
