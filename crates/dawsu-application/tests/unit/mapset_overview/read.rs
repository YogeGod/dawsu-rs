use super::*;
use dawsu_foundation::{SampleIdentity, SongTime};

#[test]
fn overview_counts_nonempty_moments_without_merging_equal_times_or_changing_the_difficulty_kind() {
    let text = "osu file format v14\n[Metadata]\nVersion:Normal\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,500,1,0,0:0:0:0:\n";
    let file = OsuFile::read(text.as_bytes().to_vec()).file;
    let Decompiled::Done(mut h) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("standard map") };
    let row = |h: &Hitsounds| summary(Path::new("Normal.osu"), &file, RowStatus::Ready, Some(h));
    let id = dawsu_hitsounding::MomentId(0);
    for lane in h.moment(id).hits().cloned().collect::<Vec<_>>() {
        h.remove_hit(id, &lane);
    }
    assert!(row(&h).hits.is_empty(), "the empty object has nothing to export");
    assert!(!row(&h).is_hs, "the gameplay object is still there");
    for time in [1000.0, 1000.0, 1000.25] {
        let id = h.add_moment(SongTime::from_ms(time), 70);
        for name in ["kick.wav", "hat.wav"] {
            h.add_hit(id, SampleIdentity::File(name.into()));
        }
    }
    let row = row(&h);
    assert_eq!(row.hits.iter().map(|hit| hit.0).collect::<Vec<_>>(), [1000.0, 1000.0, 1000.25]);
    assert!(row.hits.iter().all(|hit| hit.lanes().count() == 2));
    assert_eq!(h.moments().len(), 4, "Overview leaves every source moment intact");
}
