use super::*;
use crate::library::audio_checksum;
use crate::library::tests::wav;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::sound_sets::{Kept, SetLane, SetMember, SetSource};

fn clap_set(name_on_disk: &str) -> SoundSet {
    SoundSet {
        id: "9e7b1d18-3186-4778-9a6a-b6baef95cbe7".into(),
        name: "Clap only".into(),
        members: vec![SetMember {
            id: "aaaaaaaa-0000-4000-8000-000000000000".into(),
            original_key: "BeatmapFile|drum-hitclap.wav".into(),
            lane: SetLane { source: SetSource::File, name: name_on_disk.into(), missing: false, kept: Kept::default() },
            slot: "drum-hitclap".into(),
            volume: 80,
            audio: wav(4000),
            kept: Kept::default(),
        }],
        library_id: None,
        kept: Kept::default(),
    }
}

#[test]
fn reused_snapshot_with_d6b_clash_retries_at_fresh_index_and_clears_previous() {
    let set = clap_set("drum-hitclap.wav");
    let audio = audio_checksum(&set);
    let mut previous = Some(clap_set("drum-hitclap2.wav"));
    let files = vec!["drum-hitclap2.wav".to_string(), "soft-hitnormal2.wav".to_string()];
    let moved = vec![MovedHitnormal {
        lane: SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) },
        bank: "soft".into(),
        extension: "wav".into(),
        bytes: wav(9000),
    }];
    let existing = |name: &str| match name {
        "drum-hitclap2.wav" => Some(wav(4000)),
        "soft-hitnormal2.wav" => Some(wav(1111)), // different bytes on disk -> clash!
        _ => None,
    };
    let planned = plan_update_snapshot(&set, &audio, &files, &BTreeSet::new(), &mut previous, &moved, true, &existing).unwrap();
    assert!(previous.is_none(), "clash on reused snapshot clears previous");
    assert_eq!(planned.set.members[0].lane.name, "drum-hitclap3.wav");
    assert_eq!(planned.extra_names, vec!["soft-hitnormal3.wav"]);
    assert!(planned.entry.is_some());
}

#[test]
fn fresh_snapshot_concurrent_disk_file_at_index_queues_write_for_outer_retry_without_splitting() {
    let set = clap_set("drum-hitclap.wav");
    let audio = audio_checksum(&set);
    let mut previous = None;
    let files: Vec<String> = Vec::new();
    let moved = vec![MovedHitnormal {
        lane: SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(1) },
        bank: "soft".into(),
        extension: "wav".into(),
        bytes: wav(9000),
    }];
    // Simulate another program writing soft-hitnormal2.wav after `files` was listed.
    let existing = |name: &str| (name == "soft-hitnormal2.wav").then(|| wav(7777));
    let planned = plan_update_snapshot(&set, &audio, &files, &BTreeSet::new(), &mut previous, &moved, true, &existing).unwrap();
    assert_eq!(planned.set.members[0].lane.name, "drum-hitclap2.wav");
    assert_eq!(planned.extra_names, vec!["soft-hitnormal2.wav"], "must stay on index 2 so outer retry re-reads folder");
    assert!(planned.writes.iter().any(|(n, _)| n == "soft-hitnormal2.wav"));
}

#[test]
fn reused_snapshot_and_dry_run_skip_snapshot_entry_construction() {
    let set = clap_set("drum-hitclap.wav");
    let audio = audio_checksum(&set);
    let mut previous = Some(clap_set("drum-hitclap2.wav"));
    let files = vec!["drum-hitclap2.wav".to_string()];
    let existing = |name: &str| (name == "drum-hitclap2.wav").then(|| wav(4000));
    let reused = plan_placement_snapshot(&set, &audio, &files, &BTreeSet::new(), &mut previous, None, &existing).unwrap();
    assert!(reused.writes.is_empty());
    assert!(reused.entry.is_none());

    let mut none_prev = None;
    let dry_run = plan_update_snapshot(&set, &audio, &[], &BTreeSet::new(), &mut none_prev, &[], false, &|_| None).unwrap();
    assert!(!dry_run.writes.is_empty());
    assert!(dry_run.entry.is_none(), "build_entry=false must skip SnapshotEntry hashing");
}
