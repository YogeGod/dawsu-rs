//! A timed slider copy plays as a storyboard sample, without object-role attenuation.
use super::left_out_tests::{SKIN, Set, difficulty, set};
use super::*;
use dawsu_hitsounding::choke::Rule;

const INDEXED: &str = "soft-hitnormal3.wav";
const NAMED: &str = "open.wav";
const OTHER: &str = "Sample,1500,0,\"mapper.wav\",41\nSample,2400,3,\"mapper.wav\",65";

fn fixture(label: &str, name: &str) -> Set {
    let hit = if name == INDEXED { "256,192,1500,1,0,2:0:3:70:" } else { "256,192,1500,1,0,0:0:0:70:open.wav" };
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,0:0:0:70:", hit, "256,192,1530,1,0,2:0:4:70:", "256,192,1560,1,0,2:0:5:70:"]);
    let target = difficulty(0, "Easy", SKIN, &["100,192,1000,2,0,L|300:192,1,200,0|0,0:0|0:0,0:0:0:0:"]).replace("[Events]", &format!("[Events]\n{OTHER}"));
    let set = set(label, &source, &[("easy", target)], &[name, "soft-hitnormal4.wav", "soft-hitnormal5.wav", "mapper.wav"]);
    // 100 ms stereo with a distinct first frame, so trimming or delaying the attack is visible.
    let mut pcm = vec![4096; 4800 * 2];
    pcm[..2].copy_from_slice(&[16384, -8192]);
    dawsu_foundation::safe_write::write_new(&set.scratch.path(name), &wav16(48000, 2, &pcm)).unwrap();
    set
}

fn rule(set: &mut Set, name: &str, trigger: Option<usize>) {
    let digest = dawsu_foundation::digest::sha256_hex(&std::fs::read(set.scratch.path(name)).unwrap());
    let composer = &mut set.app.doc_session.document.as_mut().unwrap().composer;
    let rules = trigger
        .map(|i| {
            let triggers = composer.hitsounds().moments()[i].hits().cloned().collect();
            (name.to_owned(), Rule { digest, triggers })
        })
        .into_iter()
        .collect();
    composer.set_choke_rules(rules);
}

fn export(set: &mut Set, name: &str, trigger: Option<usize>, single_format: SingleSampleFormat) {
    rule(set, name, trigger);
    let copy = CopyOptions { copy_to_slider_slides: false, ..timed_copy() };
    let id = set.preview_with(ExportOptions { targets: set.targets.clone(), copy, single_format, ..Default::default() });
    set.plan();
    set.write(id);
}

fn tick(set: &Set, frames: usize) -> (Arc<dawsu_audio::AudioClip>, f32) {
    let text = set.text(0);
    for line in OTHER.lines() {
        assert_eq!(text.lines().filter(|s| *s == line).count(), 1, "{text}");
    }
    let file = dawsu_osu_format::OsuFile::from_bytes(text.into_bytes());
    let events = file.storyboard_samples();
    assert_eq!(events.len(), 3, "two mapper events plus exactly one timed copy: {events:?}");
    let hit = events.iter().find(|e| e.path != "mapper.wav").unwrap();
    assert_eq!((hit.time, hit.layer.as_str()), (1500.0, "0"));
    let clip = dawsu_audio::decode(&set.scratch.path(&hit.path)).unwrap();
    assert_eq!((clip.sample_rate, clip.channels, clip.samples.len()), (48000, 2, frames * 2));
    (clip, hit.volume / 100.0)
}

fn check_pcm(set: &Set, frames: usize, gain: f32) {
    let (clip, volume) = tick(set, frames);
    for (i, pair) in clip.samples.as_chunks::<2>().0.iter().enumerate() {
        let input = if i == 0 { [0.5, -0.25] } else { [0.125; 2] };
        let fade = if frames == 4800 { 1.0 } else { ((frames - 1 - i) as f32 / 575.0).min(1.0) };
        for (&sample, original) in pair.iter().zip(input) {
            let actual = sample * volume;
            let expected = original * gain * fade;
            assert!((actual - expected).abs() < 0.00005, "frame {i}: got {actual}, expected {expected}");
        }
    }
}

#[test]
fn review406_timed_indexed_tick_preserves_attack_and_effective_gain() {
    let mut set = fixture("timed-indexed", INDEXED);
    export(&mut set, INDEXED, Some(2), SingleSampleFormat::Source);
    check_pcm(&set, 1440, 0.56);
}

#[test]
fn review406_timed_indexed_tick_reencoded_preserves_attack_and_effective_gain() {
    let mut set = fixture("timed-reencoded", INDEXED);
    export(&mut set, INDEXED, Some(2), SingleSampleFormat::MatchMixFormat);
    check_pcm(&set, 1440, 0.56);
}

#[test]
fn review406_timed_tick_replaces_only_its_own_event_when_cut_moves() {
    let mut set = fixture("timed-shift", INDEXED);
    export(&mut set, INDEXED, Some(2), SingleSampleFormat::Source);
    tick(&set, 1440);
    export(&mut set, INDEXED, Some(3), SingleSampleFormat::Source);
    check_pcm(&set, 2880, 0.56);
}

#[test]
fn review406_timed_named_tick_repeats_then_clears_without_role_attenuation() {
    let mut set = fixture("timed-named", NAMED);
    for _ in 0..2 {
        export(&mut set, NAMED, Some(2), SingleSampleFormat::Source);
        check_pcm(&set, 1440, 0.70);
    }
    export(&mut set, NAMED, None, SingleSampleFormat::Source);
    check_pcm(&set, 4800, 0.70);
}

fn direct(set: &mut Set, trigger: Option<usize>) -> Result<output::WritePlan, String> {
    rule(set, INDEXED, trigger);
    let source = output::Source::from_document(set.app.document().unwrap());
    assert!(source.exported_mixes.is_empty());
    output::copy(&source, &set.targets, &CopyOptions { copy_to_slider_slides: false, ..timed_copy() }, &|| false)
}

#[test]
fn review406_timed_direct_copy_reopens_moves_and_clears_without_manifest() {
    let mut set = fixture("timed-direct", INDEXED);
    let source = set.app.document().unwrap().path.clone();
    for (trigger, frames) in [(Some(2), 1440), (Some(3), 2880), (None, 4800)] {
        set.app = opened(&source);
        direct(&mut set, trigger).unwrap().apply(&set.scratch.path("backups"), &|| false).unwrap();
        check_pcm(&set, frames, 0.56);
    }
}

#[test]
fn review406_timed_direct_refuses_external_wav_changes_during_and_before_review() {
    let mut set = fixture("timed-edited", INDEXED);
    let backups = set.scratch.path("backups");
    direct(&mut set, Some(2)).unwrap().apply(&backups, &|| false).unwrap();
    let before = set.text(0);
    let old = dawsu_osu_format::OsuFile::from_bytes(before.as_bytes().to_vec()).storyboard_samples().into_iter().find(|e| e.path != "mapper.wav").unwrap();
    let plan = direct(&mut set, Some(3)).unwrap();
    let changed = wav16(48000, 2, &[32; 4000]);
    dawsu_foundation::safe_write::write_new(&set.scratch.path(&old.path), &changed).unwrap();
    assert!(plan.apply(&backups, &|| false).is_err());
    assert!(direct(&mut set, Some(3)).is_err());
    assert_eq!(set.text(0), before);
    assert_eq!(std::fs::read(set.scratch.path(&old.path)).unwrap(), changed);
}

#[test]
fn review406_timed_direct_preserves_lookalikes_and_refuses_ambiguous_events() {
    let mut set = fixture("timed-manual", INDEXED);
    let backups = set.scratch.path("backups");
    let manual = "Sample,1500,0,\"dawsu-mix-timed-mapper-1.wav\",70";
    let target = set.text(0).replace("[Events]", &format!("[Events]\n{manual}"));
    dawsu_foundation::safe_write::write_new(&set.scratch.path("dawsu-mix-timed-mapper-1.wav"), &wav16(48000, 2, &[32; 4000])).unwrap();
    dawsu_foundation::safe_write::write_new(&set.targets[0], target.as_bytes()).unwrap();
    for i in [2, 3] {
        direct(&mut set, Some(i)).unwrap().apply(&backups, &|| false).unwrap();
        assert_eq!(set.text(0).lines().filter(|s| *s == manual).count(), 1);
    }
    let text = set.text(0);
    let line = text.lines().find(|s| s.contains("dawsu-mix-timed-") && *s != manual).unwrap();
    let ambiguous = text.replace(line, &format!("{line}\n{line}"));
    dawsu_foundation::safe_write::write_new(&set.targets[0], ambiguous.as_bytes()).unwrap();
    assert!(direct(&mut set, None).is_err());
    assert_eq!(set.text(0), ambiguous);
}

#[test]
fn review406_timed_rule_before_first_later_trigger_replaces_full_length_copy() {
    let mut set = fixture("timed-full-first", INDEXED);
    let backups = set.scratch.path("backups");
    // Only the 1000 ms row stops the sound, so nothing cuts the first copy at 1500 ms.
    direct(&mut set, Some(0)).unwrap().apply(&backups, &|| false).unwrap();
    check_pcm(&set, 4800, 0.56);
    direct(&mut set, Some(2)).unwrap().apply(&backups, &|| false).unwrap();
    check_pcm(&set, 1440, 0.56);
}

#[test]
fn review406_r3_direct_unruled_then_cut_move_and_clear_after_restart() {
    let mut set = fixture("r3-unruled-direct", INDEXED);
    let source = set.app.document().unwrap().path.clone();
    let backups = set.scratch.path("backups");
    direct(&mut set, None).unwrap().apply(&backups, &|| false).unwrap();
    for (trigger, frames) in [(Some(2), 1440), (Some(3), 2880), (None, 4800)] {
        set.app = opened(&source);
        direct(&mut set, trigger).unwrap().apply(&backups, &|| false).unwrap();
        check_pcm(&set, frames, 0.56);
    }
}

#[test]
fn review406_r3_export_named_unruled_then_cut_and_clear() {
    let mut set = fixture("r3-unruled-export", NAMED);
    export(&mut set, NAMED, None, SingleSampleFormat::Source);
    for (trigger, frames) in [(Some(2), 1440), (None, 4800)] {
        export(&mut set, NAMED, trigger, SingleSampleFormat::Source);
        check_pcm(&set, frames, 0.70);
    }
}

#[test]
fn review406_r3_direct_volume_edit_replaces_old_event_even_with_identical_pcm() {
    let mut set = fixture("r3-volume", INDEXED);
    let backups = set.scratch.path("backups");
    direct(&mut set, Some(2)).unwrap().apply(&backups, &|| false).unwrap();
    check_pcm(&set, 1440, 0.56);
    set.app.doc_session.document.as_mut().unwrap().composer.apply("Change volume", |hits| {
        hits.set_volume(dawsu_hitsounding::MomentId(1), 40);
    });
    for (trigger, frames) in [(Some(2), 1440), (Some(3), 2880), (None, 4800)] {
        direct(&mut set, trigger).unwrap().apply(&backups, &|| false).unwrap();
        check_pcm(&set, frames, 0.32);
    }
}

#[test]
fn review406_r3_shared_ticks_split_only_the_changed_cut_after_restart() {
    use dawsu_foundation::safe_write::write_new;
    let mut set = fixture("r3-shared", INDEXED);
    let backups = set.scratch.path("backups");
    let source = set.app.document().unwrap().path.clone();
    let original = std::fs::read_to_string(&source).unwrap();
    let target = set.text(0).replace("L|300:192,1,200,", "L|400:192,1,300,");
    write_new(&set.targets[0], target.as_bytes()).unwrap();
    let mut shared = None;
    for stop in [1530, 1560, 1530] {
        let text = original
            .replace("1530,1,0,2:0:4", &format!("{stop},1,0,2:0:4"))
            .replace("256,192,1560,1,0,2:0:5:70:", "256,192,2000,1,0,2:0:3:70:\n256,192,2030,1,0,2:0:4:70:");
        write_new(&source, text.as_bytes()).unwrap();
        set.app = opened(&source);
        direct(&mut set, Some(2)).unwrap().apply(&backups, &|| false).unwrap();
        let file = dawsu_osu_format::OsuFile::from_bytes(set.text(0).into_bytes());
        let events = file.storyboard_samples();
        assert_eq!(events.len(), 4, "{events:?}");
        let at = |time| events.iter().find(|e| e.time == time && e.path != "mapper.wav").unwrap().path.clone();
        let (first, second) = (at(1500.0), at(2000.0));
        assert_eq!(first == second, stop == 1530, "{events:?}");
        assert_eq!(shared.get_or_insert_with(|| second.clone()), &second);
        let frames = |name: &str| dawsu_audio::decode(&set.scratch.path(name)).unwrap().samples.len() / 2;
        assert_eq!(frames(&first), (stop - 1500) * 48);
        assert_eq!(frames(&second), 1440);
    }
}

#[test]
fn review406_r3_legacy_unmarked_mix_at_tick_cannot_be_claimed_or_doubled() {
    use dawsu_foundation::safe_write::write_new;
    let mut set = fixture("r3-legacy", INDEXED);
    let bytes = std::fs::read(set.scratch.path(INDEXED)).unwrap();
    let name = format!("dawsu-mix-{}-1.wav", dawsu_foundation::digest::sha256_hex(&bytes));
    write_new(&set.scratch.path(&name), &bytes).unwrap();
    let target = set.text(0).replace("[Events]", &format!("[Events]\nSample,1500,0,\"{name}\",70"));
    write_new(&set.targets[0], target.as_bytes()).unwrap();
    assert!(direct(&mut set, Some(2)).is_err());
    assert_eq!(set.text(0), target);
}

#[test]
fn review406_low_preserved_five_percent_tick_keeps_named_layer_balance() {
    use dawsu_foundation::{SampleIdentity, safe_write::write_new};
    let mut set = fixture("low-preserved-tick", NAMED);
    let target = set.text(0).replace(SKIN, "0,500,4,2,0,5,1,0");
    write_new(&set.targets[0], target.as_bytes()).unwrap();
    // Isolate each layer on one side so a flattened mix cannot pass by summing to the same level.
    for (name, frame) in [(NAMED, [16384, 0]), ("snare.wav", [0, 16384])] {
        write_new(&set.scratch.path(name), &wav16(48000, 2, &frame.repeat(4800))).unwrap();
    }
    let document = set.app.doc_session.document.as_mut().unwrap();
    // The map knows the new file, as after a scan of the folder watch. A scan during the export would
    // make the check outdated.
    document.files.push("snare.wav".into());
    document.files.sort();
    document.composer.apply("Layer snare", |hits| {
        let at = dawsu_hitsounding::MomentId(1);
        hits.add_folder_samples(&["snare.wav".to_owned()]);
        hits.set_volume(at, 80);
        hits.add_hit_with_volume(at, SampleIdentity::File("snare.wav".into()), 20);
    });
    export(&mut set, NAMED, Some(2), SingleSampleFormat::Source);
    let (clip, volume) = tick(&set, 4800);
    assert_eq!(volume, 0.05);
    for (frame, left, right) in [(0, 0.4, 0.1), (1440, 0.0, 0.1)] {
        let pair = &clip.samples[frame * 2..frame * 2 + 2];
        assert!((pair[0] - left).abs() < 0.00005 && (pair[1] - right).abs() < 0.00005, "frame {frame}: {pair:?}");
    }
}

#[test]
fn review406_low_single_ticks_use_object_floor_and_raw_storyboard_volume() {
    // At 5–7%, object playback uses 8%, then truncates hitnormal to 6%.
    // The storyboard plays the written percentage, with no second object-role adjustment.
    for (name, gain) in [(NAMED, 0.08), (INDEXED, 0.06)] {
        for volume in 5..=7 {
            let mut set = fixture("low-single-tick", name);
            set.app.doc_session.document.as_mut().unwrap().composer.apply("Low volume", |hits| {
                hits.set_volume(dawsu_hitsounding::MomentId(1), volume);
            });
            export(&mut set, name, Some(2), SingleSampleFormat::Source);
            assert_eq!(tick(&set, 1440).1, volume as f32 / 100.);
            check_pcm(&set, 1440, gain);
        }
    }
}

#[test]
fn review406_r3_refuses_edited_event_volume_layer_or_time() {
    use dawsu_foundation::safe_write::write_new;
    let mut set = fixture("r3-edited-line", INDEXED);
    direct(&mut set, Some(2)).unwrap().apply(&set.scratch.path("backups"), &|| false).unwrap();
    let target = set.text(0);
    let line = target.lines().find(|line| line.contains("dawsu-mix-timed-")).unwrap();
    for changed in [line.replace(",70", ",60"), line.replace(",0,", ",3,"), line.replace("1500,", "1501,")] {
        assert_ne!(line, changed);
        let edited = target.replace(line, &changed);
        write_new(&set.targets[0], edited.as_bytes()).unwrap();
        assert!(direct(&mut set, Some(3)).is_err(), "{changed}");
        assert_eq!(set.text(0), edited);
    }
}

#[test]
fn review406_separate_cycles_can_add_the_same_cut_without_touching_the_first_tick() {
    use dawsu_foundation::safe_write::write_new;
    let mut set = fixture("r3-cycles", INDEXED);
    let source = set.app.document().unwrap().path.clone();
    let source_text = std::fs::read_to_string(&source).unwrap().replace("256,192,1560,1,0,2:0:5:70:", "256,192,2000,1,0,2:0:3:70:\n256,192,2030,1,0,2:0:4:70:");
    write_new(&source, source_text.as_bytes()).unwrap();
    write_new(&set.targets[0], set.text(0).replace("L|300:192,1,200,", "L|400:192,1,300,").as_bytes()).unwrap();
    let mut first = None;
    for (i, start) in [1500., 2000., 1500.].into_iter().enumerate() {
        set.app = opened(&source);
        rule(&mut set, INDEXED, Some(2));
        let src = output::Source::from_document(set.app.document().unwrap());
        let copy = CopyOptions { range: Some((start, start + 10.)), copy_to_slider_slides: false, ..timed_copy() };
        let plan = output::copy(&src, &set.targets, &copy, &|| false).unwrap();
        plan.apply(&set.scratch.path("backups"), &|| false).unwrap();
        let file = dawsu_osu_format::OsuFile::from_bytes(set.text(0).into_bytes());
        let events = file.storyboard_samples();
        let added: Vec<_> = events.iter().filter(|e| e.path != "mapper.wav").collect();
        assert_eq!(events.len(), 2 + added.len());
        assert_eq!(added.len(), if i == 0 { 1 } else { 2 });
        let name = &added.iter().find(|e| e.time == 1500.).unwrap().path;
        assert_eq!(first.get_or_insert_with(|| name.clone()), name);
        assert_eq!(dawsu_audio::decode(&set.scratch.path(name)).unwrap().samples.len(), 1440 * 2);
        if i > 0 {
            assert_eq!(added.iter().find(|e| e.time == 2000.).unwrap().path, *name);
        }
    }
}

fn unchanged_named_attack(label: &str, trigger: Option<usize>) {
    let mut set = fixture(label, NAMED);
    // 10 ms of silence, then 40 ms of ringing. The two pedals are at +30 and +60 ms.
    let mut pcm = vec![4096; 2400 * 2];
    pcm[..480 * 2].fill(0);
    dawsu_foundation::safe_write::write_new(&set.scratch.path(NAMED), &wav16(48000, 2, &pcm)).unwrap();
    let snapshot = |set: &Set| {
        let events = dawsu_osu_format::OsuFile::from_bytes(set.text(0).into_bytes()).storyboard_samples();
        assert_eq!(events.len(), 3);
        let hit = events.iter().find(|e| e.path != "mapper.wav").unwrap();
        assert_eq!((hit.time, hit.volume), (1500., 70.));
        let path = set.scratch.path(&hit.path);
        let clip = dawsu_audio::decode(&path).unwrap();
        let onset = clip.samples.as_chunks::<2>().0.iter().position(|frame| frame[0].abs() > 0.01).unwrap();
        (onset, std::fs::read(path).unwrap(), hit.path.clone())
    };
    export(&mut set, NAMED, None, SingleSampleFormat::MatchMixFormat);
    let baseline = snapshot(&set);
    if trigger.is_none() {
        export(&mut set, NAMED, Some(2), SingleSampleFormat::MatchMixFormat);
        tick(&set, 1440);
        assert_eq!(snapshot(&set).0, 480);
    }
    export(&mut set, NAMED, trigger, SingleSampleFormat::MatchMixFormat);
    let after = snapshot(&set);
    assert_eq!(after.0, baseline.0);
    assert!(after.1 == baseline.1, "uncut audio changed");
    if trigger.is_some() {
        assert_eq!(after.2, baseline.2);
    }
}

#[test]
fn review406_r4_named_earlier_pedal_preserves_attack() {
    unchanged_named_attack("r4-earlier", Some(0));
}

#[test]
fn review406_r4_named_after_eof_preserves_attack() {
    unchanged_named_attack("r4-late", Some(3));
}

#[test]
fn review406_r4_named_clear_restores_uncut_attack() {
    unchanged_named_attack("r4-clear", None);
}
