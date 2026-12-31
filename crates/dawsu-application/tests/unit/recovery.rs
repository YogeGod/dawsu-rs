use super::listed::read_listed_copies;
use super::*;
use crate::pending::Pending;
use dawsu_test_support::Scratch;

const TEST_OSU: &[u8] = include_bytes!("../project-fixture.osu");

fn eager_record_bytes(document: &Document, checkpoint: &Checkpoint, offer: &RecoveryOffer) -> Vec<u8> {
    let eager = Record {
        version: VERSION,
        offer: offer.clone(),
        checkpoint: CheckpointData {
            restored_ticks: Vec::new(),
            source: document.path.clone(),
            digest: sha256_hex(document.file.original_bytes()),
            files: document.files.clone(),
            last_save: checkpoint.last_save.as_ref().map(|save| LastSave {
                projected: None,
                ownership: save.ownership.clone(),
                original: save.original.clone(),
                hits: WorkingHits {
                    samples_match_playback_rate: save.hits.samples_match_playback_rate,
                    choke_rules: save.hits.choke_rules.clone(),
                    bodies: save.hits.bodies.clone(),
                    lanes: save.hits.lanes.iter().map(|s| Sample(s.0.clone())).collect(),
                    lane_slots: save.hits.lane_slots.clone(),
                    moments: save
                        .hits
                        .moments
                        .iter()
                        .map(|m| WorkingMoment {
                            time_bits: m.time_bits,
                            volume: m.volume,
                            hits: m.hits.iter().map(|s| Sample(s.0.clone())).collect(),
                            hit_volumes: m.hit_volumes.clone(),
                            strikes: m.strikes.clone(),
                        })
                        .collect(),
                    placements: save
                        .hits
                        .placements
                        .iter()
                        .map(|p| WorkingPlacement {
                            id: p.id,
                            set_id: p.set_id.clone(),
                            set_digest: p.set_digest.clone(),
                            accepted_digest: p.accepted_digest.clone(),
                            moment: p.moment,
                            gain: p.gain,
                            applied: p
                                .applied
                                .iter()
                                .map(|a| WorkingApplied { member_id: a.member_id.clone(), lane: Sample(a.lane.0.clone()), volume: a.volume, added: a.added })
                                .collect(),
                        })
                        .collect(),
                },
                hs_mode: save.hs_mode,
                drawn: save.drawn.as_ref().map(|d| WorkingHits {
                    samples_match_playback_rate: d.samples_match_playback_rate,
                    choke_rules: d.choke_rules.clone(),
                    bodies: d.bodies.clone(),
                    lanes: d.lanes.iter().map(|s| Sample(s.0.clone())).collect(),
                    lane_slots: d.lane_slots.clone(),
                    moments: d
                        .moments
                        .iter()
                        .map(|m| WorkingMoment {
                            time_bits: m.time_bits,
                            volume: m.volume,
                            hits: m.hits.iter().map(|s| Sample(s.0.clone())).collect(),
                            hit_volumes: m.hit_volumes.clone(),
                            strikes: m.strikes.clone(),
                        })
                        .collect(),
                    placements: d
                        .placements
                        .iter()
                        .map(|p| WorkingPlacement {
                            id: p.id,
                            set_id: p.set_id.clone(),
                            set_digest: p.set_digest.clone(),
                            accepted_digest: p.accepted_digest.clone(),
                            moment: p.moment,
                            gain: p.gain,
                            applied: p
                                .applied
                                .iter()
                                .map(|a| WorkingApplied { member_id: a.member_id.clone(), lane: Sample(a.lane.0.clone()), volume: a.volume, added: a.added })
                                .collect(),
                        })
                        .collect(),
                }),
                mixed: save
                    .mixed
                    .iter()
                    .map(|m| MixedMoment {
                        index: m.index,
                        time_bits: m.time_bits,
                        volume: m.volume,
                        hits: m.hits.iter().map(|s| Sample(s.0.clone())).collect(),
                    })
                    .collect(),
                cleaned_greenlines: save.cleaned_greenlines,
                ticks: save.ticks.clone(),
                beat_divisor: save.beat_divisor,
            }),
            working: Working {
                hits: WorkingHits::capture(document.composer.hitsounds(), &document.recovery_order),
                row_order: document.composer.lanes.iter().cloned().map(Sample).collect(),
                dirty: document.composer.dirty(),
                hs_mode: document.hs_mode,
                ticks: tick_changes(document),
            },
            pending: pending_list(document),
            replacements: Default::default(),
            skin_returns: Vec::new(),
            keysounds: None,
            lane_moves: Vec::new(),
        },
    };
    serde_json::to_vec(&eager).unwrap()
}

/// A map in a scratch mapset, read with its pending files under the data folder that comes with it.
fn read_map(name: &str) -> (Scratch, PathBuf, Document) {
    let scratch = Scratch::new(name);
    let mapset = scratch.path("mapset");
    let data_root = scratch.path("data");
    fs::create_dir_all(&mapset).unwrap();
    let osu_path = mapset.join("map.osu");
    fs::write(&osu_path, TEST_OSU).unwrap();
    let mut document = Document::read(&osu_path).unwrap();
    document.pending = Pending::for_mapset(&data_root, &mapset);
    (scratch, data_root, document)
}

#[test]
fn lazy_checkpoint_write_is_byte_identical_to_eager_checkpoint_data() {
    let (_scratch, data_root, mut document) = read_map("lazy-recovery-json");
    let mut checkpoint = Checkpoint::new(&document);

    let offer = checkpoint.write(&data_root).unwrap();
    let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
    assert_eq!(written, eager_record_bytes(&document, &checkpoint, &offer));

    // Edit hits, reorder lanes, toggle hs_mode, and add a pending file.
    document.composer.apply("Add hit and override volume", |hits| {
        let id = hits.add_moment(SongTime::from_ms(1250.5), 75);
        let lane = SampleIdentity::File("snare.wav".into());
        hits.add_hit(id, lane.clone());
        hits.set_hit_volume(id, &lane, 55);
    });
    document.composer.lanes.reverse();
    document.hs_mode = true;
    document.pending.add("snare.wav", b"RIFFdemo").unwrap();
    checkpoint.refresh(&document);

    let offer = checkpoint.write(&data_root).unwrap();
    let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
    assert_eq!(written, eager_record_bytes(&document, &checkpoint, &offer));

    // Also check after_save with drawn != compiled and after releasing pending.
    let compiled = document.composer.hitsounds().clone();
    let mut drawn = compiled.clone();
    drawn.set_volume(MomentId(0), 40);
    let mut after_save = Checkpoint::after_save(&document, &compiled, &drawn, None, false, document.hs_mode);
    document.pending.release("snare.wav");
    after_save.refresh(&document);

    let offer = after_save.write(&data_root).unwrap();
    let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
    assert_eq!(written, eager_record_bytes(&document, &after_save, &offer));

    // And check after_save with mixed target + cleaned_greenlines populated.
    let mut mixed_target = compiled.clone();
    mixed_target.set_volume(MomentId(0), 85);
    let mut mixed_after_save = Checkpoint::after_save(&document, &compiled, &drawn, Some(&mixed_target), true, document.hs_mode);
    mixed_after_save.refresh(&document);

    let offer = mixed_after_save.write(&data_root).unwrap();
    let written = fs::read(pending_path(&data_root, &offer.id).unwrap()).unwrap();
    assert_eq!(written, eager_record_bytes(&document, &mixed_after_save, &offer));
}

#[test]
fn autosave_is_due_only_after_the_configured_non_zero_interval() {
    let start = std::time::Instant::now();
    let after = |secs: u64| start + std::time::Duration::from_secs(secs);
    assert!(autosave_due(None, start, 30), "the first write after a quiet period is due at once");
    assert!(!autosave_due(None, start, 0), "Off never writes");
    assert!(!autosave_due(Some(start), after(10_000), 0));
    for interval in [15_u32, 30, 60, 120] {
        assert!(!autosave_due(Some(start), after(u64::from(interval) - 1), interval), "{interval} s");
        assert!(autosave_due(Some(start), after(u64::from(interval)), interval), "{interval} s");
    }
    // A clock that reads earlier than the last write is never due.
    assert!(!autosave_due(Some(after(5)), start, 15));
}

#[test]
fn autosave_interval_normalizes_to_the_nearest_choice_and_keeps_off() {
    let cases = [
        (0, 0),
        (1, 15),
        (5, 15),
        (15, 15),
        (22, 15),
        (23, 30),
        (30, 30),
        (45, 30),
        (46, 60),
        (60, 60),
        (90, 60),
        (91, 120),
        (120, 120),
        (999, 120),
        (u32::MAX, 120),
    ];
    for (input, expected) in cases {
        assert_eq!(normalize_autosave_interval_secs(input), expected, "{input}");
    }
}

#[test]
fn autosave_key_changes_with_edits_pending_files_and_hs_mode_only() {
    let (_scratch, _, mut document) = read_map("autosave-key");
    let mut checkpoint = Checkpoint::new(&document);
    let key = checkpoint.autosave_key();
    checkpoint.refresh(&document);
    assert_eq!(checkpoint.autosave_key(), key, "unchanged state keeps the key");

    document.composer.apply("Volume", |hits| hits.set_volume(MomentId(0), 40));
    checkpoint.refresh(&document);
    let edited = checkpoint.autosave_key();
    assert_ne!(edited, key);

    document.pending.add("kick.wav", b"RIFFkick").unwrap();
    checkpoint.refresh(&document);
    let pending = checkpoint.autosave_key();
    assert_ne!(pending, edited);

    document.hs_mode = !document.hs_mode;
    checkpoint.refresh(&document);
    assert_ne!(checkpoint.autosave_key(), pending);
}

#[test]
fn listed_copies_skip_a_removed_file_but_not_an_unreadable_one() {
    let scratch = Scratch::new("autosave-listed-copies");
    let gone = scratch.path("gone.json");
    assert!(read_listed_copies([gone.clone()].into_iter()).unwrap().is_empty());
    let broken = scratch.path("broken.json");
    fs::write(&broken, b"not json").unwrap();
    let error = read_listed_copies([gone, broken].into_iter()).err().unwrap();
    assert!(error.contains("broken.json"), "{error}");
}

#[test]
fn refresh_skips_open_transactions_and_tracks_pending_revision() {
    let (_scratch, _, mut document) = read_map("lazy-recovery-refresh");
    let mut checkpoint = Checkpoint::new(&document);
    let initial_rev = checkpoint.revision;
    let initial_pending_rev = checkpoint.pending_revision;

    // No changes: refresh is a no-op.
    checkpoint.refresh(&document);
    assert_eq!(checkpoint.revision, initial_rev);
    assert_eq!(checkpoint.pending_revision, initial_pending_rev);

    // Open transaction: edits must NOT update the checkpoint snapshot.
    document.composer.history.begin("Open stroke");
    let _ = document.composer.history.edit(true, |hits| {
        hits.set_volume(MomentId(0), 33);
        Ok::<_, std::convert::Infallible>(())
    });
    checkpoint.refresh(&document);
    assert_eq!(checkpoint.revision, initial_rev);
    assert_eq!(checkpoint.working.hits.moments()[0].volume(), 100);

    // Commit transaction: checkpoint updates on refresh.
    document.composer.history.commit();
    checkpoint.refresh(&document);
    assert_eq!(checkpoint.revision, document.composer.history.version());
    assert_eq!(checkpoint.working.hits.moments()[0].volume(), 33);

    // Pending add updates pending_revision and pending list; release updates it again.
    document.pending.add("kick.wav", b"RIFFkick").unwrap();
    checkpoint.refresh(&document);
    assert_eq!(checkpoint.pending_revision, document.pending.revision());
    assert_eq!(checkpoint.pending.len(), 1);
    assert_eq!(checkpoint.pending[0].name, "kick.wav");

    document.pending.release("kick.wav");
    checkpoint.refresh(&document);
    assert_eq!(checkpoint.pending_revision, document.pending.revision());
    assert!(checkpoint.pending.is_empty());
}
