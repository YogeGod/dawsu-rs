use super::*;

fn slot(set: SampleSet, sound: Hitsound) -> SlotKey {
    SlotKey { set, sound }
}

fn mix(name: &str) -> SlotContent {
    SlotContent::Mix { layers: vec![(format!("file:{name}"), 100)] }
}

#[test]
fn sounds_share_a_custom_index_until_two_want_the_same_name() {
    let r1 = BTreeMap::from([(slot(SampleSet::Drum, Hitsound::Normal), mix("kick.wav"))]);
    let r2 = BTreeMap::from([(slot(SampleSet::Drum, Hitsound::Clap), mix("snare.wav"))]);
    let r3 = BTreeMap::from([(slot(SampleSet::Drum, Hitsound::Normal), mix("kick2.wav"))]);

    let pool = CustomIndexPool::build_schema(&[r1.clone(), r2.clone(), r3.clone()], None, 1, true).unwrap();
    assert_eq!(pool.buckets.len(), 2, "kick + snare share index 1; kick2 needs index 2");
    assert_eq!(pool.buckets[0].index, 1);
    assert_eq!(pool.buckets[1].index, 2);
    assert!(pool.buckets[0].fits(&r1));
    assert!(pool.buckets[0].fits(&r2));
    assert!(pool.buckets[1].fits(&r3));

    // When no new index is allowed, a clash is refused.
    let r1 = BTreeMap::from([(slot(SampleSet::Normal, Hitsound::Normal), mix("a.wav"))]);
    let r2 = BTreeMap::from([(slot(SampleSet::Normal, Hitsound::Normal), mix("b.wav"))]);
    let saved = CustomIndexPool::build_schema(std::slice::from_ref(&r1), None, 1, true).unwrap();
    let locked_ok = CustomIndexPool::build_schema(&[r1], Some(&saved), 1, false);
    assert!(locked_ok.is_ok());
    let locked_err = CustomIndexPool::build_schema(&[r2], Some(&saved), 1, false);
    assert!(locked_err.is_err());
}

#[test]
fn longest_run_assignment_minimizes_index_switches() {
    let kick = BTreeMap::from([(slot(SampleSet::Drum, Hitsound::Normal), mix("kick.wav"))]);
    let clap_a = BTreeMap::from([(slot(SampleSet::Drum, Hitsound::Clap), mix("clap_a.wav"))]);
    let clap_b = BTreeMap::from([(slot(SampleSet::Drum, Hitsound::Clap), mix("clap_b.wav"))]);

    let mut b1 = CustomIndexBucket { index: 1, slots: BTreeMap::new() };
    b1.merge_in(&kick);
    b1.merge_in(&clap_a);
    let mut b2 = CustomIndexBucket { index: 2, slots: BTreeMap::new() };
    b2.merge_in(&kick);
    b2.merge_in(&clap_b);
    let pool = CustomIndexPool { first_index: 1, buckets: vec![b1, b2] };

    let seq = vec![kick.clone(), clap_b.clone(), kick.clone(), clap_b.clone()];
    let assigned = pool.assign_longest_runs(&seq).unwrap();
    assert_eq!(assigned, vec![2, 2, 2, 2], "picks bucket 2 once for entire 4-hit run");
}

#[test]
fn addition_only_normal_resolves_all_six_policies() {
    assert_eq!(AdditionOnlyNormal::Difficulty.resolve_normal_set(SampleSet::Soft, SampleSet::Drum), Some(SampleSet::Soft));
    assert_eq!(AdditionOnlyNormal::AdditionsSet.resolve_normal_set(SampleSet::Soft, SampleSet::Drum), Some(SampleSet::Drum));
    assert_eq!(AdditionOnlyNormal::SkinNormal.resolve_normal_set(SampleSet::Soft, SampleSet::Drum), Some(SampleSet::Normal));
    assert_eq!(AdditionOnlyNormal::SkinSoft.resolve_normal_set(SampleSet::Normal, SampleSet::Drum), Some(SampleSet::Soft));
    assert_eq!(AdditionOnlyNormal::SkinDrum.resolve_normal_set(SampleSet::Normal, SampleSet::Soft), Some(SampleSet::Drum));
    assert_eq!(AdditionOnlyNormal::Silent.resolve_normal_set(SampleSet::Normal, SampleSet::Drum), None);
}
