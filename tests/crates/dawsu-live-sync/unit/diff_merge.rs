use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::reanchor::Reanchor;
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;

fn make_file(objects: &str) -> OsuFile {
    let raw = format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n{objects}"
    );
    OsuFile::read(raw.into_bytes()).file
}

fn dec(file: &OsuFile) -> Hitsounds {
    match decompile(file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("unexpected decompile outcome: {other:?}"),
    }
}

fn hit(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

/// Moves `target` onto `incoming` and applies `plan`, as dawsu! does.
fn apply_merge_to_hitsounds(target: &mut Hitsounds, incoming: &Hitsounds, plan: &ThreeWayMergeResult) {
    Reanchor::new(incoming).apply(target);
    apply_merge_edits(target, plan);
}

#[test]
fn non_overlapping_edits_merge_automatically_without_conflicts() {
    let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
    let sync_base = dec(&base_file);
    let mut current = sync_base.clone();

    // Local dawsu! edit at 1000 ms (adds Clap).
    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    current.add_hit(MomentId(0), clap.clone());

    // External osu!stable edit at 2000 ms (adds Whistle = bit 2) + adds a new circle at 3000 ms.
    let incoming_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:\r\n256,192,3000,1,4,0:0:0:0:\r\n");
    let incoming = dec(&incoming_file);

    let plan = compute_three_way_merge(&sync_base, &current, &incoming);
    assert!(!plan.has_conflicts());
    assert_eq!(plan.added_from_external_count, 1);
    assert_eq!(plan.orphaned_count, 0);

    apply_merge_to_hitsounds(&mut current, &incoming, &plan);
    let whistle = hit(SampleSet::Normal, Hitsound::Whistle);
    let finish = hit(SampleSet::Normal, Hitsound::Finish);

    // Local clap at 1000 ms preserved and still dirty.
    assert!(current.moment(MomentId(0)).has_hit(&clap));
    assert!(current.moment(MomentId(0)).is_changed());
    // External whistle at 2000 ms adopted and clean against new disk baseline.
    assert!(current.moment(MomentId(1)).has_hit(&whistle));
    assert!(!current.moment(MomentId(1)).is_changed());
    // Brand-new 3000 ms circle appended.
    assert_eq!(current.moments().len(), 3);
    assert!(current.moment(MomentId(2)).has_hit(&finish));
}

#[test]
fn same_moment_conflict_keeps_dawsu_by_default_and_supports_take_osu() {
    let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n");
    let sync_base = dec(&base_file);
    let mut current = sync_base.clone();

    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    let whistle = hit(SampleSet::Normal, Hitsound::Whistle);
    current.add_hit(MomentId(0), clap.clone());

    // External osu!stable edited the SAME 1000 ms circle (added Whistle).
    let incoming_file = make_file("256,192,1000,1,2,0:0:0:0:\r\n");
    let incoming = dec(&incoming_file);

    let plan = compute_three_way_merge(&sync_base, &current, &incoming);
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].moment_id, MomentId(0));

    apply_merge_to_hitsounds(&mut current, &incoming, &plan);
    // Default keeps dawsu!'s local Clap.
    assert!(current.moment(MomentId(0)).has_hit(&clap));
    assert!(!current.moment(MomentId(0)).has_hit(&whistle));

    // Choosing "Keep dawsu!" changes nothing.
    assert_eq!(apply_conflict_resolution(&mut current, &plan.conflicts, false), 0);
    assert!(current.moment(MomentId(0)).has_hit(&clap));

    // Choosing "Take osu!" adopts osu!'s Whistle and clears dirty flag against disk.
    assert_eq!(apply_conflict_resolution(&mut current, &plan.conflicts, true), 1);
    assert!(current.moment(MomentId(0)).has_hit(&whistle));
    assert!(!current.moment(MomentId(0)).has_hit(&clap));
    assert!(!current.moment(MomentId(0)).is_changed());
}

#[test]
fn deleted_objects_preserve_unsaved_local_hits_as_orphans_and_clear_clean_ones() {
    let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");
    let sync_base = dec(&base_file);
    let mut current = sync_base.clone();

    // Unsaved local edit on 2000 ms (MomentId 1); 3000 ms (MomentId 2) stays untouched.
    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    current.add_hit(MomentId(1), clap.clone());

    // osu!stable deletes BOTH 2000 ms and 3000 ms circles.
    let incoming_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n");
    let incoming = dec(&incoming_file);

    let plan = compute_three_way_merge(&sync_base, &current, &incoming);
    assert_eq!(plan.orphaned_count, 1);
    assert_eq!(plan.orphaned_moments, vec![MomentId(1)]);
    assert_eq!(plan.deleted_clean_moments, vec![MomentId(2)]);

    apply_merge_to_hitsounds(&mut current, &incoming, &plan);
    // 2000 ms becomes Place::NoObject with unsaved Clap preserved!
    assert_eq!(current.moment(MomentId(1)).place(), Place::NoObject);
    assert!(current.moment(MomentId(1)).has_hit(&clap));
    assert!(current.moment(MomentId(1)).is_changed());

    // 3000 ms (unmodified deleted object) is cleared so it stays clean and inert.
    assert_eq!(current.moment(MomentId(2)).place(), Place::NoObject);
    assert!(current.moment(MomentId(2)).hits().next().is_none());
    assert!(!current.moment(MomentId(2)).is_changed());
}
