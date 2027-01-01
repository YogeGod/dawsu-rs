use super::*;

fn read(timing: &str) -> OsuFile {
    let raw = format!("osu file format v14\r\n\r\n[TimingPoints]\r\n{timing}\r\n[HitObjects]\r\n");
    OsuFile::read(raw.into_bytes()).file
}

#[test]
fn a_tick_sound_is_found_again_and_removed_without_touching_the_mappers_lines() {
    use SampleSet::{Drum, Soft};
    let v4 = OsuFile::read(b"osu file format v4\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,80,1,0\r\n\r\n[HitObjects]\r\n".to_vec()).file;
    // With the tick's time and sound, and whether a line must put the old sound back.
    for (what, file, time_ms, (sample_set, custom_index, volume), revert) in [
        ("after a green line", read("0,500,4,2,1,80,1,0\r\n1000,-50,4,2,1,70,0,1\r\n"), 1250.0, (Drum, 3, 90), Some(true)),
        ("right after a red line", read("0,500,4,2,1,80,1,0\r\n"), 250.0, (Soft, 2, 60), None),
        ("song time of a v4 map", v4, 1250.0, (Soft, 2, 70), Some(true)),
        // The mapper's volume line 4 ms after the tick blocks the revert, so the tick line stands
        // alone; clearing the tick must leave the mapper's line, which keeps SV and kiai.
        ("no room for the revert", read("0,500,4,2,1,80,1,0\r\n1504,-100,4,2,1,60,0,0\r\n"), 1500.0, (Drum, 2, 90), Some(false)),
        ("a mapper line 1 ms later", read("0,500,4,2,1,80,1,0\r\n1501,-100,4,2,2,60,0,0\r\n"), 1500.0, (Drum, 3, 90), None),
        ("a mapper SV line at its time", read("0,500,4,2,1,80,1,0\r\n1500,-50,4,3,2,60,0,1\r\n1505,-100,4,2,1,60,0,0\r\n"), 1500.0, (Drum, 3, 90), None),
    ] {
        let (patched, _) = apply_tick_greenlines(&file, &[TickWrite { time_ms, sample_set, custom_index, volume }]);
        let pair = find_tick_pair(&patched, time_ms).unwrap_or_else(|| panic!("{what}: dawsu!'s own pair"));
        assert_eq!(pair.sound, TickSound { sample_set, custom_index, volume }, "{what}");
        if let Some(revert) = revert {
            assert_eq!(pair.revert.is_some(), revert, "{what}");
        }
        let mut cleared = patched.clone();
        assert_eq!(remove_tick_pair(&mut cleared, time_ms), Some(pair.sound), "{what}");
        assert_eq!(cleared.to_bytes(), file.to_bytes(), "{what}: only dawsu!'s lines go");
    }
}

#[test]
fn the_sound_after_a_tick_stays_as_the_mapper_had_it() {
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

    // A Save that changes the volume before the tick.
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
fn a_line_of_the_mapper_is_never_taken_for_a_tick_sound() {
    let sv_line = read("0,500,4,2,1,80,1,0\r\n1500,-50,4,3,2,60,0,1\r\n1505,-100,4,2,1,60,0,0\r\n");
    assert_eq!(find_tick_pair(&sv_line, 1500.0), None, "the mapper's SV line is not a tick sound");
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-50,4,3,2,60,0,0\r\n1505,-100,4,2,1,60,0,0\r\n"), 1500.0), None, "SV change");
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-100,4,3,2,60,0,1\r\n1505,-100,4,2,1,60,0,1\r\n"), 1500.0), None, "kiai change");

    // A line after the tick that changes the SV.
    let file = read("0,500,4,2,1,80,1,0\r\n1500,-100,4,3,2,60,0,0\r\n1505,-50,4,2,1,60,0,1\r\n");
    let pair = find_tick_pair(&file, 1500.0).expect("the tick line itself changes only the sample");
    assert_eq!(pair.revert, None);

    // A line with nothing right after it.
    // dawsu! always writes a restore line unless another line sits within 5 ms after the tick.
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-100,4,2,2,40,0,0\r\n"), 1500.0), None);
    assert_eq!(find_tick_pair(&read("0,500,4,2,1,80,1,0\r\n1500,-100,4,2,2,40,0,0\r\n1600,-100,4,2,1,80,0,0\r\n"), 1500.0), None);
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

    // The same after osu! saved the lines with its own digits.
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

    // The same after the volume before the tick changed.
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
