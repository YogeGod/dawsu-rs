//! Import master hitsounds at slider heads (owner, 2026-12-11): when a slider head takes the
//! master's custom index and its body follows the head's volume, the one green line both read is
//! written at the head's index, as long as the body plays the same files at both indexes.

use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::integrity::{IntegrityOutcome, IntegrityReport, check, import_options};
use dawsu_hitsounding::{Compiled, Decompiled, Hitsounds, MomentId, Place, Placement, ProblemKind, SaveProblem, compile, decompile, verify_compiled_osu};
use dawsu_osu_format::OsuFile;

fn read(bytes: &[u8]) -> OsuFile {
    OsuFile::read(bytes.to_vec()).file
}

/// A soft map with one timing line at `index` and `volume`.
fn map(index: u32, volume: u32, objects: &str) -> OsuFile {
    read(format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,2,{index},{volume},1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    )
    .as_bytes())
}

/// A 714 ms slider at 1000 ms with one tick (1500 ms); `sound` is its hitsound field.
fn child(sound: u8) -> OsuFile {
    map(0, 60, &format!("100,100,1000,2,{sound},L|300:100,1,200"))
}

fn dec(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{other:?}"),
    }
}

fn comp(file: &OsuFile, h: &Hitsounds) -> (OsuFile, Vec<SaveProblem>) {
    match compile(file, h, Placement::GreenLines, &|| false, &mut |_, _| {}) {
        Compiled::Done { file, problems } => (file, problems),
        Compiled::Cancelled => panic!("cancelled"),
    }
}

fn lane(sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

fn head(h: &Hitsounds) -> MomentId {
    MomentId(h.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 0, .. })).unwrap())
}

/// What Import does to the child's slider: the head takes the master's index-1 hitnormal and clap
/// at 50 %, and the body follows the head's volume (copy.rs, "body follows head").
fn imported(file: &OsuFile, folder: &[String]) -> Hitsounds {
    let mut h = dec(file, folder);
    h.set_body_volume(0, 50);
    let head = head(&h);
    h.set_moment_state(head, 50, [(lane(Hitsound::Normal, 1), 50), (lane(Hitsound::Clap, 1), 50)]);
    h
}

fn body_blocked(problems: &[SaveProblem]) -> bool {
    problems.iter().any(|p| p.kind == ProblemKind::BodyVolumeNeedsHead)
}

#[test]
fn a_slider_head_taking_a_new_index_saves_with_its_body_on_one_green_line() {
    let file = child(0);
    let h = imported(&file, &[]);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");

    let summary = out.change_summary();
    // The slider's own line takes the head's clap (edge sounds); the rest is two green lines.
    assert_eq!((summary.green_lines_added, summary.hit_objects_changed, summary.red_lines_changed, summary.green_lines_removed), (2, 1, 0, 0), "{summary:?}");
    let added: Vec<&str> = summary.lines.iter().filter_map(|l| l.2.as_deref()).collect();
    assert_eq!(added[0], "1000,-100,4,2,1,50,0,0", "the head's index and volume, read by the head and the body: {added:?}");
    assert!(added[1].ends_with(",-100,4,2,0,60,0,0"), "the old index and volume come back after the body: {added:?}");
    assert_eq!(added[2], "100,100,1000,2,0,L|300:100,1,200,8|0,2:0|0:0", "{added:?}");
    // Untouched lines stay byte-identical: only the slider's own line changes.
    let (before, after) = (String::from_utf8(file.to_bytes()).unwrap(), String::from_utf8(out.to_bytes()).unwrap());
    let removed: Vec<&str> = before.lines().filter(|l| !after.lines().any(|a| a == *l)).collect();
    assert_eq!(removed, vec!["100,100,1000,2,0,L|300:100,1,200"]);

    let reread = dec(&read(&out.to_bytes()), &[]);
    let head = reread.moment(head(&reread));
    assert_eq!(head.hits().cloned().collect::<Vec<_>>(), vec![lane(Hitsound::Normal, 1), lane(Hitsound::Clap, 1)]);
    assert_eq!(head.volume(), 50);
    assert_eq!(reread.bodies()[0].volume(), 50);
    let tail = reread.moments().iter().find(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
    assert_eq!((tail.volume(), tail.hits().cloned().collect::<Vec<_>>()), (60, vec![lane(Hitsound::Normal, 0)]), "the tail keeps its sound");
    verify_compiled_osu(&out.to_bytes(), &h, &[]).expect("Save's read-back accepts the body's slide at the head's index: it plays the same file");
    // With a slide file at index 1 the same bytes play another slide: the read-back still stops it.
    let mismatch = verify_compiled_osu(&out.to_bytes(), &h, &["soft-sliderslide.wav".to_string()]).unwrap_err();
    assert!(mismatch.detail.contains("slider slide"), "{mismatch}");
}

#[test]
fn a_slide_file_at_the_head_s_index_keeps_the_body_volume_refused() {
    // soft-sliderslide.wav plays at index 1 but not at index 0: moving the body would change it.
    let folder = vec!["soft-sliderslide.wav".to_string()];
    let file = child(0);
    let (out, problems) = comp(&file, &imported(&file, &folder));
    assert!(body_blocked(&problems), "{problems:?}");
    assert_eq!(out.change_summary().green_lines_added, 0, "the head keeps its line too");
}

#[test]
fn a_tick_file_at_the_head_s_index_keeps_the_body_volume_refused() {
    let folder = vec!["soft-slidertick.wav".to_string()];
    let file = child(0);
    let (_, problems) = comp(&file, &imported(&file, &folder));
    assert!(body_blocked(&problems), "the tick reads the body's index: {problems:?}");
}

#[test]
fn a_whistle_file_at_the_head_s_index_refuses_only_when_the_body_whistles() {
    let folder = vec!["soft-sliderwhistle.wav".to_string()];
    let whistling = child(2);
    let mut h = imported(&whistling, &folder);
    let head = head(&h);
    h.set_moment_state(head, 50, [(lane(Hitsound::Normal, 1), 50), (lane(Hitsound::Whistle, 1), 50)]);
    let (_, problems) = comp(&whistling, &h);
    assert!(body_blocked(&problems), "{problems:?}");

    let quiet = child(0);
    let (_, problems) = comp(&quiet, &imported(&quiet, &folder));
    assert!(problems.is_empty(), "the slider whistle does not play, so its file does not matter: {problems:?}");
}

#[test]
fn a_head_whose_own_entry_holds_an_index_stays_refused() {
    // The head's edge entry holds index 2 itself; a green line cannot change it.
    let file = map(0, 60, "100,100,1000,2,0,L|300:100,1,200,0|0,0:0:2:0|0:0,0:0:0:0:");
    let (_, problems) = comp(&file, &imported(&file, &[]));
    assert!(body_blocked(&problems), "{problems:?}");
}

/// A slider head osu! cannot hold as drawn (a clap alone) with its body at 50 %, once a mix of
/// `index` and `volume` plays on the head: the difficulty compile left, and the hits to compile.
fn with_mixed_head(file: &OsuFile, folder: &[String], index: u32, volume: i32) -> (OsuFile, Hitsounds) {
    let mut drawn = dec(file, folder);
    drawn.set_body_volume(0, 50);
    let id = head(&drawn);
    drawn.set_moment_state(id, 50, [(lane(Hitsound::Clap, 1), 50)]);
    let (out, problems) = comp(file, &drawn);
    let alone = matches!(problems.as_slice(), [SaveProblem { kind: ProblemKind::NeedsSampleMix(_), place: Place::SliderNode { node: 0, .. }, .. }]);
    assert!(alone, "only the head is reported: {problems:?}");
    assert_eq!(out.to_bytes(), file.to_bytes(), "the body waits for its head");
    let mut hits = dec(&out, folder);
    hits.set_body_volumes_beside_mixes(&drawn, &problems);
    hits.set_moment_state(id, volume, [Hitsound::Normal, Hitsound::Clap].map(|sound| (lane(sound, index), volume)));
    (out, hits)
}

fn green_lines(file: &OsuFile) -> Vec<String> {
    let text = String::from_utf8(file.to_bytes()).unwrap();
    text.lines().filter(|l| l.split(',').count() == 8 && l.split(',').nth(6) == Some("0")).map(String::from).collect()
}

#[test]
fn a_body_shares_the_line_of_its_mixed_head() {
    let file = child(0);
    let (left, hits) = with_mixed_head(&file, &[], 1, 50);
    let (out, problems) = comp(&left, &hits);
    assert!(problems.is_empty(), "{problems:?}");
    let lines = green_lines(&out);
    assert_eq!((lines.len(), lines[0].as_str()), (2, "1000,-100,4,2,1,50,0,0"), "{lines:?}");
    verify_compiled_osu(&out.to_bytes(), &hits, &[]).unwrap();
}

#[test]
fn a_body_gets_its_own_line_beside_a_mix_at_another_volume_or_slide() {
    let slide = ["soft-sliderslide2.wav".to_string()];
    for (folder, volume) in [(&[][..], 100), (&slide[..], 50)] {
        for (mapper, at_body) in [("", "1006,-100,4,2,0,50,0,0"), ("\r\n1006,-50,4,2,0,60,0,1", "1006,-50,4,2,0,50,0,1")] {
            let file = map_with(&format!("0,500,4,2,0,60,1,0{mapper}"), "100,100,1000,2,0,L|300:100,1,200");
            let (left, hits) = with_mixed_head(&file, folder, 2, volume);
            let (out, problems) = comp(&left, &hits);
            assert!(problems.is_empty(), "{problems:?}");
            let lines = green_lines(&out);
            assert_eq!((lines.len(), lines[0].clone(), lines[1].as_str()), (3, format!("1000,-100,4,2,2,{volume},0,0"), at_body), "{lines:?}");
            verify_compiled_osu(&out.to_bytes(), &hits, folder).unwrap();
            let reread = dec(&read(&out.to_bytes()), folder);
            assert_eq!((reread.moment(head(&reread)).volume(), reread.bodies()[0].volume()), (volume, 50));
            other_nodes_unchanged(&dec(&file, folder), &reread);
        }
    }
}

#[test]
fn a_zero_length_slider_gets_no_line_for_its_body_beside_a_mix() {
    // Its tail reads the head's line, so it would play the mix's volume too.
    let file = map(0, 60, "100,100,1000,2,0,L|100:100,1,0");
    let (left, hits) = with_mixed_head(&file, &[], 2, 100);
    let (out, problems) = comp(&left, &hits);
    assert!(body_blocked(&problems), "{problems:?}");
    assert_eq!(out.to_bytes(), file.to_bytes());
}

fn report(master: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityReport {
    match check(&dec(master, folder), master, child, folder, &import_options(), &|| false) {
        IntegrityOutcome::Report(r) => r,
        other => panic!("{other:?}"),
    }
}

#[test]
fn import_can_run_on_a_child_whose_slider_head_sits_on_another_index() {
    // The recipe from the real mapsets: master line index 1 at 50 %, child line index 0 at 60 %,
    // a master clap on the child's slider head.
    let master = map(1, 50, "100,100,1000,1,8,0:0:0:0:");
    let r = report(&master, &child(0), &[]);
    assert_eq!(r.blocking, 0, "{r:?}");
    assert!(r.missing > 0 && r.import_would_change(), "{r:?}");
}

#[test]
fn a_blocked_slider_head_is_counted_as_one_slider_head() {
    let master = map(1, 50, "100,100,1000,1,8,0:0:0:0:");
    let folder = vec!["soft-sliderslide.wav".to_string()];
    let r = report(&master, &child(0), &folder);
    assert_eq!((r.blocking, r.blocking_slider_heads), (1, 1), "one slider, its head and body counted once: {r:?}");
    assert!(!r.import_would_change());
}

/// A soft map with its own timing lines (one per line of `lines`).
fn map_with(lines: &str, objects: &str) -> OsuFile {
    read(format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n{lines}\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    )
    .as_bytes())
}

/// Every slider part other than the head re-reads with exactly the sounds and volume it had.
fn other_nodes_unchanged(before: &Hitsounds, after: &Hitsounds) {
    let nodes = |h: &Hitsounds| -> Vec<_> {
        h.moments()
            .iter()
            .filter(|m| !matches!(m.place(), Place::SliderNode { node: 0, .. }))
            .map(|m| (m.time().ms(), m.volume(), m.hits().cloned().collect::<Vec<_>>()))
            .collect()
    };
    assert_eq!(nodes(after), nodes(before));
}

#[test]
fn the_read_back_catches_a_tick_file_at_the_head_s_new_index() {
    // Saved with no tick file; a soft-slidertick.wav at index 1 by read-back time changes the ticks.
    let file = child(0);
    let h = imported(&file, &[]);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    let mismatch = verify_compiled_osu(&out.to_bytes(), &h, &["soft-slidertick.wav".to_string()]).unwrap_err();
    assert!(mismatch.detail.contains("slider tick"), "{mismatch}");
}

#[test]
fn repeats_and_ticks_keep_their_index_and_volume() {
    let file = map(0, 60, "100,100,1000,2,0,L|300:100,2,200");
    let h = imported(&file, &[]);
    assert_eq!(h.bodies()[0].tick_events().map(|(_, _, v)| v).collect::<Vec<_>>(), [50, 60]);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, &[]).unwrap();
    let reread = dec(&read(&out.to_bytes()), &[]);
    other_nodes_unchanged(&dec(&file, &[]), &reread);
    assert_eq!(reread.bodies()[0].ticks().len(), dec(&file, &[]).bodies()[0].ticks().len());
}

#[test]
fn the_shared_line_keeps_slider_velocity_and_kiai() {
    let file = map_with("0,500,4,2,0,60,1,0\r\n800,-50,4,2,0,60,0,1", "100,100,1000,2,0,L|300:100,1,200");
    let (out, problems) = comp(&file, &imported(&file, &[]));
    assert!(problems.is_empty(), "{problems:?}");
    let summary = out.change_summary();
    let added: Vec<&str> = summary.lines.iter().filter_map(|l| l.2.as_deref()).collect();
    assert_eq!(added[0], "1000,-50,4,2,1,50,0,1", "{added:?}");
    assert!(added[1].ends_with(",-50,4,2,0,60,0,1"), "{added:?}");
    assert_eq!(dec(&read(&out.to_bytes()), &[]).bodies()[0].end(), dec(&file, &[]).bodies()[0].end(), "the slider keeps its length");
}

#[test]
fn a_slide_file_at_index_2_refuses_and_a_hit_file_there_does_not() {
    let file = child(0);
    let index_2 = |h: &mut Hitsounds| {
        let head = head(h);
        h.set_moment_state(head, 50, [(lane(Hitsound::Normal, 2), 50), (lane(Hitsound::Clap, 2), 50)]);
    };
    let slide = vec!["soft-sliderslide2.wav".to_string()];
    let mut h = imported(&file, &slide);
    index_2(&mut h);
    assert!(body_blocked(&comp(&file, &h).1));

    let clap = vec!["soft-hitclap2.wav".to_string()];
    let mut h = imported(&file, &clap);
    index_2(&mut h);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, &clap).unwrap();
    other_nodes_unchanged(&dec(&file, &clap), &dec(&read(&out.to_bytes()), &clap));
}

#[test]
fn a_zero_length_slider_never_saves_a_changed_tail() {
    // The tail reads its line at the head's lookup, so the shared line would reach it too: a new
    // index stays refused there, and the row stays blocked rather than failing at Save.
    let file = map(0, 60, "100,100,1000,2,0,L|100:100,1,0");
    let h = imported(&file, &[]);
    let (out, problems) = comp(&file, &h);
    assert!(body_blocked(&problems), "{problems:?}");
    assert_eq!(out.change_summary().green_lines_added, 0);
    let r = report(&map(1, 50, "100,100,1000,1,8,0:0:0:0:"), &file, &[]);
    assert_eq!((r.blocking, r.blocking_slider_heads), (1, 1), "{r:?}");
}

#[test]
fn a_head_going_back_to_index_0_needs_the_same_slide_too() {
    // Child line index 1, master hits at index 0.
    let file = map(1, 60, "100,100,1000,2,0,L|300:100,1,200");
    let to_0 = |folder: &[String]| {
        let mut h = imported(&file, folder);
        let head = head(&h);
        h.set_moment_state(head, 50, [(lane(Hitsound::Normal, 0), 50), (lane(Hitsound::Clap, 0), 50)]);
        h
    };
    let h = to_0(&[]);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, &[]).unwrap();
    other_nodes_unchanged(&dec(&file, &[]), &dec(&read(&out.to_bytes()), &[]));

    let slide = vec!["soft-sliderslide.wav".to_string()];
    assert!(body_blocked(&comp(&file, &to_0(&slide)).1), "the slide file plays at index 1 only");
}

#[test]
fn a_head_with_another_addition_set_keeps_the_slider_s_own_banks() {
    let file = child(0);
    let mut h = imported(&file, &[]);
    let head_id = head(&h);
    let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    h.set_moment_state(head_id, 50, [(lane(Hitsound::Normal, 1), 50), (drum_clap.clone(), 50)]);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, &[]).unwrap();
    let reread = dec(&read(&out.to_bytes()), &[]);
    assert_eq!(reread.moment(head(&reread)).hits().cloned().collect::<Vec<_>>(), vec![lane(Hitsound::Normal, 1), drum_clap]);
    let set = |s: &SampleIdentity| match s {
        SampleIdentity::Standard { set, sound, .. } => Some((*set, *sound)),
        SampleIdentity::File(_) => None,
    };
    let original = dec(&file, &[]);
    let (before, after) = (&original.bodies()[0], &reread.bodies()[0]);
    assert_eq!((set(after.slide()), set(&after.whistle_lane())), (set(before.slide()), set(&before.whistle_lane())));
}

/// The before/after count on copied real mapsets: set `DAWSU_IMPORT_CHECK` to a folder of mapset
/// folders (copies, never the osu! Songs folder) and run with `--ignored --nocapture`. Each mapset's
/// master is its `[Hitsounds]` difficulty; every other difficulty is checked against it.
#[test]
#[ignore]
fn import_check_on_copied_mapsets() {
    let Ok(root) = std::env::var("DAWSU_IMPORT_CHECK") else { return };
    let mut sets: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    sets.sort();
    for set in sets {
        let listing = dawsu_osu_format::list_folder(&set).unwrap();
        let osu: Vec<&String> = listing.iter().filter(|n| n.ends_with(".osu") && !n.contains('/')).collect();
        let Some(master_name) = osu.iter().find(|n| n.contains("[Hitsounds]")) else { continue };
        let master = read(&std::fs::read(set.join(master_name)).unwrap());
        let hits = dec(&master, &listing);
        let name = set.file_name().unwrap().to_string_lossy();
        for child_name in osu.iter().filter(|n| *n != master_name) {
            let child = read(&std::fs::read(set.join(child_name)).unwrap());
            let version = child_name.rsplit_once('[').map_or(child_name.as_str(), |(_, v)| v.trim_end_matches("].osu"));
            let mut kinds: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
            let mut first_times = Vec::new();
            let mut applied = String::new();
            if let dawsu_hitsounding::copy::CopyOutcome::Targets(t) =
                dawsu_hitsounding::copy::copy_hitsounds(&hits, &master, std::slice::from_ref(&child), &listing, &import_options(), &|| false, &mut |_, _| {})
                && let Some(dawsu_hitsounding::copy::TargetOutcome::Planned(p)) = t.into_iter().next()
            {
                let mut head_times = std::collections::BTreeSet::new();
                for problem in p.problems.iter().filter(|p| !dawsu_hitsounding::compile::problem_is_mixable(p, Placement::GreenLines)) {
                    let kind = format!("{:?}", problem.kind);
                    *kinds.entry(kind.split('(').next().unwrap_or_default().to_string()).or_default() += 1;
                    if first_times.len() < 3 {
                        first_times.push(problem.time.ms());
                    }
                    if problem.kind == ProblemKind::BodyVolumeNeedsHead {
                        head_times.insert(problem.time.ms() as i64);
                    }
                }
                // Why each blocked head is left: master moments within 10 ms (two or more is a
                // layered or merged head), or a master hit with its own volume.
                let near = |t: i64| hits.moments().iter().filter(|m| (m.time().ms() as i64 - t).abs() <= 10).collect::<Vec<_>>();
                let layered = head_times.iter().filter(|&&t| near(t).len() > 1).count();
                let own_volume = head_times.iter().filter(|&&t| near(t).len() == 1 && near(t)[0].has_hit_volume_overrides()).count();
                let sample = head_times.iter().find(|&&t| near(t).len() <= 1 && !near(t).first().is_some_and(|m| m.has_hit_volume_overrides()));
                applied = format!("heads: layered={layered} own_volume={own_volume} other={}", head_times.len() - layered - own_volume);
                if let Some(&t) = sample {
                    let m = near(t);
                    applied += &format!(" other_sample={t} master={:?}", m.first().map(|m| (m.volume(), m.hits().collect::<Vec<_>>())));
                }
                if let Some(&t) = head_times.iter().next() {
                    applied += &format!(
                        " first={t} near={:?}",
                        near(t).iter().map(|m| (m.time().ms(), m.volume(), m.has_hit_volume_overrides(), m.hits().count())).collect::<Vec<_>>()
                    );
                }
                // The planned file as Import writes it: Save's read-back, then the check again.
                let verified = verify_compiled_osu(&p.file.to_bytes(), &p.expected_hitsounds, &listing).map_err(|e| e.to_string());
                let again = match check(&hits, &master, &p.file, &listing, &import_options(), &|| false) {
                    IntegrityOutcome::Report(r) => format!("blocking={} missing={} extra={} volume_only={}", r.blocking, r.missing, r.extra, r.volume_only),
                    other => format!("{other:?}"),
                };
                applied += &format!("\n    planned: verify={verified:?} recheck: {again}");
            }
            match check(&hits, &master, &child, &listing, &import_options(), &|| false) {
                IntegrityOutcome::Report(r) => println!(
                    "{name} [{version}]: blocking={} slider_heads={} missing={} extra={} child_only={} import_would_change={} kinds={kinds:?} first_ms={first_times:?}\n    {applied}",
                    r.blocking,
                    r.blocking_slider_heads,
                    r.missing,
                    r.extra,
                    r.child_only,
                    r.import_would_change()
                ),
                other => println!("{name} [{version}]: {other:?}"),
            }
        }
    }
}

#[test]
fn tick_owner_reverse_volume() {
    check_reverse(true, false, false);
}

#[test]
fn tick_owner_reverse_index() {
    check_reverse(false, true, false);
}

#[test]
fn tick_owner_whole_slider() {
    check_reverse(true, false, true);
}

fn check_reverse(volume: bool, index: bool, whole: bool) {
    let file = map(1, 60, "100,100,1000,2,0,L|300:100,2,200");
    let folder = ["soft-hitnormal2.wav".into(), "soft-slidertick2.wav".into()];
    let mut h = dec(&file, &folder);
    assert_eq!(comp(&file, &h).0.to_bytes(), file.to_bytes());
    if volume {
        h.set_volume(MomentId(1), 80);
    }
    if index {
        h.set_moment_state(MomentId(1), 60, [(lane(Hitsound::Normal, 2), 60)]);
    }
    if whole {
        h.set_volume(MomentId(0), 80);
        h.set_volume(MomentId(2), 80);
        h.set_body_volume(0, 80);
    }
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, &folder).unwrap();
}

#[test]
fn tick_owner_fractional_render() {
    use dawsu_hitsounding::tick_render::{SliderEditHistory, TickWrite, apply_tick_greenlines};
    let file = read(&String::from_utf8(child(0).to_bytes()).unwrap().replace("0,500,", "0,500.6,").into_bytes());
    let base = dec(&file, &[]);
    let mut expected = base.clone();
    let time_ms = base.bodies()[0].ticks()[0].ms();
    assert_eq!(time_ms.round(), 1501.0);
    let writes = [TickWrite { time_ms, sample_set: SampleSet::Soft, custom_index: 100, volume: 35 }];
    SliderEditHistory::default().expect_ticks("diff", &mut expected, &base, &writes);
    let (out, count) = apply_tick_greenlines(&file, &writes);
    assert_eq!(count, 1);
    verify_compiled_osu(&out.to_bytes(), &expected, &[]).unwrap();
    let lane = expected.bodies()[0].tick_events().next().unwrap().1.clone();
    let cues = dawsu_hitsounding::cue_list(&dec(&out, &[]), dawsu_hitsounding::rules::ClientRules::Stable, &[], &[lane]);
    assert_eq!(cues.len(), 1);
    assert_eq!((cues[0].time().ms(), cues[0].gain()), (time_ms, 0.35));
}

#[test]
fn tick_owner_same_ms_restore() {
    check_render_restore(Some(1500), 60);
}

#[test]
fn tick_owner_bare_restore() {
    check_render_restore(None, 80);
}

#[test]
fn tick_owner_mapper_before_render() {
    check_render_restore(Some(1300), 60);
}

fn check_render_restore(mapper: Option<i32>, next: i32) {
    use dawsu_hitsounding::tick_render::{TickWrite, apply_tick_greenlines, compile_keeping_tick_sounds};
    let mut file = map(1, 60, "100,100,1000,2,0,L|400:100,1,300");
    if let Some(time) = mapper {
        file.insert_green_line(&format!("{time},-100,4,2,1,60,0,0"));
    }
    let writes = [TickWrite { time_ms: 1500.0, sample_set: SampleSet::Soft, custom_index: 100, volume: 35 }];
    let (out, _) = apply_tick_greenlines(&file, &writes);
    let mut h = dec(&out, &[]);
    h.set_volume(MomentId(0), 80);
    h.set_body_volume(0, 80);
    let (saved, problems) = compile_keeping_tick_sounds(&out, &[1500.0, 2000.0], |base| Ok::<_, ()>(comp(base, &h)), |result| Some(&mut result.0)).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&saved.to_bytes(), &h, &[]).unwrap();
    for hits in [&h, &dec(&saved, &[])] {
        assert_eq!(hits.bodies()[0].tick_events().map(|(_, _, v)| v).collect::<Vec<_>>(), [35, next]);
    }
}

#[test]
fn tick_owner_body_mapper_reset() {
    for line in ["1200,-100,4,2,1,60,0,1", "1200,-50,4,2,1,60,0,0", "1200,500,4,2,1,60,1,0", "1500,-100,4,2,1,60,0,0"] {
        check_body_mapper(&format!("0,500,4,2,1,60,1,0\r\n{line}"));
    }
}

#[test]
fn tick_owner_first_point_after_head() {
    check_body_mapper("1200,500,4,2,1,60,1,0");
}

fn check_body_mapper(lines: &str) {
    let source = map(1, 60, "100,100,1000,2,0,L|300:100,1,200");
    let file = read(String::from_utf8(source.to_bytes()).unwrap().replace("0,500,4,2,1,60,1,0", lines).as_bytes());
    let mut h = dec(&file, &[]);
    h.set_volume(MomentId(0), 80);
    h.set_body_volume(0, 80);
    let (saved, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&saved.to_bytes(), &h, &[]).unwrap();
    assert_eq!(h.bodies()[0].tick_events().next().unwrap().2, 60);
}

#[test]
fn tick_owner_repeat_mapper_reset() {
    for time in [1800, 1715, 1718, 1719, 1720, 1929] {
        let mut file = map(1, 60, "100,100,1000,2,0,L|300:100,2,200");
        file.insert_green_line(&format!("{time},-100,4,2,1,60,0,1"));
        let folder = ["soft-hitnormal2.wav".into(), "soft-slidertick2.wav".into(), "soft-hitclap.wav".into()];
        let base = dec(&file, &folder);
        let mut volume = base.clone();
        volume.set_volume(MomentId(1), 80);
        let mut index = base.clone();
        index.set_moment_state(MomentId(1), 60, [(lane(Hitsound::Normal, 2), 60)]);
        let mut skin = base;
        skin.add_hit(MomentId(1), lane(Hitsound::Clap, 0));
        for (h, expected_volume) in [(&volume, if time <= 1719 { 80 } else { 60 }), (&index, 60), (&skin, 60)] {
            let (out, problems) = comp(&file, h);
            // At 1719 ms the writer cannot fit another line before the 1719.29 ms lookup.
            if time == 1719 {
                assert!(matches!(problems.as_slice(), [SaveProblem { kind: ProblemKind::LookupWindowTaken, .. }]));
                continue;
            }
            assert!(problems.is_empty(), "{time}: {problems:?}");
            verify_compiled_osu(&out.to_bytes(), h, &folder).unwrap();
            assert_eq!(dec(&out, &folder).bodies()[0].tick_events().nth(1).unwrap().2, expected_volume);
        }
    }
}

#[test]
fn tick_owner_mapper_line_on_return_stays_independent() {
    let mut file = map(1, 60, "100,100,1000,2,0,L|300:100,2,200");
    file.insert_green_line("1800,-100,4,2,3,40,0,0");
    file.insert_green_line("2100,-100,4,2,1,60,0,0");
    let mut h = dec(&file, &[]);
    h.set_volume(MomentId(1), 80);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, &[]).unwrap();
    let corrupted = String::from_utf8(out.to_bytes()).unwrap().replace("2,3,40", "2,4,40");
    let err = verify_compiled_osu(corrupted.as_bytes(), &h, &[]).unwrap_err();
    assert_eq!(err.time_ms, Some(h.bodies()[0].ticks()[1].ms()));
}

#[test]
fn tick_owner_explicit_render_overrides_repeat_edit() {
    use dawsu_hitsounding::tick_render::{SliderEditHistory, TickWrite, apply_tick_greenlines};
    let file = map(1, 60, "100,100,1000,2,0,L|300:100,2,200");
    let base = dec(&file, &[]);
    let mut expected = base.clone();
    expected.set_volume(MomentId(1), 80);
    let (compiled, problems) = comp(&file, &expected);
    assert!(problems.is_empty(), "{problems:?}");
    let time_ms = base.bodies()[0].ticks()[1].ms();
    let writes = [TickWrite { time_ms, sample_set: SampleSet::Soft, custom_index: 100, volume: 35 }];
    SliderEditHistory::default().expect_ticks("diff", &mut expected, &base, &writes);
    let (out, _) = apply_tick_greenlines(&compiled, &writes);
    verify_compiled_osu(&out.to_bytes(), &expected, &[]).unwrap();
    let err = verify_compiled_osu(&compiled.to_bytes(), &expected, &[]).unwrap_err();
    assert_eq!(err.time_ms, Some(time_ms));
}

#[test]
fn tick_owner_skin_clap_keeps_timing_index() {
    check_repeat_addition("", SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) }, &[]);
}

#[test]
fn tick_owner_shadowed_skin_clap_changes_timing_index() {
    check_repeat_addition("", lane(Hitsound::Clap, 0), &["soft-hitclap.wav".into()]);
}

#[test]
fn tick_owner_explicit_edge_keeps_timing_samples() {
    check_repeat_addition(",0|0|0,0:0|2:0:3:90:|0:0", lane(Hitsound::Whistle, 3), &[]);
}

fn check_repeat_addition(edges: &str, addition: SampleIdentity, folder: &[String]) {
    let file = map(1, 60, &format!("100,100,1000,2,0,L|300:100,2,200{edges}"));
    let mut h = dec(&file, folder);
    h.add_hit(MomentId(1), addition);
    let (out, problems) = comp(&file, &h);
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&out.to_bytes(), &h, folder).unwrap();
}

#[test]
fn tick_owner_repeat_rejects_real_index_and_volume_drift() {
    let file = map(1, 60, "100,100,1000,2,0,L|300:100,2,200,0|0|0,0:0|2:0:3:90:|0:0");
    let mut h = dec(&file, &[]);
    h.add_hit(MomentId(1), lane(Hitsound::Whistle, 3));
    let bytes = String::from_utf8(comp(&file, &h).0.to_bytes()).unwrap();
    for (fields, detail) in [("0,60", "expected slider tick soft"), ("1,90", "expected slider tick volume")] {
        let changed = bytes.replace("[HitObjects]", &format!("1900,-100,4,2,{fields},0,0\r\n2000,-100,4,2,1,60,0,0\r\n[HitObjects]"));
        let error = verify_compiled_osu(changed.as_bytes(), &h, &[]).unwrap_err();
        assert!(error.detail.contains(detail), "{error}");
    }
}

#[test]
fn rendered_chain_body_and_orphan() {
    check_chain(1, 60, false, 3, 2, false, false);
}

#[test]
fn rendered_chain_two_ticks_clear() {
    check_chain(1, 60, false, 2, 2, false, false);
}

#[test]
fn rendered_chain_repeat() {
    for index_edit in [false, true] {
        check_chain(1, 60, true, 3, 2, false, index_edit);
    }
}

#[test]
fn rendered_matching_sample() {
    for repeat in [false, true] {
        check_chain(2, 60, repeat, 3, 2, false, false);
    }
}

#[test]
fn rendered_low_volume() {
    for repeat in [false, true] {
        check_chain(1, 3, repeat, 2, 1, false, false);
    }
}

#[test]
fn rendered_mapper_breaks_chain() {
    for repeat in [false, true] {
        check_chain(1, 60, repeat, 3, 2, true, false);
    }
}

fn check_chain(index: u32, volume: u32, repeat: bool, count: usize, rendered: usize, mapper: bool, index_edit: bool) {
    use dawsu_hitsounding::tick_render::{TickWrite, apply_tick_greenlines, compile_keeping_tick_sounds, find_tick_pair, remove_tick_pair};
    let spans = if repeat { 2 } else { 1 };
    let length = if count == 3 { 450 } else { 140 * count + 20 };
    let mut file = map(index, volume, &format!("100,100,1000,2,0,L|550:100,{spans},{length}"));
    let folder = ["soft-hitnormal2.wav".into(), "soft-slidertick2.wav".into()];
    let times: Vec<_> = dec(&file, &folder).bodies()[0].ticks().iter().map(|t| t.ms()).collect();
    let span = &times[times.len() - count..];
    if mapper {
        file.insert_green_line(&format!("{:.0},-100,4,2,1,60,0,0", span[0] + 100.0));
    }
    let writes: Vec<_> = span[..rendered]
        .iter()
        .enumerate()
        .map(|(i, &time_ms)| TickWrite {
            time_ms,
            sample_set: SampleSet::Soft,
            custom_index: if index == 2 { 2 } else { 100 + i as u32 },
            volume: if index == 2 { 60 } else { 35 + i as i32 * 5 },
        })
        .collect();
    let (base, _) = apply_tick_greenlines(&file, &writes);
    let save = |h: &Hitsounds| {
        let mut passes = 0;
        let (saved, problems) = compile_keeping_tick_sounds(
            &base,
            &times,
            |f| {
                passes += 1;
                assert!(passes <= 1 + rendered);
                Ok::<_, ()>(comp(f, h))
            },
            |r| Some(&mut r.0),
        )
        .unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        verify_compiled_osu(&saved.to_bytes(), h, &folder).unwrap();
        saved
    };
    let mut h = dec(&base, &folder);
    assert_eq!(save(&h).to_bytes(), base.to_bytes());
    if volume < 5 {
        assert_eq!(h.bodies()[0].tick_events().last().unwrap().2, 5);
    }
    if index_edit {
        h.set_moment_state(MomentId(1), 60, [(lane(Hitsound::Normal, 2), 60)]);
    } else if repeat {
        h.set_volume(MomentId(1), 80);
    } else {
        h.set_volume(MomentId(0), 80);
        h.set_body_volume(0, 80);
    }
    let mut saved = save(&h);
    if mapper {
        let marker = format!("{:.0},-100,4,2,1,60,0,0", span[0] + 100.0);
        let original = String::from_utf8(base.to_bytes()).unwrap();
        let edited = String::from_utf8(saved.to_bytes()).unwrap();
        assert_eq!(
            edited.split_once(&marker).unwrap().1.split_once("[HitObjects]").unwrap().0,
            original.split_once(&marker).unwrap().1.split_once("[HitObjects]").unwrap().0
        );
    }
    if count > rendered {
        assert_eq!(dec(&saved, &folder).bodies()[0].tick_events().last().unwrap().2, if mapper || index_edit { 60 } else { 80 });
    }
    let corrupted = String::from_utf8(saved.to_bytes()).unwrap().replace(",100,35,", ",100,36,");
    if index == 1 {
        assert!(verify_compiled_osu(corrupted.as_bytes(), &h, &folder).is_err());
    }
    for write in writes.iter().rev() {
        let pair = find_tick_pair(&saved, write.time_ms).unwrap();
        assert!(pair.revert.is_some(), "orphan at {}", write.time_ms);
        let before = saved.timing_points().len();
        remove_tick_pair(&mut saved, write.time_ms).unwrap();
        assert_eq!(saved.timing_points().len(), before - 2);
    }
}

#[test]
fn rendered_long_chain() {
    check_chain(1, 60, false, 16, 16, false, false);
}

fn save_first_body(points: &str, objects: &str) -> OsuFile {
    save_body_edits(points, objects, |_| {})
}

fn save_body_edits(points: &str, objects: &str, extra: impl FnOnce(&mut Hitsounds)) -> OsuFile {
    use dawsu_hitsounding::tick_render::compile_keeping_tick_sounds;
    let input = String::from_utf8(map(1, 60, objects).to_bytes()).unwrap().replace("0,500,4,2,1,60,1,0", points);
    let base = read(input.as_bytes());
    let mut h = dec(&base, &[]);
    let times: Vec<_> = h.bodies().iter().flat_map(|b| b.ticks().iter().map(|t| t.ms())).collect();
    h.set_volume(MomentId(0), 80);
    h.set_body_volume(0, 80);
    extra(&mut h);
    let mut passes = 0;
    let (saved, problems) = compile_keeping_tick_sounds(
        &base,
        &times,
        |f| {
            passes += 1;
            Ok::<_, ()>(comp(f, &h))
        },
        |r| Some(&mut r.0),
    )
    .unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    verify_compiled_osu(&saved.to_bytes(), &h, &[]).unwrap();
    assert_eq!(passes, 2);
    saved
}

const FIRST: &str = "100,100,1000,2,0,L|400:100,1,300";
const BOTH: &str = "100,100,1000,2,0,L|400:100,1,300\r\n100,100,5000,2,0,L|400:100,1,300";

#[test]
fn bounds_downstream_slider() {
    check_untouched(BOTH, 5500);
}

#[test]
fn bounds_return_span() {
    check_untouched("100,100,1000,2,0,L|400:100,2,300", 2143);
}

fn check_untouched(objects: &str, time: usize) {
    let downstream = format!("{time},-100,4,2,101,40,0,0\r\n{},-100,4,2,1,60,0,0", time + 5);
    let saved = save_first_body(&format!("0,500,4,2,1,60,1,0\r\n1500,-100,4,2,100,35,0,0\r\n1505,-100,4,2,1,60,0,0\r\n{downstream}"), objects);
    assert!(String::from_utf8(saved.to_bytes()).unwrap().contains(&downstream));
    let summary = saved.change_summary();
    assert_eq!((summary.green_lines_removed, summary.green_lines_added), (2, 4));
}

#[test]
fn bounds_fractional_mapper_sv() {
    let downstream = "5500,-100,4,2,101,40,0,0\r\n5501,-50,4,2,1,90,0,0";
    let saved = save_first_body(&format!("0,500.6,4,2,1,60,1,0\r\n1501,-100.000000,4,2,100,35,0,0\r\n1506,-100.000000,4,2,1,60,0,0\r\n{downstream}"), BOTH);
    assert!(String::from_utf8(saved.to_bytes()).unwrap().contains(downstream));
}

const LOW: &str = "0,500,4,2,1,3,1,0\r\n1500,-100,4,2,100,35,0,0\r\n1505,-100,4,2,1,5,0,0";

#[test]
fn bounds_unsorted_floor() {
    let saved =
        save_first_body(&format!("5000,-100,4,2,1,60,0,0\r\n6000,-100,4,2,1,60,0,0\r\n7000,-100,4,2,1,60,0,0\r\n8000,-100,4,2,1,60,0,0\r\n{LOW}"), FIRST);
    assert!(saved.timing_points().iter().any(|p| p.time().round() == 2071.0 && p.volume() == Some(5)));
}

#[test]
fn bounds_unsorted_mapper() {
    let points = format!("{LOW}\r\n5000,-100,4,2,1,60,0,0\r\n6000,-100,4,2,1,60,0,0\r\n2000,-100,4,2,1,3,0,0");
    save_first_body(&points, FIRST);
    // A second edit after the mapper reset forces a new restore at the first tail.
    let saved = save_body_edits(&points, &format!("{FIRST}\r\n100,100,2050,2,0,L|200:100,1,100"), |h| {
        let i = h.moments().iter().position(|m| m.time().ms() == 2050.0).unwrap();
        h.set_volume(MomentId(i), 75);
        h.set_body_volume(1, 75);
    });
    assert!(saved.timing_points().iter().any(|p| p.time().round() == 2071.0 && p.volume() == Some(3)));
}
