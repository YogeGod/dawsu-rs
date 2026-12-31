use super::*;
use dawsu_test_support::Scratch;
use std::cell::Cell;

#[test]
fn only_a_finished_check_of_files_in_the_mapset_proves_anything() {
    let scratch = Scratch::new("verified-export-lanes");
    let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
    std::fs::create_dir(&mapset).unwrap();
    let mut record = ExportOwnershipManifest::default();
    let mut lanes = Vec::new();
    for name in ["soft-hitclap7.wav", "dawsu-mix-a.wav", "normal-slidertick4.wav", "gone.wav"] {
        if name != "gone.wav" {
            std::fs::write(mapset.join(name), name).unwrap();
        }
        record.owned_samples.insert(name.into(), sha256_hex(name.as_bytes()));
        let identity = read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.into()));
        lanes.push(Lane { identity, source: LaneSource::File(name.into()) });
    }
    std::fs::write(scratch.path("outside.wav"), "outside").unwrap();
    record.owned_samples.insert("../outside.wav".into(), sha256_hex(b"outside"));
    lanes.push(Lane { identity: SampleIdentity::File("../outside.wav".into()), source: LaneSource::File("../outside.wav".into()) });
    crate::export_manifest::save_manifest(&data, &mapset, &record).unwrap();
    let files: Vec<_> = record.owned_samples.keys().cloned().collect();
    let check = |pending: &Pending, cancel: &dyn Fn() -> bool| verified(&data, &mapset, &files, pending, &lanes, cancel);

    let certain = BTreeSet::from([lanes[0].identity.clone(), lanes[1].identity.clone()]);
    assert_eq!(check(&Pending::default(), &|| false), certain, "slider, missing and outside files are no such rows");
    // Stopped at any point, it says nothing instead of half of it.
    let calls = Cell::new(0_u32);
    let count = || {
        calls.set(calls.get() + 1);
        false
    };
    check(&Pending::default(), &count);
    for stop in 0..calls.get() {
        let left = Cell::new(stop);
        let cancel = || left.replace(left.get().saturating_sub(1)) == 0;
        assert!(check(&Pending::default(), &cancel).is_empty(), "stopped at {stop}");
    }
    // A write that starts during the check makes it worthless.
    let (_, journal) = crate::original_snapshot::acquire_for_save(&data, &mapset).unwrap();
    let write = || {
        std::fs::write(&journal, "{}").unwrap();
        false
    };
    assert!(check(&Pending::default(), &write).is_empty());
    std::fs::remove_file(&journal).unwrap();
    // A pending file plays from its kept copy, not from the mapset.
    let mut pending = Pending::for_mapset(&data, &mapset);
    pending.replace_in_place("soft-hitclap7.wav", b"new").unwrap();
    assert_eq!(check(&pending, &|| false), BTreeSet::from([lanes[1].identity.clone()]));
}
