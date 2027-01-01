use super::*;

fn inspect(events: &str, objects: &str, volume: i32) -> Vec<Finding> {
    let file = OsuFile::read(format!(
        "osu file format v14\n[General]\nMode:0\n[Events]\n{events}\n[Difficulty]\nSliderMultiplier:1\n[TimingPoints]\n0,500,4,1,1,{volume},1,0\n[HitObjects]\n{objects}\n"
    ).into_bytes()).file;
    let crate::Decompiled::Done(h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
    check(&h, &file, false)
}

#[test]
fn quiet_hits_are_reported_but_not_a_slider_end_muted_on_purpose() {
    // Circles in a row are one line.
    let objects = (0..7).map(|i| format!("100,100,{},1,2", 59500 + i * 1000)).collect::<Vec<_>>().join("\n");
    let rows = inspect("", &objects, 10);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].time, Some(59500.));
    assert_eq!(rows[0].message, "7 quiet circles (10%) through 01:05:500");

    // A slider, part by part.
    let slider = "100,100,1000,2,0,L|200:100,2,100,2|0|0";
    let rows = inspect("", slider, 10);
    assert_eq!(
        rows.iter().map(|r| (r.level, r.message.as_str())).collect::<Vec<_>>(),
        [(Level::Warning, "Slider head volume is 10%"), (Level::Warning, "Slider repeat volume is 10%"), (Level::Minor, "Slider tail volume is 10%"),]
    );
    assert_eq!(inspect("", slider, 5).len(), 2);
    assert_eq!(inspect("", &slider.replace("2|0|0", "2|0|2"), 5).len(), 3);

    // The last part is the end, in any order.
    let file = OsuFile::read(b"osu file format v14\n[TimingPoints]\n0,500,4,1,1,10,1,0\n[HitObjects]\n100,100,1000,2,0,L|200:100,2,100,2|0|0\n".to_vec()).file;
    let crate::Decompiled::Done(mut h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
    h.moments.reverse();
    assert_eq!(check(&h, &file, true)[2].level, Level::Minor);
}

#[test]
fn a_long_stretch_without_hitsounds_is_reported_but_not_over_breaks_and_spinners() {
    {
        fn run(events: &str, spinner: &str, flag: i32, hs: bool) -> Vec<Finding> {
            let file=OsuFile::read(format!("osu file format v14\n[General]\nMode:0\n[Events]\n{events}\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,{flag},0:0:1:0:\n256,192,2000,1,0,0:0:2:0:\n256,192,3000,1,0,0:0:3:0:\n256,192,4000,1,0,0:0:4:0:\n{spinner}\n256,192,15000,1,{flag},0:0:1:0:\n").into_bytes()).file;
            let crate::Decompiled::Done(h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
            check(&h, &file, hs)
        }
        assert_eq!(run("", "", 2, false)[0].level, Level::Warning);
        assert_eq!(run("", "", 1, false)[0].level, Level::Warning);
        assert!(run("2,6000,10000", "", 2, false).is_empty());
        assert!(run("", "256,192,5000,8,0,9000,0:0:0:5:", 2, false).is_empty());
        assert_eq!(run("", "", 0, false)[0].level, Level::Problem);
        assert!(run("", "", 0, true).is_empty());
    }

    // A break or spinner splits a stretch, and one that runs to the end is reported.
    for (events, spinner) in [("2,7000,12000", ""), ("", "256,192,7100,8,0,12000")] {
        let objects = format!("100,100,0,1,2\n100,100,3000,1,0\n100,100,7000,1,0\n{spinner}\n100,100,13000,1,0\n100,100,16000,1,0\n100,100,19000,1,2");
        assert!(inspect(events, &objects, 80).is_empty());
    }
    for (events, spinner) in [("2,13100,18000", ""), ("", "256,192,13100,8,0,18000")] {
        let objects = format!("100,100,0,1,2\n100,100,3000,1,0\n100,100,7000,1,0\n100,100,13000,1,0\n{spinner}\n100,100,19000,1,0");
        let rows = inspect(events, &objects, 80);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].level, rows[0].time), (Level::Warning, Some(0.)));
    }

    // Circles with a named file still change the sample set.
    let objects = "100,100,0,1,0,1:0:0:0:a.wav\n100,100,500,1,0,2:0:0:0:b.wav";
    assert!(inspect("", objects, 80).is_empty());
    assert_eq!(inspect("", &objects.replace("2:0:", "1:0:"), 80)[0].level, Level::Problem);

    // The hitnormal of a slider counts for each of its ends.
    for (slides, edges) in [(1, "1|0"), (1, "0|1"), (2, "0|1|0")] {
        assert!(inspect("", &format!("100,100,1000,2,0,L|200:100,{slides},100,{edges}"), 80).is_empty(), "{edges}");
    }
    assert!(inspect("", "100,100,1000,2,1,L|200:100,1,100", 80).is_empty());
    assert_eq!(inspect("", "100,100,1000,2,1,L|200:100,1,100,0|0", 80)[0].level, Level::Problem);

    // A hit that was added last counts at its time.
    let circles = (1..15).map(|i| format!("100,100,{},1,0", i * 3000)).collect::<Vec<_>>().join("\n");
    let objects = format!("100,100,0,1,2\n{circles}\n100,100,20000,1,8\n100,100,45000,1,2");
    let file = OsuFile::read(format!("osu file format v14\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n{objects}\n").into_bytes()).file;
    let crate::Decompiled::Done(mut h) = crate::decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!() };
    h.moments.sort_by(|a, b| a.time().ms().total_cmp(&b.time().ms()));
    let in_order = format!("{:?}", check(&h, &file, false));
    let clap = h.moments.iter().position(|m| m.time().ms() == 20000.).unwrap();
    let clap = h.moments.remove(clap);
    h.moments.push(clap);
    assert_eq!(format!("{:?}", check(&h, &file, false)), in_order);
}

#[test]
fn boundaries() {
    use Level::*;
    for (k, expected) in [
        (Kind::Head, [Some(Warning), Some(Warning), Some(Minor), Some(Minor), None]),
        (Kind::Repeat, [Some(Warning), Some(Warning), None, None, None]),
        (Kind::Tail, [None, Some(Minor), None, None, None]),
    ] {
        assert_eq!([5, 10, 11, 20, 21].map(|v| quiet(k, v, false)), expected)
    }
    assert_eq!(quiet(Kind::Tail, 5, true), Some(Minor));
    assert_eq!(quiet(Kind::Tail, 4, false), Some(Minor));
    assert_eq!(gap(12000., 3), None);
    assert_eq!(gap(12001., 2), None);
    assert_eq!(gap(12001., 3), Some(Warning));
    assert_eq!(gap(36000., 9), Some(Warning));
    assert_eq!(gap(36001., 9), Some(Problem));
}
