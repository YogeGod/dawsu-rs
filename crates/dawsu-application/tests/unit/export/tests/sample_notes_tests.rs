//! Export's warnings about its own new sound files name the hit that plays them.

use super::left_out_tests::{SKIN, difficulty, set};
use super::*;
use crate::output::{FirstUse, SampleNote};
use dawsu_foundation::safe_write::write_new;

const NAMES: [&str; 3] = ["soft-hitnormal3.wav", "drum-hitnormal4.wav", "drum-hitclap4.wav"];

/// Two loud hitnormals at 1000 and 3000 ms (a file named after its contents) and a loud hitnormal
/// with a quieter clap of another number at 2000 ms (numbered files).
fn loud(name: &str) -> left_out_tests::Set {
    let pair = |time: u32| [format!("256,192,{time},1,0,2:0:3:100:"), format!("300,192,{time},1,0,3:0:4:100:")];
    let [a, b] = pair(1000);
    let [c, d] = pair(3000);
    let hits = [&a, &b, "256,192,2000,1,0,2:0:3:100:", "300,192,2000,1,0,3:0:4:100:", "300,192,2000,1,8,3:0:4:80:", &c, &d];
    let source = difficulty(0, "HS", SKIN, &hits);
    let circle = |time: u32| format!("100,100,{time},1,0,0:0:0:0:");
    let (one, two, three) = (circle(1000), circle(2000), circle(3000));
    // The first difficulty of the write has no object at 1000 ms.
    let targets = [("easy", difficulty(0, "Easy", SKIN, &[&two, &three])), ("hard", difficulty(0, "Hard", SKIN, &[&one, &two, &three]))];
    let set = set(name, &source, &targets, &NAMES);
    let tone: Vec<f32> = (0..9600).map(|n| ((n / 2) as f32 * 0.13).cos() * 0.98).collect();
    for name in NAMES {
        write_new(&set.scratch.path(name), &dawsu_export::mixdown::encode_wav16(&tone).unwrap()).unwrap();
    }
    set
}

fn first_use(difficulty: &str, time: f64, others: usize) -> Option<FirstUse> {
    Some(FirstUse { difficulty: difficulty.into(), time, others })
}

#[test]
fn a_new_file_names_the_earliest_hit_of_the_difficulties_that_play_it() {
    let mut set = loud("sample-notes-first-use");
    set.preview();
    let plan = set.plan();
    let (digits, numbered): (Vec<&SampleNote>, Vec<_>) = plan.sample_notes().iter().partition(|note| note.name_is_digits);
    // Each difficulty gets a file of its own for the pair, and each file names its own hits.
    let uses: Vec<_> = digits.iter().map(|note| note.first_use.clone()).collect();
    assert_eq!(uses, [first_use("Easy", 3000.0, 0), first_use("Hard", 1000.0, 1)]);
    assert!(digits.iter().all(|note| note.file_name.starts_with("dawsu-mix-")));
    assert!(!numbered.is_empty(), "the hit with a clap has numbered files");
    for note in numbered {
        assert_eq!(note.first_use, first_use("Easy", 2000.0, 1), "both play it, the first is named: {note:?}");
    }
}

/// The review of Generate and the data of the review keep the exact names.
#[test]
fn every_warned_file_is_in_the_notes_once_and_the_review_keeps_its_name() {
    let mut set = loud("sample-notes-complete");
    set.preview();
    let plan = set.plan();
    let review = plan.sample_warning_lines();
    assert!(!review.is_empty());
    let names: Vec<_> = plan.sample_notes().iter().map(|note| note.file_name.as_str()).collect();
    for line in &review {
        assert_eq!(names.iter().filter(|name| line.starts_with(**name)).count(), 1, "{line}");
    }
    for note in plan.sample_notes() {
        assert!(review.iter().any(|line| line.starts_with(&note.file_name)), "{note:?}");
    }
}

#[test]
fn a_file_that_no_planned_hit_plays_has_no_time() {
    let mut set = loud("sample-notes-unplaced");
    set.preview();
    let plan = &mut set.app.save_export.export.preview.as_mut().unwrap().plan;
    plan.files.clear();
    plan.check_staged_mixes();
    assert!(!plan.sample_notes().is_empty());
    assert!(plan.sample_notes().iter().all(|note| note.first_use.is_none()));
}
