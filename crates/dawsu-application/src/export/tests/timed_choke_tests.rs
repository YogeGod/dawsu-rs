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
