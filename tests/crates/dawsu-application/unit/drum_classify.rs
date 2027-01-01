use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::LaneSource;
use std::collections::HashMap;

const SR: u32 = 44_100;

struct Rng(u64);
impl Rng {
    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 32) as i32) as f32 / i32::MAX as f32
    }
}

fn make_clip(len_ms: f32, mut synth: impl FnMut(f32) -> f32) -> Arc<AudioClip> {
    let frames = (SR as f32 * len_ms / 1000.0) as usize;
    let samples = (0..frames).map(|i| synth(i as f32 / SR as f32)).collect();
    Arc::new(AudioClip { samples, channels: 1, sample_rate: SR })
}

fn kick_clip() -> Arc<AudioClip> {
    let mut phase = 0.0_f32;
    make_clip(250.0, |t| {
        let f = 55.0 + 110.0 * (-t / 0.030).exp();
        phase += 2.0 * std::f32::consts::PI * f / SR as f32;
        phase.sin() * (-t / 0.065).exp()
    })
}

fn tom_clip(freq_hz: f32) -> Arc<AudioClip> {
    make_clip(300.0, |t| (2.0 * std::f32::consts::PI * freq_hz * t).sin() * (-t / 0.090).exp())
}

fn snare_clip() -> Arc<AudioClip> {
    let mut rng = Rng(1);
    let mut prev = 0.0_f32;
    make_clip(300.0, |t| {
        let n = rng.next_f32();
        let hp = n - 0.6 * prev;
        prev = n;
        let body = (2.0 * std::f32::consts::PI * 200.0 * t).sin() * (-t / 0.050).exp() * 0.5;
        let wires = hp * (-t / 0.080).exp() * 0.55;
        body + wires
    })
}

fn clap_clip() -> Arc<AudioClip> {
    let mut rng = Rng(2);
    let mut lp1 = 0.0_f32;
    let mut prev_lp = 0.0_f32;
    let mut hp = 0.0_f32;
    make_clip(220.0, |t| {
        let n = rng.next_f32();
        lp1 += 0.25 * (n - lp1);
        hp = 0.90 * (hp + lp1 - prev_lp);
        prev_lp = lp1;
        let burst = |center: f32| (-(t - center).abs() / 0.0018).exp();
        let env = (burst(0.003) + burst(0.015) + burst(0.027)).min(1.0) * (-t / 0.045).exp();
        hp * env
    })
}

fn hat_clip(tau_sec: f32, len_ms: f32) -> Arc<AudioClip> {
    let mut rng = Rng(3);
    let mut prev = 0.0_f32;
    let mut prev2 = 0.0_f32;
    make_clip(len_ms, |t| {
        let n = rng.next_f32();
        // Strong 2-stage differentiator pushes energy > 6 kHz.
        let hp1 = n - 0.9 * prev;
        let hp2 = hp1 - 0.9 * prev2;
        prev = n;
        prev2 = hp1;
        hp2 * 0.35 * (-t / tau_sec).exp()
    })
}

fn ride_clip() -> Arc<AudioClip> {
    let mut rng = Rng(4);
    make_clip(800.0, |t| {
        let bell = (2.0 * std::f32::consts::PI * 3200.0 * t).sin() * 0.65 + (2.0 * std::f32::consts::PI * 4850.0 * t).sin() * 0.45;
        let wash = rng.next_f32() * 0.06;
        (bell + wash) * (-t / 0.300).exp()
    })
}

fn silent_clip() -> Arc<AudioClip> {
    make_clip(100.0, |_| 0.0)
}

fn file_lane(name: &str) -> Lane {
    Lane { identity: SampleIdentity::File(name.into()), source: LaneSource::File(name.into()) }
}

fn std_lane(set: SampleSet, sound: Hitsound) -> Lane {
    Lane { identity: SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }, source: LaneSource::Skin }
}

/// The drum map for these files, each with what it sounds like.
fn detect_files(sounds: &[(&str, Arc<AudioClip>)]) -> DrumMap {
    let lanes: Vec<Lane> = sounds.iter().map(|(name, _)| file_lane(name)).collect();
    auto_detect_drum_map(&lanes, |id| sounds.iter().zip(&lanes).find(|(_, lane)| lane.identity == *id).map(|((_, clip), _)| clip.clone()))
}

/// The name of the row that `file` got.
fn row_of<'a>(kit: &'a DrumMap, file: &str) -> Option<&'a str> {
    kit.rows.iter().find(|r| r.lane.as_deref() == Some(&format!("BeatmapFile|{file}"))).map(|r| r.name.as_str())
}

#[test]
fn recognizes_misleading_osu_sample_names_by_audio_and_sorts_toms_and_duplicates() {
    let kit = detect_files(&[
        // Misleading osu! names: whistle contains a kick, normal contains a snare!
        ("soft-hitwhistle.wav", kick_clip()),
        ("drum-hitnormal.wav", snare_clip()),
        ("soft-hitnormal.wav", clap_clip()),
        ("drum-hitclap.wav", tom_clip(100.0)),
        ("drum-hitfinish.wav", tom_clip(260.0)),
        ("normal-hitclap.wav", tom_clip(175.0)),
        ("normal-hitwhistle.wav", hat_clip(0.025, 140.0)),
        ("normal-hitfinish.wav", hat_clip(0.160, 420.0)),
        ("soft-hitfinish.wav", hat_clip(0.450, 1100.0)),
        ("soft-hitclap.wav", ride_clip()),
        // Custom filename overrides + silent file that must stay unassigned.
        ("custom_subkick_01.wav", tom_clip(190.0)),
        ("unused-silence.wav", silent_clip()),
    ]);
    kit.validate().expect("auto-detected kit must pass DrumMap::validate");

    let find = |file: &str| row_of(&kit, file);
    assert_eq!(find("soft-hitwhistle.wav"), Some("Kick"));
    assert_eq!(find("custom_subkick_01.wav"), Some("Kick 2"));
    assert_eq!(find("drum-hitnormal.wav"), Some("Snare"));
    assert_eq!(find("soft-hitnormal.wav"), Some("Clap"));
    assert_eq!(find("normal-hitwhistle.wav"), Some("Closed Hat"));
    assert_eq!(find("normal-hitfinish.wav"), Some("Open Hat"));
    assert_eq!(find("soft-hitfinish.wav"), Some("Crash"));
    assert_eq!(find("soft-hitclap.wav"), Some("Ride"));
    assert_eq!(find("drum-hitfinish.wav"), Some("High Tom"));
    assert_eq!(find("normal-hitclap.wav"), Some("Mid Tom"));
    assert_eq!(find("drum-hitclap.wav"), Some("Floor Tom"));
    assert_eq!(find("unused-silence.wav"), None, "silent samples must not be assigned");
}

#[test]
fn a_drum_map_is_made_from_missing_silent_and_not_yet_loaded_sounds_too() {
    let lanes = vec![std_lane(SampleSet::Drum, Hitsound::Normal), std_lane(SampleSet::Soft, Hitsound::Clap)];
    let kit = auto_detect_drum_map(&lanes, |_| None);
    kit.validate().unwrap();
    assert_eq!(kit.rows.iter().find(|r| r.name == "Kick").and_then(|r| r.lane.as_deref()), Some("Skin|drum-hitnormal"));
    assert_eq!(kit.rows.iter().find(|r| r.name == "Snare").and_then(|r| r.lane.as_deref()), Some("Skin|soft-hitclap"));
    // Unused standard slots stay present as unassigned rows for Drum Map Setup.
    assert!(kit.rows.iter().any(|r| r.name == "Crash" && r.lane.is_none()));

    // No sounds at all.
    {
        let lanes: Vec<Lane> = Vec::new();
        let kit = auto_detect_drum_map(&lanes, |_| None);
        let names: Vec<&str> = kit.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["Kick", "Snare", "Clap", "High Tom", "Mid Tom", "Floor Tom", "Closed Hat", "Open Hat", "Ride", "Crash",]);
    }

    // A silent sound gets no drum, whatever its name says.
    {
        let cancelled = Arc::new(AudioClip { samples: [0.5, -0.5].repeat(1024), channels: 2, sample_rate: SR });
        for clip in [silent_clip(), cancelled] {
            let map = auto_detect_drum_map(&[file_lane("kick.wav")], |_| Some(clip.clone()));
            assert!(map.rows.iter().all(|r| r.lane.is_none()));
        }
    }

    // The file of a kick is missing: the skin sound that plays instead keeps its own drum.
    {
        let lanes = [std_lane(SampleSet::Normal, Hitsound::Normal), Lane { identity: SampleIdentity::File("kick-layer.wav".into()), source: LaneSource::Skin }];
        let clip = snare_clip();
        let map = auto_detect_drum_map(&lanes, |_| Some(clip.clone()));
        assert_eq!(map.rows.iter().find(|r| r.lane.is_some()).unwrap().name, "Snare");
    }
}

#[test]
fn identical_kick_lanes_collapse_to_single_row_while_distinct_kicks_stay_separate() {
    fn indexed_kick(index: u32, name: &str) -> Lane {
        Lane {
            identity: SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) },
            source: LaneSource::File(name.into()),
        }
    }
    let mut alt_kick_clip = (*kick_clip()).clone();
    alt_kick_clip.samples[10] += 0.25;
    let alt_kick_clip = Arc::new(alt_kick_clip);

    // 5 numbered kick lanes sharing identical PCM (plus negative zero equivalence) + 1 distinct kick.
    let mut neg_zero_kick = (*kick_clip()).clone();
    for s in &mut neg_zero_kick.samples {
        if *s == 0.0 {
            *s = -0.0;
        }
    }
    let neg_zero_kick = Arc::new(neg_zero_kick);

    let lanes = vec![
        indexed_kick(5, "drum-hitnormal5.wav"),
        indexed_kick(1, "drum-hitnormal.wav"),
        indexed_kick(2, "drum-hitnormal2.wav"),
        indexed_kick(3, "drum-hitnormal3.wav"),
        indexed_kick(4, "drum-hitnormal4.wav"),
        indexed_kick(6, "drum-hitnormal6.wav"),
    ];
    let mut clips: HashMap<SampleIdentity, Arc<AudioClip>> = HashMap::new();
    clips.insert(lanes[0].identity.clone(), neg_zero_kick);
    clips.insert(lanes[1].identity.clone(), kick_clip());
    clips.insert(lanes[2].identity.clone(), kick_clip());
    clips.insert(lanes[3].identity.clone(), kick_clip());
    clips.insert(lanes[4].identity.clone(), kick_clip());
    clips.insert(lanes[5].identity.clone(), alt_kick_clip);

    let kit = auto_detect_drum_map(&lanes, |id| clips.get(id).cloned());
    kit.validate().unwrap();
    let kick_rows: Vec<&DrumRow> = kit.rows.iter().filter(|r| r.name.starts_with("Kick")).collect();
    assert_eq!(kick_rows.len(), 2, "expected 1 merged Kick + 1 distinct Kick 2: {kick_rows:?}");
    assert_eq!(kick_rows[0].name, "Kick");
    assert_eq!(kick_rows[0].lane.as_deref(), Some("BeatmapFile|drum-hitnormal.wav"));
    assert_eq!(kick_rows[1].name, "Kick 2");
    assert_eq!(kick_rows[1].lane.as_deref(), Some("BeatmapFile|drum-hitnormal6.wav"));
}

#[test]
fn silent_clips_and_slider_lanes_never_merge_and_unloaded_skin_fallbacks_dedup() {
    let mut lanes = vec![
        std_lane(SampleSet::Soft, Hitsound::Normal),
        Lane {
            identity: SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) },
            source: LaneSource::Skin,
        },
        Lane {
            identity: SampleIdentity::Standard {
                set: SampleSet::Normal,
                sound: Sound::Slider(dawsu_foundation::SliderSound::Slide),
                index: CustomIndex::new(0),
            },
            source: LaneSource::Skin,
        },
        file_lane("silent-a.wav"),
        file_lane("silent-b.wav"),
    ];
    let mut clips: HashMap<SampleIdentity, Arc<AudioClip>> = HashMap::new();
    clips.insert(SampleIdentity::File("silent-a.wav".into()), silent_clip());
    clips.insert(SampleIdentity::File("silent-b.wav".into()), silent_clip());

    // Grouping directly with singleton=true keeps silent & slider lanes isolated in singletons,
    // while merging the two missing Soft Normal skin lanes into one group anchored at index 0.
    let lane_refs: Vec<&Lane> = lanes.iter().collect();
    let (all_groups, _) = crate::sound_groups::group_lanes_by_sound(&lane_refs, &|id| clips.get(id).cloned(), &HashMap::new(), true);
    assert_eq!(all_groups.len(), 4);
    assert_eq!(all_groups[0].primary_index, 0);
    assert_eq!(all_groups[0].member_indices, vec![0, 1]);
    assert_eq!(all_groups[1].member_indices, vec![2]); // slider stays isolated
    assert_eq!(all_groups[2].member_indices, vec![3]); // silent-a stays isolated
    assert_eq!(all_groups[3].member_indices, vec![4]); // silent-b stays isolated

    // auto_detect_drum_map collapses the skin fallback pair and skips silent & slider lanes.
    lanes.push(std_lane(SampleSet::Drum, Hitsound::Normal));
    let kit = auto_detect_drum_map(&lanes, |id| clips.get(id).cloned());
    let hat_rows: Vec<&DrumRow> = kit.rows.iter().filter(|r| r.name.starts_with("Closed Hat")).collect();
    assert_eq!(hat_rows.len(), 1);
    assert_eq!(hat_rows[0].lane.as_deref(), Some("Skin|soft-hitnormal"));
}

#[test]
fn primary_selection_prefers_file_over_skin_then_lowest_index_then_highest_hit_count() {
    let lanes = vec![
        std_lane(SampleSet::Drum, Hitsound::Normal),
        Lane { identity: SampleIdentity::File("b-kick.wav".into()), source: LaneSource::File("b-kick.wav".into()) },
        Lane { identity: SampleIdentity::File("a-kick.wav".into()), source: LaneSource::File("a-kick.wav".into()) },
        Lane {
            identity: SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(3) },
            source: LaneSource::File("drum-hitnormal3.wav".into()),
        },
    ];
    let mut clips: HashMap<SampleIdentity, Arc<AudioClip>> = HashMap::new();
    for lane in &lanes {
        clips.insert(lane.identity.clone(), kick_clip());
    }
    let mut counts = HashMap::new();
    counts.insert(lanes[0].identity.clone(), 999);
    counts.insert(lanes[1].identity.clone(), 50);
    counts.insert(lanes[2].identity.clone(), 10);

    let lane_refs: Vec<&Lane> = lanes.iter().collect();
    let (groups, _) = crate::sound_groups::group_lanes_by_sound(&lane_refs, &|id| clips.get(id).cloned(), &counts, false);
    assert_eq!(groups.len(), 1);
    // Standard File at index 3 beats generic File(_), and File(_) beats Skin (even with 999 hits).
    assert_eq!(groups[0].member_indices, vec![3, 1, 2, 0]);
    assert_eq!(groups[0].primary_index, 3);
}

#[test]
fn heavy_tight_and_bright_snares_classify_as_snare_while_tonal_perc_stays_perc() {
    // Low-tuned / punchy rock snare: strong 180 Hz shell body, moderate sub punch, audible wires.
    let mut rng = Rng(11);
    let heavy_snare = make_clip(320.0, |t| {
        let sub = (2.0 * std::f32::consts::PI * 78.0 * t).sin() * (-t / 0.035).exp() * 0.45;
        let body = (2.0 * std::f32::consts::PI * 185.0 * t).sin() * (-t / 0.060).exp() * 0.70;
        let wires = rng.next_f32() * (-t / 0.090).exp() * 0.35;
        sub + body + wires
    });
    // Tight / tonal snare: strong fundamental, softer snare wire tail.
    let mut rng2 = Rng(12);
    let tight_snare = make_clip(240.0, |t| {
        let body = (2.0 * std::f32::consts::PI * 220.0 * t).sin() * (-t / 0.055).exp() * 0.75;
        let crack = (2.0 * std::f32::consts::PI * 950.0 * t).sin() * (-t / 0.025).exp() * 0.35;
        let wires = rng2.next_f32() * (-t / 0.065).exp() * 0.28;
        body + crack + wires
    });
    // Dry tonal woodblock: narrow mid-band resonance, no snare wire noise.
    let woodblock = make_clip(140.0, |t| {
        let f1 = (2.0 * std::f32::consts::PI * 780.0 * t).sin() * 0.80;
        let f2 = (2.0 * std::f32::consts::PI * 1560.0 * t).sin() * 0.25;
        (f1 + f2) * (-t / 0.025).exp()
    });

    let kit = detect_files(&[("soft-hitclap.wav", heavy_snare), ("normal-hitclap.wav", tight_snare), ("normal-hitwhistle.wav", woodblock)]);
    let find = |file: &str| row_of(&kit, file);
    assert_eq!(find("soft-hitclap.wav"), Some("Snare"));
    assert_eq!(find("normal-hitclap.wav"), Some("Snare 2"));
    assert_eq!(find("normal-hitwhistle.wav"), Some("Perc"));

    // Digit-suffixed short tokens and rimshot/crossstick filenames classify as Snare.
    assert_eq!(classify_sample_tag("sn1.wav", None), "Snare");
    assert_eq!(classify_sample_tag("sd02.wav", None), "Snare");
    assert_eq!(classify_sample_tag("rimshot_tight.wav", None), "Snare");
    assert_eq!(classify_sample_tag("crossstick.wav", None), "Snare");
}

#[test]
fn fat_sub_heavy_and_deep_snares_classify_as_snare_while_clicky_metal_kick_stays_kick() {
    // Fat layered rock/metal snare: strong 72 Hz sub thump + 165 Hz shell + sustained wires.
    let mut rng = Rng(21);
    let sub_heavy_snare = make_clip(300.0, |t| {
        let sub = (2.0 * std::f32::consts::PI * 72.0 * t).sin() * (-t / 0.045).exp() * 0.72;
        let body = (2.0 * std::f32::consts::PI * 165.0 * t).sin() * (-t / 0.055).exp() * 0.45;
        let wires = rng.next_f32() * (-t / 0.095).exp() * 0.42;
        sub + body + wires
    });
    // Deep low-tuned 125 Hz snare with moderate wire tail.
    let mut rng2 = Rng(22);
    let deep_snare = make_clip(280.0, |t| {
        let body = (2.0 * std::f32::consts::PI * 125.0 * t).sin() * (-t / 0.065).exp() * 0.80;
        let wires = rng2.next_f32() * (-t / 0.085).exp() * 0.30;
        body + wires
    });
    // Clicky metal kick: short 5 ms beater click at 3.8 kHz + clean 55 Hz sub boom tail.
    let mut phase = 0.0_f32;
    let clicky_kick = make_clip(240.0, |t| {
        let f = 54.0 + 95.0 * (-t / 0.024).exp();
        phase += 2.0 * std::f32::consts::PI * f / SR as f32;
        let boom = phase.sin() * (-t / 0.070).exp() * 0.88;
        let click = (2.0 * std::f32::consts::PI * 3800.0 * t).sin() * (-t / 0.0025).exp() * 0.55;
        boom + click
    });

    let kit = detect_files(&[("soft-hitclap.wav", sub_heavy_snare), ("normal-hitclap.wav", deep_snare), ("drum-hitnormal.wav", clicky_kick)]);
    let find = |file: &str| row_of(&kit, file);
    assert_eq!(find("soft-hitclap.wav"), Some("Snare"), "sub-heavy snare must not classify as Kick");
    assert_eq!(find("normal-hitclap.wav"), Some("Snare 2"), "deep low-tuned snare must not classify as Kick");
    assert_eq!(find("drum-hitnormal.wav"), Some("Kick"), "clicky metal kick must stay Kick");
}

#[test]
fn the_title_of_a_sound_decides_its_drum_before_its_filename_and_its_audio() {
    use dawsu_hitsounding::drums::DrumKind;
    let lanes = ["kick.wav", "splash.wav", "pedal.wav", "Side Stick.wav", "soft-hitclap.wav"].map(file_lane);
    let map = auto_detect_drum_map_with_counts(
        &lanes,
        |id| (id == &lanes[4].identity).then(kick_clip),
        &HashMap::new(),
        |l| Some(if l.identity == lanes[0].identity { "China" } else { "Take 3" }.into()),
        |_, clip| extract_features(clip),
    );
    let rows: Vec<_> = map.rows.iter().filter(|r| r.lane.is_some()).map(|r| (r.kind, r.midi_note.unwrap())).collect();
    assert_eq!(rows, [(DrumKind::Kick, 36), (DrumKind::Rim, 37), (DrumKind::PedalHat, 44), (DrumKind::China, 52), (DrumKind::Splash, 55)]);
    assert_eq!(map.rows[0].lane.as_deref(), Some("BeatmapFile|soft-hitclap.wav"));

    // A copy of a sound gives its title as well, and the sound is analysed once.
    {
        let lanes = ["first.wav", "copy.wav"].map(file_lane);
        let clip = kick_clip();
        let calls = std::cell::Cell::new(0);
        let map = auto_detect_drum_map_with_counts(
            &lanes,
            |_| Some(clip.clone()),
            &HashMap::new(),
            |l| (l.identity == lanes[1].identity).then(|| "Open 1".into()),
            |_, c| {
                calls.set(calls.get() + 1);
                extract_features(c)
            },
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(map.rows.iter().find(|r| r.lane.is_some()).unwrap().name, "Open Hat");
    }
}

#[test]
#[ignore = "prints what dawsu! calls each sound of a list, checks nothing"]
fn label_drum_sounds() {
    let list = std::fs::read_to_string(std::env::var_os("DAWSU_DRUM_SOUNDS").unwrap()).unwrap();
    let mut folders = std::collections::BTreeMap::new();
    for path in list.trim_start_matches('\u{feff}').lines().filter(|p| !p.is_empty()) {
        let file = std::path::Path::new(path);
        folders.entry(file.parent().unwrap()).or_insert_with(Vec::new).push(file);
    }
    for (folder, files) in folders {
        let lanes: Vec<_> = files.iter().map(|file| file_lane(&file.file_name().unwrap().to_string_lossy())).collect();
        let clips: HashMap<_, _> = lanes.iter().zip(&files).filter_map(|(l, file)| Some((l.identity.clone(), dawsu_audio::decode(file).ok()?))).collect();
        let map = auto_detect_drum_map_with_counts(
            &lanes,
            |id| clips.get(id).cloned(),
            &HashMap::new(),
            |l| match &l.source {
                LaneSource::File(name) => dawsu_audio::read_wav_title(&folder.join(name)),
                LaneSource::Skin => None,
            },
            |_, clip| extract_features(clip),
        );
        for (file, lane) in files.iter().zip(&lanes) {
            let audio = match clips.get(&lane.identity).and_then(|c| extract_features(c)).map(classify_audio) {
                Some(ClassifiedRole::Fixed(role)) => dawsu_hitsounding::drums::DrumKind::from_name(role.label()).as_str(),
                Some(ClassifiedRole::GenericTom { .. }) => "MidTom",
                None => "None",
            };
            let key = lane_key(lane);
            let mapped = map.rows.iter().find(|r| r.lane.as_deref() == Some(key.as_str())).map_or("None", |r| r.kind.as_str());
            println!("LABEL\t{}\t{audio}\t{mapped}", file.display());
        }
    }
}

#[test]
fn numbered_toms_sort_by_pitch_and_use_the_remaining_rows() {
    for (names, expected) in [
        (vec!["Tom 1", "Tom 2", "Tom 3"], vec!["Floor Tom", "High Tom", "Mid Tom"]),
        (vec!["low", "Rack Tom 1", "Rack Tom 2"], vec!["Floor Tom", "High Tom", "Mid Tom"]),
        (vec!["low", "High Tom"], vec!["Floor Tom", "High Tom"]),
        (vec!["Floor Tom", "high"], vec!["Floor Tom", "High Tom"]),
        (vec!["low", "Rack Tom 1", "Rack Tom 3"], vec!["Floor Tom", "High Tom", "Mid Tom"]),
        (vec!["low", "High Tom", "Tom Low-Mid"], vec!["Floor Tom", "High Tom", "Mid Tom"]),
    ] {
        for titled in [true, false] {
            let lanes: Vec<_> = names.iter().enumerate().map(|(i, n)| file_lane(&if titled { format!("sound{i}.wav") } else { format!("{n}.wav") })).collect();
            let index = |id: &SampleIdentity| lanes.iter().position(|l| &l.identity == id).unwrap();
            let map = auto_detect_drum_map_with_counts(
                &lanes,
                |id| Some(tom_clip([100., 260., 175.][index(id)])),
                &HashMap::new(),
                |l| titled.then(|| names[index(&l.identity)].into()),
                |_, c| extract_features(c),
            );
            for (lane, want) in lanes.iter().zip(&expected) {
                let row = map.rows.iter().find(|r| r.lane.as_deref() == Some(&lane_key(lane))).unwrap();
                assert_eq!(&row.name, want, "{names:?} titled={titled}");
            }
        }
    }

    let map = auto_detect_drum_map(&["Mid Tom.wav", "Low Tom.wav"].map(file_lane), |_| None);
    let rows: Vec<_> = map.rows.iter().filter(|r| r.lane.is_some()).map(|r| r.name.as_str()).collect();
    assert_eq!(rows, ["Mid Tom", "Floor Tom"]);
}
