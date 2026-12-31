use super::*;

fn read(timing: &str) -> OsuFile {
    let raw = format!("osu file format v14\r\n\r\n[TimingPoints]\r\n{timing}\r\n[HitObjects]\r\n");
    OsuFile::read(raw.into_bytes()).file
}

#[test]
fn dawsus_own_tick_pair_is_found_and_removed_whole() {
    let file = read("0,500,4,2,1,80,1,0\r\n1000,-50,4,2,1,70,0,1\r\n");
    let write = [TickWrite { time_ms: 1250.0, sample_set: SampleSet::Drum, custom_index: 3, volume: 90 }];
    let (patched, _) = apply_tick_greenlines(&file, &write);
    let pair = find_tick_pair(&patched, 1250.0).expect("dawsu!'s own pair");
    assert_eq!(pair.sound, TickSound { sample_set: SampleSet::Drum, custom_index: 3, volume: 90 });
    assert!(pair.revert.is_some());
    let mut cleared = patched.clone();
    assert_eq!(remove_tick_pair(&mut cleared, 1250.0), Some(pair.sound));
    assert_eq!(cleared.to_bytes(), file.to_bytes(), "removing the pair restores the file byte for byte");
}

#[test]
fn a_tick_that_rounds_up_onto_a_mapper_line_keeps_that_line_in_force() {
    // The tick at 1500.6 ms is written at 1501, after the mapper's SV and volume line there.
    let file = read("0,500.6,4,2,1,60,1,0\r\n1501,-50,4,2,1,90,0,1\r\n");
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1500.6, sample_set: SampleSet::Drum, custom_index: 2, volume: 70 }]);
    let lines: Vec<String> =
        patched.timing_points().iter().map(|tp| format!("{},{},{:?},{:?}", tp.time(), tp.beat_length(), tp.volume(), tp.effects())).collect();
    assert_eq!(lines, ["0,500.6,Some(60),Some(0)", "1501,-50,Some(90),Some(1)", "1501,-50,Some(70),Some(1)", "1506,-50,Some(90),Some(1)"]);
    let pair = find_tick_pair(&patched, 1500.6).expect("dawsu!'s own pair");
    assert!(pair.revert.is_some());
    let mut cleared = patched.clone();
    assert!(remove_tick_pair(&mut cleared, 1500.6).is_some());
    assert_eq!(cleared.to_bytes(), file.to_bytes(), "clearing leaves the mapper's line as it was");
}

#[test]
fn a_mapper_line_between_the_rounded_and_the_real_tick_time_is_never_overridden() {
    // The tick at 1500.4 ms is written at 1500, before the mapper's line at 1500.2: that line
    // puts its own SV and volume in force, so no revert line may put the old ones back.
    let file = read("0,500,4,2,1,60,1,0\r\n1500.2,-50,4,2,1,90,0,0\r\n");
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1500.4, sample_set: SampleSet::Drum, custom_index: 2, volume: 70 }]);
    let lines: Vec<String> = patched.timing_points().iter().map(|tp| format!("{},{},{:?}", tp.time(), tp.beat_length(), tp.volume())).collect();
    assert_eq!(lines, ["0,500,Some(60)", "1500,-100,Some(70)", "1500.2,-50,Some(90)"]);
    let pair = find_tick_pair(&patched, 1500.4).expect("dawsu!'s own tick line");
    assert_eq!(pair.revert, None);
    let mut cleared = patched.clone();
    assert!(remove_tick_pair(&mut cleared, 1500.4).is_some());
    assert_eq!(cleared.to_bytes(), file.to_bytes(), "clearing leaves the mapper's line as it was");
}

#[test]
fn a_tick_line_right_after_a_red_line_carries_sv_1() {
    let file = read("0,500,4,2,1,80,1,0\r\n");
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 250.0, sample_set: SampleSet::Soft, custom_index: 2, volume: 60 }]);
    assert!(find_tick_pair(&patched, 250.0).is_some());
}

#[test]
fn a_mapper_line_that_changes_sv_or_kiai_is_not_a_tick_pair() {
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-50,4,3,2,60,0,0\r\n1505,-100,4,2,1,60,0,0\r\n"), 1500.0), None, "SV change");
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-100,4,3,2,60,0,1\r\n1505,-100,4,2,1,60,0,1\r\n"), 1500.0), None, "kiai change");
}

#[test]
fn a_line_after_the_tick_that_changes_sv_is_never_taken_as_its_revert() {
    let file = read("0,500,4,2,1,80,1,0\r\n1500,-100,4,3,2,60,0,0\r\n1505,-50,4,2,1,60,0,1\r\n");
    let pair = find_tick_pair(&file, 1500.0).expect("the tick line itself changes only the sample");
    assert_eq!(pair.revert, None);
}

#[test]
fn a_mapper_sample_line_that_left_no_room_for_the_revert_is_never_taken_as_it() {
    // The mapper's volume line 4 ms after the tick blocks the revert, so the tick line stands
    // alone; clearing the tick must leave the mapper's line, which keeps SV and kiai.
    let file = read("0,500,4,2,1,80,1,0\r\n1504,-100,4,2,1,60,0,0\r\n");
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 2, volume: 90 }]);
    let pair = find_tick_pair(&patched, 1500.0).expect("dawsu!'s tick line");
    assert_eq!(pair.revert, None, "the mapper's volume line is not dawsu!'s revert");
    let mut cleared = patched.clone();
    remove_tick_pair(&mut cleared, 1500.0);
    assert_eq!(cleared.to_bytes(), file.to_bytes(), "only dawsu!'s tick line goes");
}

#[test]
fn a_lone_sample_line_with_no_line_right_after_it_is_never_dawsus() {
    // dawsu! always writes a restore line unless another line sits within 5 ms after the tick.
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-100,4,2,2,40,0,0\r\n"), 1500.0), None);
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-100,4,2,2,40,0,0\r\n1600,-100,4,2,1,80,0,0\r\n"), 1500.0), None);
}

#[test]
fn a_mapper_line_1_ms_after_the_tick_never_hides_or_replaces_dawsus_tick_line() {
    let file = read("0,500,4,2,1,80,1,0\r\n1501,-100,4,2,2,60,0,0\r\n");
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 3, volume: 90 }]);
    let pair = find_tick_pair(&patched, 1500.0).expect("dawsu!'s tick line");
    assert_eq!(pair.sound.custom_index, 3, "the 1500 ms line, not the mapper's 1501 ms line");
    let mut cleared = patched.clone();
    remove_tick_pair(&mut cleared, 1500.0);
    assert_eq!(cleared.to_bytes(), file.to_bytes());
}

#[test]
fn a_format_v4_tick_pair_is_found_at_song_time_and_removed_whole() {
    let file = OsuFile::read(b"osu file format v4\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,80,1,0\r\n\r\n[HitObjects]\r\n".to_vec()).file;
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1250.0, sample_set: SampleSet::Soft, custom_index: 2, volume: 70 }]);
    let pair = find_tick_pair(&patched, 1250.0).expect("found at song time, offset included");
    assert!(pair.revert.is_some());
    let mut cleared = patched.clone();
    remove_tick_pair(&mut cleared, 1250.0);
    assert_eq!(cleared.to_bytes(), file.to_bytes());
}

#[test]
fn dawsus_tick_line_after_a_mapper_sv_line_at_the_same_time_is_found() {
    let file = read("0,500,4,2,1,80,1,0\r\n1500,-50,4,3,2,60,0,1\r\n1505,-100,4,2,1,60,0,0\r\n");
    assert_eq!(find_tick_pair(&file, 1500.0), None, "the mapper's SV line is not a tick sound");
    let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 3, volume: 90 }]);
    let pair = find_tick_pair(&patched, 1500.0).expect("dawsu!'s line written after the mapper's");
    assert_eq!(pair.sound.custom_index, 3);
    let mut cleared = patched.clone();
    remove_tick_pair(&mut cleared, 1500.0);
    assert_eq!(cleared.to_bytes(), file.to_bytes());
}

#[test]
fn a_compile_that_changes_the_volume_before_a_tick_sound_gets_a_fresh_restore_line() {
    let file = read("0,500,4,2,1,60,1,0\r\n");
    let (ticked, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 2, volume: 90 }]);
    let louder = |base: &OsuFile| {
        let mut out = base.clone();
        out.insert_green_line("1000,-100,4,2,1,80,0,0");
        Ok::<_, ()>(out)
    };
    let out = compile_keeping_tick_sounds(&ticked, &[1500.0], louder, |f| Some(f)).unwrap();
    let lines: Vec<String> = out.timing_points().iter().map(|tp| format!("{},{:?}", tp.time(), tp.volume())).collect();
    assert_eq!(lines, ["0,Some(60)", "1000,Some(80)", "1500,Some(90)", "1505,Some(80)"], "the restore line puts back the compiled 80");
    let unchanged = compile_keeping_tick_sounds(&ticked, &[1500.0], |base| Ok::<_, ()>(base.clone()), |f| Some(f)).unwrap();
    assert_eq!(unchanged.to_bytes(), ticked.to_bytes(), "a compile that keeps the volume leaves the tick sound as it is");
}

#[test]
fn tick_greenlines_write_and_revert_at_plus_5ms_and_rollback_cleanly() {
    let raw = concat!(
        "osu file format v14\r\n\r\n",
        "[General]\r\nMode: 0\r\n\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,80,1,0\r\n\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    let file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let writes = vec![TickWrite { time_ms: 1250.0, sample_set: SampleSet::Drum, custom_index: 100, volume: 90 }];
    let (patched, count) = apply_tick_greenlines(&file, &writes);
    assert_eq!(count, 1);
    let tps = patched.timing_points();
    assert_eq!(tps.len(), 3, "red line + tick line + revert line");
    assert_eq!(tps[1].time(), 1250.0);
    assert_eq!(tps[1].sample_index(), Some(100));
    assert_eq!(tps[1].volume(), Some(90));
    assert_eq!(tps[2].time(), 1255.0);
    assert_eq!(tps[2].sample_index(), Some(1));
    assert_eq!(tps[2].volume(), Some(80));

    let mut history = SliderEditHistory::default();
    history.record_ticks("Hard.osu", &writes);
    let (restored, removed) = history.restore_ticks("Hard.osu", &patched);
    assert_eq!(removed, 2);
    assert_eq!(restored.timing_points().len(), 1);
    assert_eq!(restored.to_bytes(), file.to_bytes());
}

#[test]
fn restore_keeps_a_mapper_line_right_after_the_tick() {
    let writes = [TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 100, volume: 90 }];
    for (what, line) in [
        ("SV at 1504", "1504,-50,4,2,1,80,0,0"),
        ("kiai at 1504", "1504,-100,4,2,1,80,0,1"),
        ("volume at 1504", "1504,-100,4,2,1,60,0,0"),
        ("SV at 1505", "1505,-50,4,2,1,80,0,0"),
        ("kiai at 1505", "1505,-100,4,2,1,80,0,1"),
        ("volume at 1505", "1505,-100,4,2,1,60,0,0"),
    ] {
        let file = read(&format!("0,500,4,2,1,80,1,0\r\n{line}\r\n"));
        let (patched, _) = apply_tick_greenlines(&file, &writes);
        let mut history = SliderEditHistory::default();
        history.record_ticks("Hard.osu", &writes);
        let (restored, _) = history.restore_ticks("Hard.osu", &patched);
        assert_eq!(String::from_utf8(restored.to_bytes()), String::from_utf8(file.to_bytes()), "{what}");
    }
}

#[test]
fn restore_takes_a_pair_that_osu_saved_with_its_own_digits() {
    let file = read("0,500,4,2,1,60,1,0\r\n");
    let writes = [TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 100, volume: 90 }];
    let (patched, _) = apply_tick_greenlines(&file, &writes);
    let saved = String::from_utf8(patched.to_bytes()).unwrap().replace("-100.000000", "-100");
    assert_eq!(saved.matches(",-100,").count(), 2);
    let mut history = SliderEditHistory::default();
    history.record_ticks("Hard.osu", &writes);
    let (restored, removed) = history.restore_ticks("Hard.osu", &OsuFile::read(saved.into_bytes()).file);
    assert_eq!(removed, 2);
    assert_eq!(restored.to_bytes(), file.to_bytes());
}

#[test]
fn restore_takes_dawsus_own_restore_line_after_the_volume_before_the_tick_changed() {
    let mut file = read("0,500,4,2,1,60,1,0\r\n");
    let writes = [TickWrite { time_ms: 1500.0, sample_set: SampleSet::Drum, custom_index: 100, volume: 90 }];
    let (mut patched, _) = apply_tick_greenlines(&file, &writes);
    for map in [&mut file, &mut patched] {
        map.insert_green_line("1000,-100,4,2,1,80,0,0");
    }
    let mut history = SliderEditHistory::default();
    history.record_ticks("Hard.osu", &writes);
    let (restored, removed) = history.restore_ticks("Hard.osu", &patched);
    assert_eq!(removed, 2);
    assert_eq!(restored.to_bytes(), file.to_bytes());
}
