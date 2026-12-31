use super::*;

#[test]
fn start_index_below_two_clamps_to_two() {
    let empty = OsuFile::read(Vec::new()).file;
    let mut from_zero = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 0, BTreeMap::new());
    assert_eq!(from_zero.reserve().unwrap(), 2);
    let mut from_one = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 1, BTreeMap::new());
    assert_eq!(from_one.reserve_unclaimed().unwrap(), 2);
}

#[test]
fn has_contents_rejects_path_traversal_and_matches_in_root_files() {
    let scratch = dawsu_test_support::Scratch::new("mix-index-has-contents");
    let root = scratch.path("mapset");
    fs::create_dir(&root).unwrap();
    let outside = scratch.path("outside.wav");
    fs::write(&outside, b"SECRET").unwrap();
    fs::write(root.join("inside.wav"), b"INSIDE").unwrap();

    assert!(has_contents(&root, "inside.wav", b"INSIDE"));
    assert!(!has_contents(&root, "inside.wav", b"OTHER"));
    assert!(!has_contents(&root, "../outside.wav", b"SECRET"));
    assert!(!has_contents(&root, &outside.to_string_lossy(), b"SECRET"));
    assert!(!has_contents(&root, "missing.wav", b""));
}

/// An empty mapset folder, which goes when the `Scratch` does, and an empty map.
fn empty_mapset(name: &str) -> (dawsu_test_support::Scratch, std::path::PathBuf, OsuFile) {
    let scratch = dawsu_test_support::Scratch::new(name);
    let root = scratch.path("mapset");
    fs::create_dir(&root).unwrap();
    (scratch, root, OsuFile::read(Vec::new()).file)
}

#[test]
fn export_index_schema_keeps_unchanged_mix_indices_stable_across_reexports() {
    let (_scratch, root, empty) = empty_mapset("mix-index-schema-stability");

    let mix_a = vec![1u8, 2, 3, 4];
    let mix_b = vec![5u8, 6, 7, 8];
    let mix_new_earlier = vec![9u8, 10, 11, 12];

    // First export: mix_a and mix_b get custom indices 100 and 101.
    let mut first = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 100, BTreeMap::new());
    let (idx_a_1, reuse_a_1) = first.allocate(&root, &mix_a, MixFormat::Wav16).unwrap();
    let (idx_b_1, reuse_b_1) = first.allocate(&root, &mix_b, MixFormat::Wav16).unwrap();
    assert_eq!((idx_a_1, reuse_a_1), (100, false));
    assert_eq!((idx_b_1, reuse_b_1), (101, false));
    let schema_after_first = first.into_schema();
    assert_eq!(schema_after_first.get(&sha256_hex(&mix_a)), Some(&100));
    assert_eq!(schema_after_first.get(&sha256_hex(&mix_b)), Some(&101));

    // Second export in a clean folder: a brand-new mix is inserted EARLIER
    // in the timeline before mix_a and mix_b. With export_index_schema, mix_new_earlier skips
    // 100 and 101 (taking 102) so mix_a stays 100 and mix_b stays 101.
    let mut second = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 100, schema_after_first);
    let (idx_new, _) = second.allocate(&root, &mix_new_earlier, MixFormat::Wav16).unwrap();
    let (idx_a_2, _) = second.allocate(&root, &mix_a, MixFormat::Wav16).unwrap();
    let (idx_b_2, _) = second.allocate(&root, &mix_b, MixFormat::Wav16).unwrap();
    assert_eq!(idx_new, 102, "new mix inserted earlier must skip schema-claimed indices");
    assert_eq!(idx_a_2, 100, "unchanged mix_a keeps custom index 100");
    assert_eq!(idx_b_2, 101, "unchanged mix_b keeps custom index 101");

    // Also verify export-role allocation preserves custom indices across sessions.
    let waves_old = vec![(SampleSet::Soft, Hitsound::Clap, mix_a.clone())];
    let waves_new = vec![(SampleSet::Soft, Hitsound::Clap, mix_new_earlier.clone())];
    let mut exp1 = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());
    let (old_idx_1, _) = exp1.allocate_export(&root, &[], &waves_old, MixFormat::Wav16, &BTreeSet::new()).unwrap();
    assert_eq!(old_idx_1, 2);
    let exp_schema = exp1.into_schema();

    let mut exp2 = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, exp_schema);
    let (new_idx_2, _) = exp2.allocate_export(&root, &[], &waves_new, MixFormat::Wav16, &BTreeSet::new()).unwrap();
    let (old_idx_2, _) = exp2.allocate_export(&root, &[], &waves_old, MixFormat::Wav16, &BTreeSet::new()).unwrap();
    assert_eq!(new_idx_2, 3);
    assert_eq!(old_idx_2, 2);
}

#[test]
fn allocate_roles_packed_packs_compatible_fresh_slots_and_deduplicates_shared_files() {
    let (_scratch, root, empty) = empty_mapset("mix-index-pack-compatible");
    let folder = FolderIndex::new(&[]);
    let mut indexes = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());

    let m1_files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![1, 2, 3])];
    let m1_skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Clap), (SampleSet::Normal, Hitsound::Normal)]);
    let (idx1, reuse1, add1) = indexes.allocate_roles_packed(&root, &[], &folder, &m1_files, &m1_skin, true).unwrap();
    assert_eq!((idx1, reuse1, add1), (2, false, vec![0]));

    // Disjoint slot + identical shared slot packs onto index 2 and stages only the new file.
    let m2_files =
        vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![1, 2, 3]), (SampleSet::Soft, Hitsound::Finish, "wav".to_string(), vec![4, 5, 6])];
    let m2_skin = BTreeSet::from([(SampleSet::Normal, Hitsound::Normal)]);
    let (idx2, reuse2, add2) = indexes.allocate_roles_packed(&root, &[], &folder, &m2_files, &m2_skin, true).unwrap();
    assert_eq!((idx2, reuse2, add2), (2, false, vec![1]));

    // Different bytes on same slot splits to index 3.
    let m3_files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![9, 9, 9])];
    let (idx3, reuse3, add3) = indexes.allocate_roles_packed(&root, &[], &folder, &m3_files, &m2_skin, true).unwrap();
    assert_eq!((idx3, reuse3, add3), (3, false, vec![0]));
}

#[test]
fn allocate_roles_packed_enforces_bidirectional_skin_slots_and_hitnormal_rules() {
    let (_scratch, root, empty) = empty_mapset("mix-index-pack-conflicts");
    let folder = FolderIndex::new(&[]);
    let mut indexes = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());

    // M1 writes soft-hitwhistle, needs skin soft-hitclap.
    let m1_files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), vec![1])];
    let m1_skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Clap)]);
    assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m1_files, &m1_skin, true).unwrap().0, 2);

    // M2 writes soft-hitclap -> conflicts with M1's skin_slots -> must take index 3.
    let m2_files = vec![(SampleSet::Soft, Hitsound::Clap, "wav".to_string(), vec![2])];
    assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m2_files, &BTreeSet::new(), true).unwrap().0, 3);

    // M3 needs skin soft-hitwhistle -> conflicts with M1's written slot, compatible with index 3!
    let m3_files = vec![(SampleSet::Soft, Hitsound::Finish, "wav".to_string(), vec![3])];
    let m3_skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Whistle)]);
    assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m3_files, &m3_skin, true).unwrap().0, 3);

    // M4 writes normal-hitnormal -> conflicts with needs_skin_hitnormal on indexes 2 & 3 -> index 4.
    let m4_files = vec![(SampleSet::Normal, Hitsound::Normal, "wav".to_string(), vec![10])];
    assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m4_files, &BTreeSet::new(), false).unwrap().0, 4);

    // M5 writes soft-hitnormal -> single-hitnormal-set rule blocks index 4 -> index 5.
    let m5_files = vec![(SampleSet::Soft, Hitsound::Normal, "wav".to_string(), vec![11])];
    assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m5_files, &BTreeSet::new(), false).unwrap().0, 5);

    // M6 needs skin hitnormal -> cannot share index 4 or 5; shares index 2 cleanly.
    let m6_files: Vec<RoleOutput> = Vec::new();
    assert_eq!(indexes.allocate_roles_packed(&root, &[], &folder, &m6_files, &BTreeSet::new(), true).unwrap(), (2, false, vec![]));
}

#[test]
fn allocate_export_packs_disjoint_roles_and_seed_planned_roles_reuses_across_diffs() {
    let (_scratch, root, empty) = empty_mapset("mix-index-export-packing");
    let folder = FolderIndex::new(&[]);
    let prev = BTreeSet::new();

    // Generate/Export: compatible disjoint addition roles sharing the same hitnormal pack into index 2.
    let mut export_idx = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());
    let w1 = vec![(SampleSet::Normal, Hitsound::Normal, vec![1, 2, 3]), (SampleSet::Normal, Hitsound::Clap, vec![4, 5, 6])];
    let w2 = vec![(SampleSet::Normal, Hitsound::Normal, vec![1, 2, 3]), (SampleSet::Soft, Hitsound::Whistle, vec![10, 11])];
    assert_eq!(export_idx.allocate_export(&root, &[], &w1, MixFormat::default(), &prev).unwrap().0, 2);
    assert_eq!(export_idx.allocate_export(&root, &[], &w2, MixFormat::default(), &prev).unwrap().0, 2);
    // Conflicting normal-hitnormal bytes split to index 3.
    let w3 = vec![(SampleSet::Normal, Hitsound::Normal, vec![99])];
    assert_eq!(export_idx.allocate_export(&root, &[], &w3, MixFormat::default(), &prev).unwrap().0, 3);

    // Cross-difficulty seeding: Diff 2 sees Diff 1's staged index 2 and reuses it without duplicating.
    let mut diff2 = IndexedMixes::from_expected_file(BTreeSet::from([2]), &empty, 2, BTreeMap::new());
    diff2.seed_planned_roles(&[
        (2, SampleSet::Normal, Hitsound::Normal, "wav".to_string(), vec![1, 2, 3]),
        (2, SampleSet::Normal, Hitsound::Clap, "wav".to_string(), vec![4, 5, 6]),
    ]);
    let same_as_diff1 = vec![(SampleSet::Normal, Hitsound::Normal, "wav".to_string(), vec![1, 2, 3])];
    assert_eq!(diff2.allocate_roles_packed(&root, &[], &folder, &same_as_diff1, &BTreeSet::new(), false).unwrap(), (2, false, vec![]));
    let disjoint_on_diff2 = vec![(SampleSet::Soft, Hitsound::Finish, "wav".to_string(), vec![42])];
    assert_eq!(diff2.allocate_roles_packed(&root, &[], &folder, &disjoint_on_diff2, &BTreeSet::new(), false).unwrap(), (2, false, vec![0]));
}

#[test]
fn allocate_roles_packed_rejects_on_disk_reuse_shadowed_by_ogg_or_gameplay_and_handles_empty_files() {
    let scratch = dawsu_test_support::Scratch::new("mix-index-reuse-guards");
    let root = scratch.path("mapset");
    fs::create_dir_all(root.join("Gameplay")).unwrap();
    fs::write(root.join("soft-hitwhistle2.wav"), b"WHISTLE").unwrap();
    fs::write(root.join("soft-hitclap2.ogg"), b"OGGCLAP").unwrap();
    fs::write(root.join("soft-hitwhistle3.wav"), b"WHISTLE").unwrap();
    fs::write(root.join("Gameplay").join("soft-hitclap3.wav"), b"GAMEPLAYCLAP").unwrap();

    let empty = OsuFile::read(Vec::new()).file;
    let listing =
        vec!["soft-hitwhistle2.wav".to_string(), "soft-hitclap2.ogg".to_string(), "soft-hitwhistle3.wav".to_string(), "Gameplay/soft-hitclap3.wav".to_string()];
    let folder = FolderIndex::new(&listing);
    let mut indexes = IndexedMixes::from_expected_file(BTreeSet::from([2, 3]), &empty, 2, BTreeMap::new());
    indexes.extend_reuse([2, 3]);

    // Both on-disk indexes 2 (.ogg) and 3 (Gameplay/) shadow soft-hitclap -> must reserve index 4.
    let files = vec![(SampleSet::Soft, Hitsound::Whistle, "wav".to_string(), b"WHISTLE".to_vec())];
    let skin = BTreeSet::from([(SampleSet::Soft, Hitsound::Clap)]);
    assert_eq!(indexes.allocate_roles_packed(&root, &listing, &folder, &files, &skin, true).unwrap(), (4, false, vec![0]));

    // Empty files on clean indexes reserves index >= 2 with zero files staged and shares on repeat.
    let mut fresh = IndexedMixes::from_expected_file(BTreeSet::new(), &empty, 2, BTreeMap::new());
    let empty_folder = FolderIndex::new(&[]);
    assert_eq!(fresh.allocate_roles_packed(&root, &[], &empty_folder, &[], &BTreeSet::new(), true).unwrap(), (2, false, vec![]));
    assert_eq!(fresh.allocate_roles_packed(&root, &[], &empty_folder, &[], &BTreeSet::new(), true).unwrap(), (2, false, vec![]));
}
