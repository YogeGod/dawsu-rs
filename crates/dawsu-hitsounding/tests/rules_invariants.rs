//! The hitsound rules' invariants (TDD hitsound rules, "Invariants"). Invariant 2 is tested in
//! `rules.rs` (played and saved volumes), 5(a) and 5(b) there too, 7(a) in `oracle.rs`; invariant 3
//! is a save's, tested with compile.

use dawsu_hitsounding::rules::{Answer, ObjectAnswer, Plays, Sample, answer};
use dawsu_osu_format::OsuFile;
use dawsu_test_support::save_pack_files;

fn map(timing: &str, objects: &str) -> OsuFile {
    let text = format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n{timing}\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    );
    OsuFile::read(text.into_bytes()).file
}

fn objects(file: &OsuFile, folder: &[String]) -> Vec<ObjectAnswer> {
    match answer(file, folder) {
        Answer::Objects(o) => o,
        other => panic!("expected objects, got {other:?}"),
    }
}

fn every_sample(o: &ObjectAnswer) -> Vec<&Sample> {
    let mut all: Vec<&Sample> = o.samples.iter().collect();
    if let Some(s) = &o.slider {
        all.extend(s.parts.iter().flat_map(|p| p.samples.iter()));
        all.extend(s.tail_samples.iter());
        all.extend(s.sliding_samples.iter());
    }
    all
}

#[test]
fn invariant_4_sample_set_0_plays_normal_and_a_missing_field_plays_the_map_default() {
    let zero = map("0,500,4,0,0,100,1,0", "256,192,100,1,0,0:0:0:0:");
    let Answer::Objects(lazer) = dawsu_hitsounding::rules::answer_for(&zero, &[], dawsu_hitsounding::rules::ClientRules::Lazer) else { unreachable!() };
    assert_eq!(lazer[0].samples[0].lazer.bank, "normal");
    let missing = map("0,500,4", "256,192,100,1,0,0:0:0:0:");
    assert_eq!(objects(&missing, &[])[0].samples[0].lazer.bank, "soft", "the map's [General] SampleSet");
}

#[test]
fn invariant_5c_a_resolved_beatmap_file_is_always_one_in_the_folder() {
    let folder: Vec<String> = ["normal", "soft", "drum"]
        .iter()
        .flat_map(|set| {
            ["hitnormal", "hitwhistle", "hitfinish", "hitclap", "sliderslide", "sliderwhistle", "slidertick"].map(move |s| format!("{set}-{s}.wav"))
        })
        .chain(["hitnormal.ogg".to_string(), "soft-hitclap2.mp3".to_string()])
        .collect();
    let mut found = 0;
    for (name, path) in save_pack_files() {
        let file = OsuFile::read(std::fs::read(&path).unwrap()).file;
        let Answer::Objects(objs) = answer(&file, &folder) else { continue };
        for o in &objs {
            for s in every_sample(o) {
                if let Plays::BeatmapFile(f) = &s.plays {
                    assert!(folder.contains(f), "{name}: {f} is not in the folder");
                    found += 1;
                }
            }
        }
    }
    assert!(found > 0, "some save-pack sample must resolve to a folder file");
}

#[test]
fn invariant_8_the_rules_hold_no_state_so_threads_share_them() {
    let bytes = dawsu_test_support::save_pack_bytes("owner/catalyst-impetus-std.osu");
    let file = OsuFile::read(bytes).file;
    let here = answer(&file, &[]);
    let there = std::thread::scope(|s| s.spawn(|| answer(&file, &[])).join().unwrap());
    assert_eq!(here, there);
    assert_eq!(answer(&file, &[]), here, "a second call gives the same answer");
}

#[test]
fn invariant_9a_rules_never_fail_on_a_value_a_map_can_hold() {
    let timing = "0,NaN,4,2,0,100,1,0\r\n-5,0,4,99,-7,-40,1,0\r\n10,-0.0001,4,2,0,500,0,0\r\n20,1e300,4,2,0,100,1,0";
    let objects_text = [
        "256,192,100,1,255,9:9:-4:-30:",
        "256,192,200,2,0,L|256:192,0,0",
        "256,192,300,2,0,P|1:1|2:2,1,-50",
        "256,192,400,2,0,B,1,100",
        "256,192,500,2,0,C|300:300,10,100,1|2|3,0:0|9:9|-1:-1,0:0:0:0:",
        "999999,-999999,600,6,0,P|256:192|256:192,1,1e9",
        "256,192,700,12,0,650,0:0:0:0:",
        "256,192,800,128,0,900:0:0:0:0:",
    ]
    .join("\r\n");
    let file = map(timing, &objects_text);
    let _ = answer(&file, &["x.wav".into()]);
}

#[test]
fn invariant_9b_an_out_of_range_sample_set_gives_lazer_s_answer() {
    // An object's own out-of-range set plays Normal (ConvertHitObjectParser.cs:204-210).
    let file = map("0,500,4,2,0,100,1,0", "256,192,100,1,8,7:9:0:0:");
    for s in &objects(&file, &[])[0].samples {
        assert_eq!(s.lazer.bank, "normal", "{s:?}");
    }
    // A timing line's out-of-range set is kept as its number, which an object with set 0 takes:
    // lazer then looks up "7-hitnormal", then "hitnormal" (LegacyBeatmapDecoder.cs:502-528,
    // LegacySkin.cs:610-634). The code follows lazer (ADR 0008, invariant 7a), as
    // invariant 9(b) says.
    let file = map("0,500,4,7,0,100,1,0", "256,192,100,1,0,0:0:0:0:");
    let s = &objects(&file, &[])[0].samples[0];
    assert_eq!(s.lazer.bank, "7");
    assert_eq!(s.lookup_names.first().map(String::as_str), Some("Gameplay/7-hitnormal"));
}

#[test]
fn invariant_9c_a_negative_index_counts_as_0() {
    let folder = vec!["soft-hitclap.wav".to_string(), "soft-hitnormal.wav".to_string()];
    let file = map("0,500,4,2,-2,100,1,0", "256,192,100,1,8,0:0:-1:0:");
    for s in &objects(&file, &folder)[0].samples {
        assert!(matches!(s.plays, Plays::Skin { .. }), "{s:?}");
        assert_eq!(s.lazer.suffix, None);
        assert!(!s.lazer.use_beatmap_samples);
    }
}

#[test]
fn invariant_9d_volumes_are_clamped_to_the_played_range() {
    let loud = map("0,500,4,2,0,150,1,0", "256,192,100,1,0,0:0:0:0:");
    assert_eq!(objects(&loud, &[])[0].samples[0].played_volume, 100);
    let quiet = map("0,500,4,2,0,100,1,0", "256,192,100,1,0,0:0:0:3:");
    let s = &objects(&quiet, &[])[0].samples[0];
    assert_eq!((s.lazer.volume, s.played_volume), (3, 5), "lazer keeps 3; it plays at 5");
}

#[test]
fn stable_zero_and_filename_clap() {
    let file = map("0,500,4,1,1,100,1,0\r\n100,-100,4,0,1,100,0,0", "256,192,100,1,0,0:0:0:0:\r\n256,192,200,1,8,0:0:0:0:x.wav");
    let hits = objects(&file, &[]);
    assert_eq!(hits[0].samples[0].lazer.bank, "soft");
    assert_eq!(hits[1].samples.len(), 1);
    use dawsu_hitsounding::rules::{ClientRules, answer_for};
    let Answer::Objects(lazer) = answer_for(&file, &[], ClientRules::Lazer) else { unreachable!() };
    assert_eq!(lazer[0].sample_point.as_ref().unwrap().raw_bank, Some(0));
    assert_eq!(lazer[0].samples[0].lazer.bank, "normal");
    assert_eq!(lazer[1].samples.len(), 2);
}

#[test]
fn compatibility_advisories_exclude_mutes_and_unused_points() {
    use dawsu_hitsounding::rules::compatibility_warnings;
    let muted = OsuFile::read(include_bytes!("../../../tests/fixtures/oracle-cases/raster-slider-tail-mute.osu").to_vec()).file;
    assert_eq!(compatibility_warnings(&muted), Vec::<String>::new());
    for volume in [5, 6, 7, 8] {
        let file = map("0,500,4,1,1,80,1,0\r\n1000,-100,4,1,1,5,0,0", &format!("256,192,100,1,0,0:0:0:{volume}:"));
        assert_eq!(compatibility_warnings(&file).len(), usize::from(volume < 8));
    }
    let file = map("0,500,4,0,1,6,1,0", "256,192,100,1,8,0:0:0:0:x.wav");
    assert_eq!(compatibility_warnings(&file).len(), 3);
    let file = map("0,500,4,1,1,80,1,0", "256,192,100,1,0,1:0:0:0:x.wav");
    assert!(compatibility_warnings(&file).is_empty());
}

#[test]
fn filename_advisory_uses_the_effective_bank() {
    use dawsu_hitsounding::rules::compatibility_warnings;
    for (timing, object, expected) in [(2, 0, 1), (3, 0, 1), (2, 1, 0), (1, 0, 0), (1, 3, 1)] {
        let file = map(&format!("0,500,4,{timing},1,80,1,0"), &format!("256,192,100,1,0,{object}:0:0:0:x.wav"));
        assert_eq!(compatibility_warnings(&file).len(), expected, "timing {timing}, object {object}");
    }
}

#[test]
fn stable_tick_changes_reach_cues_but_lazer_keeps_start() {
    use dawsu_hitsounding::rules::{ClientRules, PartKind, answer_for, compatibility_warnings};
    use dawsu_hitsounding::{Decompiled, cue_list, decompile};
    let file = map("0,500,4,1,1,80,1,0\r\n1700,-100,4,1,3,40,0,0", "256,192,1000,2,0,L|556:192,1,300");
    assert_eq!(compatibility_warnings(&file).len(), 1);
    let Answer::Objects(lazer) = answer_for(&file, &[], ClientRules::Lazer) else { unreachable!() };
    let ticks = lazer[0].slider.as_ref().unwrap().parts.iter().filter(|p| p.kind == PartKind::Tick);
    assert_eq!(ticks.map(|p| p.samples[0].played_volume).collect::<Vec<_>>(), [80, 80]);
    let Decompiled::Done(h) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { unreachable!() };
    let events: Vec<_> = h.bodies()[0].tick_events().collect();
    assert_ne!(events[0].1, events[1].1);
    assert_eq!((events[0].2, events[1].2), (80, 40));
    let cues = cue_list(&h, ClientRules::Stable, &[], &[events[1].1.clone()]);
    assert_eq!(cues.len(), 1);
    assert_eq!((cues[0].time().ms(), cues[0].gain()), (2000.0, 0.4));
    let cues = cue_list(&h, ClientRules::Lazer, &[], &[events[0].1.clone()]);
    assert_eq!(cues.iter().map(|c| (c.time().ms(), c.gain())).collect::<Vec<_>>(), [(1500.0, 0.8), (2000.0, 0.8)]);
}

/// The slider of `slide_map` as `client` plays it: each looped part of the slide with its start, its
/// end and its file, and each tick with its lane's number and its gain.
fn slide_map(lines: &str, folder: &[&str], edit: impl Fn(&mut dawsu_hitsounding::Hitsounds)) -> dawsu_hitsounding::Hitsounds {
    use dawsu_hitsounding::{Decompiled, decompile};
    let file = map(&format!("0,500,4,2,2,80,1,0{lines}"), "256,192,1000,2,0,L|556:192,1,300");
    let folder: Vec<String> = folder.iter().map(|name| name.to_string()).collect();
    let Decompiled::Done(mut h) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else { unreachable!() };
    edit(&mut h);
    h
}

fn slide_parts(h: &dawsu_hitsounding::Hitsounds, client: dawsu_hitsounding::rules::ClientRules) -> Vec<(f64, f64, String, f64)> {
    let name = |sample: &dawsu_foundation::SampleIdentity| match sample {
        dawsu_foundation::SampleIdentity::File(name) => name.clone(),
        other => format!("{other:?}"),
    };
    let cues = dawsu_hitsounding::cue_list(h, client, &[], &[]);
    cues.iter().filter_map(|cue| Some((cue.time().ms(), cue.loop_end()?.ms().round(), name(cue.sample()), cue.gain()))).collect()
}

const SLIDES: [&str; 2] = ["soft-sliderslide2.wav", "soft-sliderslide4.wav"];

/// Recorded on 23 December 2026: a green line inside a slider gives osu!stable another slide file at
/// once, at the volume of the slider's start. osu!lazer keeps the file of the start.
#[test]
fn stable_changes_the_slide_at_a_line_with_another_number_and_lazer_does_not() {
    use dawsu_hitsounding::rules::ClientRules;
    let (two, four) = (|from: f64, to: f64| (from, to, SLIDES[0].to_owned(), 0.8), |from: f64, to: f64| (from, to, SLIDES[1].to_owned(), 0.8));
    let slides = |lines: &str, client| slide_parts(&slide_map(lines, &SLIDES, |_| {}), client);
    let changed = "\r\n1700,-100,4,2,4,40,0,0";
    assert_eq!(slides(changed, ClientRules::Stable), [two(1000.0, 1700.0), four(1700.0, 2071.0)]);
    assert_eq!(slides(changed, ClientRules::Lazer), [two(1000.0, 2071.0)]);
    let back = "\r\n1300,-100,4,2,4,80,0,0\r\n1700,-100,4,2,2,80,0,0";
    assert_eq!(slides(back, ClientRules::Stable), [two(1000.0, 1300.0), four(1300.0, 1700.0), two(1700.0, 2071.0)]);
    // Only the volume, and the short line dawsu! writes for one tick.
    for lines in ["\r\n1700,-100,4,2,2,40,0,0", "\r\n1500,-100,4,2,4,40,0,0\r\n1505,-100,4,2,2,80,0,0"] {
        assert_eq!(slides(lines, ClientRules::Stable), [two(1000.0, 2071.0)], "{lines}");
    }
    // A volume ramp of short lines that all have the new number.
    let ramp: String = (0..40).map(|i| format!("\r\n{},-100,4,2,4,{},0,0", 1300 + i * 5, 80 - i)).collect();
    assert_eq!(slides(&ramp, ClientRules::Stable), [two(1000.0, 1300.0), four(1300.0, 2071.0)]);
}

#[test]
fn a_slide_goes_on_where_the_new_number_has_nothing_else_to_play() {
    use dawsu_foundation::SampleSet;
    use dawsu_hitsounding::rules::ClientRules;
    let changed = "\r\n1700,-100,4,2,4,40,0,0";
    // Drum has no file with number 4, and the model no lane for it.
    let drum = slide_map(changed, &[SLIDES[0], SLIDES[1], "drum-sliderslide2.wav"], |h| h.set_body_set(0, SampleSet::Drum));
    assert_eq!(slide_parts(&drum, ClientRules::Stable), [(1000.0, 2071.0, "drum-sliderslide2.wav".to_owned(), 0.8)]);
    // Neither number has a file: the skin's slide plays for both, without a new start.
    let skin = slide_parts(&slide_map(changed, &[], |_| {}), ClientRules::Stable);
    assert_eq!(skin.iter().map(|part| (part.0, part.1)).collect::<Vec<_>>(), [(1000.0, 2071.0)]);
}

#[test]
fn lazer_plays_every_tick_as_the_slider_starts_also_when_a_line_comes_before_the_first_one() {
    use dawsu_foundation::{SampleIdentity, SliderSound, Sound};
    use dawsu_hitsounding::rules::ClientRules;
    let files = ["soft-slidertick2.wav", "soft-slidertick4.wav"];
    for folder in [&files[..], &files[1..]] {
        let h = slide_map("\r\n1200,-100,4,2,4,40,0,0", folder, |_| {});
        let ticks: Vec<_> = dawsu_hitsounding::cue_list(&h, ClientRules::Lazer, &[], &[])
            .into_iter()
            .filter(|cue| cue.loop_end().is_none() && [1500.0, 2000.0].contains(&cue.time().ms()))
            .map(|cue| (cue.sample().clone(), cue.gain()))
            .collect();
        let start = match folder.len() {
            2 => SampleIdentity::File(files[0].into()),
            _ => SampleIdentity::Standard {
                set: dawsu_foundation::SampleSet::Soft,
                sound: Sound::Slider(SliderSound::Tick),
                index: dawsu_foundation::CustomIndex::new(0),
            },
        };
        assert_eq!(ticks, [(start.clone(), 0.8), (start, 0.8)], "{folder:?}");
    }
}

#[test]
fn readback_rejects_an_unplanned_tick_index_or_volume_even_with_skin_fallback() {
    use dawsu_hitsounding::{Decompiled, decompile, verify_compiled_osu};
    let slider = "256,192,1000,2,0,L|536:192,1,280";
    let at_tick = |index, volume| map(&format!("0,500,4,1,1,80,1,0\r\n1500,-100,4,1,{index},{volume},0,0\r\n1505,-100,4,1,1,80,0,0"), slider);
    let Decompiled::Done(expected) = decompile(&at_tick(100, 40), &[], &|| false, &mut |_, _| {}) else { unreachable!() };
    for changed in [at_tick(100, 41), at_tick(101, 40)] {
        let mismatch = verify_compiled_osu(&changed.to_bytes(), &expected, &[]).unwrap_err();
        assert_eq!(mismatch.time_ms, Some(1500.0));
    }
}
