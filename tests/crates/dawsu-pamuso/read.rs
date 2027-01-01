//! The safe call, with text that is hard on a C library.

use dawsu_pamuso::Reading;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The safe call, with a temp file of its own.
fn read(timing_points: &[&str], hit_objects: &[&str]) -> Option<Reading> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = format!("_dawsu-test-read-{}-{}.temp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    dawsu_pamuso::read(timing_points, hit_objects, || std::env::temp_dir().join(name))
}

const RED: &str = "0,500,4,1,0,60,1,0";
const CIRCLE: &str = "256,192,500,1,0,0:0:0:0:";

#[test]
fn values_and_text_belong_to_their_line() {
    let slider = "100,120,2000,2,4,L|200:100,2,100.5,2|0|8,1:2|0:0|3:1,1:2:3:40:kick.wav";
    let reading = read(&["no comma", RED, "", "250,-66.6666666666667,3,2,7,45,0,1"], &["[x],", CIRCLE, slider]).unwrap();
    assert!(reading.timing_point(0).is_none() && reading.timing_point(2).is_none() && reading.timing_point(4).is_none());
    assert_eq!(reading.timing_point(1).unwrap().1, RED.as_bytes());
    let (green, text) = reading.timing_point(3).unwrap();
    assert_eq!(text, b"250,-66.6666666666667,3,2,7,45,0,1");
    assert_eq!((green.time, green.beat_length, green.uninherited), (250.0, -66.6666666666667, false));
    assert_eq!((green.meter, green.sample_set, green.sample_index, green.volume), (3, 2, 7, 45));
    assert!(green.effects.kiai && !green.effects.omit_barline);

    assert!(reading.hit_object(0).is_none());
    let (circle, text) = reading.hit_object(1).unwrap();
    assert_eq!((circle.position.x, circle.position.y, circle.hit_time, circle.type_bits), (256, 192, 500, 1));
    assert!(circle.slider.edge_sounds().is_empty() && circle.slider.edge_sets().is_empty() && circle.sample.filename().is_empty());
    assert_eq!(text, CIRCLE.as_bytes());
    let (object, text) = reading.hit_object(2).unwrap();
    assert_eq!(text, slider.as_bytes());
    assert_eq!((object.hitsounds, object.slider.slides, object.slider.visual_length), (4, 2, 100.5));
    assert_eq!(object.slider.edge_sounds(), [2, 0, 8]);
    assert_eq!(object.slider.edge_sets().iter().map(|s| (s.normal_set, s.addition_set)).collect::<Vec<_>>(), [(1, 2), (0, 0), (3, 1)]);
    assert_eq!((object.sample.set.normal_set, object.sample.set.addition_set, object.sample.index, object.sample.volume), (1, 2, 3, 40));
    assert_eq!(object.sample.filename(), b"kick.wav");
}

#[test]
fn odd_lines_do_not_disturb_the_others() {
    let bad = [
        "1,1,1,1,0,0:0:0:0:a\0b.wav",
        "1,1,1,1,0,0:0:0:0:a\u{1a}b.wav",
        "1,1,1,1,0,0:0:0:0:\n2,2,2,1,0,0:0:0:0:",
        "1,1,1,1,0,0:0:0:0:\r",
        "//1,1,1,1,0,0:0:0:0:",
        "[HitObjects],",
        "100,100,2000,2,0,,1,100",
        "100,100,2000,2,0",
        "256 192",
        "",
    ];
    for line in bad {
        let reading = read(&[RED, line, RED], &[CIRCLE, line, CIRCLE]).unwrap_or_else(|| panic!("nothing read with {line:?}"));
        assert!(reading.hit_object(1).is_none(), "{line:?}");
        for i in [0, 2] {
            assert_eq!(reading.timing_point(i).unwrap().1, RED.as_bytes(), "{line:?}");
            assert_eq!(reading.hit_object(i).unwrap().1, CIRCLE.as_bytes(), "{line:?}");
        }
    }

    {
        let slider = "99999999999,1e99,-99999999999,2,0,é|1e30:NaN|-1e300:inf|3,99999999999,1e999,a|b,1|2:|:,::::é";
        let reading = read(&["1e999,nan,99999999999,x"], &[slider, CIRCLE]).unwrap();
        assert!(reading.timing_point(0).is_some() && reading.hit_object(0).is_some(), "numbers out of range");
        assert_eq!(reading.hit_object(1).unwrap().1, CIRCLE.as_bytes(), "numbers out of range");
    }

    {
        let line = "256,192,500,1,0,0:0:0:70:太鼓 🥁.wav";
        let reading = read(&[], &[line]).unwrap();
        let (object, text) = reading.hit_object(0).unwrap();
        assert_eq!((object.sample.filename(), text), ("太鼓 🥁.wav".as_bytes(), line.as_bytes()), "Japanese and emoji in a file name");
    }

    assert!(read(&[], &[]).is_none(), "no line that can be read");
    assert!(read(&["", "no comma"], &["[x],"]).is_none(), "no line that can be read");
    assert!(dawsu_pamuso::read(&[""], &[], || panic!("no line is left, so no file is needed")).is_none(), "no line that can be read");
}

#[test]
fn two_threads_at_once_keep_their_own_text() {
    std::thread::scope(|scope| {
        for thread in 0..2 {
            scope.spawn(move || {
                for round in 0..300 {
                    let lines: Vec<String> = (0..200 + thread * 100).map(|i| format!("{thread},{round},{i},1,0,0:0:0:0:")).collect();
                    let reading = read(&[], &lines.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
                    for (i, line) in lines.iter().enumerate() {
                        assert_eq!(reading.hit_object(i).unwrap().1, line.as_bytes());
                    }
                }
            });
        }
    });
}
