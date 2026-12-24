//! Hitsounds that changed in osu! since the last Export stay there (owner, 2026-12-23).

use super::*;
use crate::played::played;
use std::collections::BTreeSet;

const NO_CLAP: &str = "256,192,1000,1,0,2:2:2:0:\n";
const OSU_CLAP: &str = "256,192,1500,1,8,0:0:0:0:\n";
const TICK: &str = "Sample,1250,0,\"tick.wav\",70\n";

impl Desk {
    /// Whether each object of the difficulty in osu! claps.
    fn claps(&self, name: &str) -> Vec<bool> {
        OsuFile::read(std::fs::read(self.osu(name)).unwrap()).file.hit_objects().iter().map(|object| object.hitsound() & 8 != 0).collect()
    }

    fn versions(&self) -> PathBuf {
        self.computer.data.join("project-links").join(&self.origin.project_id)
    }

    /// The project as an older dawsu! left it.
    fn forget_versions(&self) {
        std::fs::remove_dir_all(self.versions()).unwrap();
    }
}

fn hard(plan: &Plan) -> &to_osu::Row {
    plan.difficulties.iter().find(|row| row.name == "Hard").unwrap()
}

fn replace() -> Choices {
    Choices { replace: BTreeSet::from(["hard.osu".to_owned()]), ..Choices::default() }
}

#[test]
fn a_difficulty_that_only_osu_changed_stays_byte_for_byte() {
    let desk = Desk::new("newer-only-osu");
    desk.edit(&desk.osu("easy.osu"), PLAIN, OSU_CLAP);
    let easy = text(&desk.osu("easy.osu"));
    for _ in 0..2 {
        let plan = desk.export();
        assert_eq!(states(&plan), [("Easy", State::Changed, true), ("Hard", State::Same, true)]);
        assert_eq!((plan.difficulties[0].kept, plan.difficulties[0].changes), (1, false));
        assert_eq!(text(&desk.osu("easy.osu")), easy);
    }
}

#[test]
fn both_sides_keep_their_changes_over_several_exports() {
    let desk = Desk::new("newer-both");
    desk.edit(&desk.osu("hard.osu"), PLAIN, OSU_CLAP);
    desk.edit(&desk.project("hard.osu"), CLAP, NO_CLAP);
    let plan = desk.export();
    assert_eq!((hard(&plan).kept, hard(&plan).changes, hard(&plan).unsure), (1, true, false));
    assert_eq!(desk.claps("hard.osu"), [false, true]);
    assert_eq!(desk.export().changed_difficulties(), 0);
    // What osu! has is what dawsu! wrote now, and the clap is still the mapper's.
    desk.edit(&desk.project("hard.osu"), NO_CLAP, CLAP);
    assert_eq!(hard(&desk.export()).kept, 1);
    assert_eq!(desk.claps("hard.osu"), [true, true]);
    // Another change in osu! joins it.
    desk.edit(&desk.osu("hard.osu"), "192,1000,1,8,", "192,1000,1,0,");
    // The file is now byte for byte what an earlier Export wrote. The clap was still taken away.
    assert_eq!(hard(&desk.export()).kept, 2);
    assert_eq!(desk.claps("hard.osu"), [false, true]);
}

#[test]
fn after_the_map_moved_the_hits_of_the_project_never_count_as_changed_in_osu() {
    let mut desk = Desk::new("newer-moved");
    desk.edit(&desk.project("hard.osu"), PLAIN, OSU_CLAP);
    desk.export();
    std::fs::rename(desk.scratch.path("osu"), desk.scratch.path("moved")).unwrap();
    desk.target = "moved";
    desk.edit(&desk.project("hard.osu"), OSU_CLAP, PLAIN);
    // osu! still has what dawsu! wrote.
    let plan = desk.plan(&Choices::default());
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure, hard(&plan).kept, hard(&plan).changes), (true, false, 0, true));
    // With a change there, the last version of the other folder is not one of this folder.
    desk.edit(&desk.osu("hard.osu"), CLAP, NO_CLAP);
    let plan = desk.plan(&Choices::default());
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure, hard(&plan).kept), (false, true, 0));
}

#[test]
fn a_choice_for_the_project_says_nothing_when_osu_has_the_same_already() {
    let desk = Desk::new("newer-same");
    desk.edit(&desk.osu("hard.osu"), PLAIN, OSU_CLAP);
    desk.edit(&desk.project("hard.osu"), PLAIN, OSU_CLAP);
    let ours = format!("{}100,100,2000,1,0,0:0:0:0:\n", text(&desk.osu("hard.osu")));
    std::fs::write(desk.osu("hard.osu"), ours).unwrap();
    let plan = desk.plan(&replace());
    assert_eq!((hard(&plan).state, hard(&plan).changes, hard(&plan).replaced), (State::Changed, false, false));
}

#[test]
fn a_clap_deleted_in_osu_stays_away() {
    let desk = Desk::new("newer-deleted");
    desk.edit(&desk.osu("hard.osu"), CLAP, NO_CLAP);
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    for _ in 0..2 {
        assert_eq!(hard(&desk.export()).kept, 1);
        assert_eq!(desk.claps("hard.osu"), [false, true]);
    }
}

#[test]
fn the_project_can_have_the_say_for_one_difficulty() {
    let desk = Desk::new("newer-replace");
    desk.edit(&desk.osu("hard.osu"), CLAP, NO_CLAP);
    desk.edit(&desk.project("hard.osu"), CLAP, "256,192,1000,1,8,2:2:2:40:\n");
    let theirs = text(&desk.osu("hard.osu"));
    assert_eq!(hard(&desk.plan(&Choices::default())).kept, 1);

    let plan = desk.plan(&replace());
    assert_eq!((hard(&plan).kept, hard(&plan).replaced, hard(&plan).chosen, hard(&plan).changes), (0, true, true, true));
    desk.write(&plan, RUN).unwrap();
    assert_eq!(desk.claps("hard.osu"), [true, false]);
    assert!(tree(&desk.scratch.path("data/backups")).values().any(|file| *file == theirs.as_bytes()), "a backup");
    assert_eq!(hard(&desk.export()).kept, 0, "the project has it from now on");

    // The choice was for that Export: what changes in osu! afterwards stays.
    desk.edit(&desk.osu("hard.osu"), "192,1000,1,8,", "192,1000,1,0,");
    assert_eq!(hard(&desk.export()).kept, 1);
    assert_eq!(desk.claps("hard.osu"), [false, false]);
}

#[test]
fn a_new_circle_keeps_its_clap_without_a_word() {
    let desk = Desk::new("newer-circle");
    let theirs = text(&desk.osu("hard.osu")) + "100,100,2000,1,8,0:0:0:0:\n";
    std::fs::write(desk.osu("hard.osu"), &theirs).unwrap();
    for _ in 0..2 {
        let plan = desk.export();
        assert_eq!((hard(&plan).state, hard(&plan).chosen, hard(&plan).kept), (State::Changed, true, 0));
        assert_eq!(text(&desk.osu("hard.osu")), theirs);
    }
}

#[test]
fn without_a_remembered_version_the_mapper_decides() {
    let desk = Desk::new("newer-unsure");
    desk.forget_versions();
    desk.edit(&desk.osu("hard.osu"), PLAIN, OSU_CLAP);
    desk.edit(&desk.project("hard.osu"), CLAP, NO_CLAP);
    let theirs = text(&desk.osu("hard.osu"));
    let plan = desk.export();
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure), (false, true));
    assert_eq!(text(&desk.osu("hard.osu")), theirs);

    let off = Choices { difficulties: BTreeMap::from([("hard.osu".to_owned(), false)]), ..Choices::default() };
    assert!(hard(&desk.plan(&off)).unsure, "switched off again, it still says why");
    let plan = desk.plan(&on("hard.osu"));
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure), (true, true));
    desk.write(&plan, RUN).unwrap();
    assert_eq!(desk.claps("hard.osu"), [false, false]);
    // From now on dawsu! knows.
    desk.edit(&desk.osu("hard.osu"), "192,1500,1,0,", "192,1500,1,8,");
    let plan = desk.export();
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure, hard(&plan).kept), (true, false, 1));
}

#[test]
fn an_untouched_project_is_a_version_itself() {
    let desk = Desk::new("newer-own-file");
    desk.forget_versions();
    desk.edit(&desk.osu("hard.osu"), PLAIN, OSU_CLAP);
    let plan = desk.export();
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure, hard(&plan).kept), (true, false, 1));
    assert_eq!(desk.claps("hard.osu"), [true, true]);
}

#[test]
fn a_difficulty_without_hitsounds_in_osu_gets_those_of_the_project() {
    let desk = Desk::new("newer-plain");
    desk.forget_versions();
    std::fs::write(desk.osu("hard.osu"), format!("{HEAD}256,192,1000,1,0,0:0:0:0:\n{PLAIN}100,100,2000,1,0,0:0:0:0:\n")).unwrap();
    desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,8,2:2:2:0:\n");
    let plan = desk.export();
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure), (true, false));
    assert_eq!(desk.claps("hard.osu"), [true, true, false]);
}

#[test]
fn the_last_export_of_an_older_dawsu_is_known_and_a_damaged_version_is_not() {
    let desk = Desk::new("newer-older-dawsu");
    // Only the hitsounds went there, and one of them is the mapper's.
    desk.edit(&desk.osu("hard.osu"), PLAIN, OSU_CLAP);
    desk.edit(&desk.project("hard.osu"), CLAP, NO_CLAP);
    desk.export();
    desk.edit(&desk.project("hard.osu"), NO_CLAP, CLAP);
    let theirs = text(&desk.osu("hard.osu"));
    let version = desk.versions().join(format!("{}.last", sha256_hex(theirs.as_bytes())));
    std::fs::write(&version, b"damaged").unwrap();
    let plan = desk.export();
    assert_eq!((hard(&plan).chosen, hard(&plan).unsure), (false, true), "it can have hits of the mapper");
    assert_eq!(text(&desk.osu("hard.osu")), theirs);

    desk.forget_versions();
    let plan = desk.export();
    assert_eq!((hard(&plan).state, hard(&plan).chosen, hard(&plan).unsure), (State::Changed, true, false));
    assert_eq!(desk.claps("hard.osu"), [true, false]);
}

#[test]
fn a_new_version_of_a_guest_with_other_objects_stays_until_the_mapper_says_so() {
    let desk = Desk::new("newer-guest");
    let theirs = format!("{HEAD}10,20,1003,1,0,0:0:0:0:\n30,40,1503,1,8,0:0:0:0:\n50,60,1803,1,8,0:0:0:0:\n");
    std::fs::write(desk.osu("hard.osu"), &theirs).unwrap();
    let plan = desk.export();
    assert_eq!((hard(&plan).state, hard(&plan).chosen, hard(&plan).unsure), (State::Changed, false, true));
    assert_eq!(text(&desk.osu("hard.osu")), theirs);
    assert!(hard(&desk.plan(&on("hard.osu"))).changes);
}

/// The project folder does not have the file, but the hit in osu! still plays it.
#[test]
fn a_sample_number_that_only_osu_has_survives() {
    for (number, sounds) in [("0:3:5:0:", ["soft-hitnormal5.wav", "drum-hitclap5.wav"]), ("2:2:1:0:", ["soft-hitnormal.wav", "soft-hitclap.wav"])] {
        let desk = Desk::new("newer-number");
        for sound in sounds {
            std::fs::write(desk.osu(sound), wave(900)).unwrap();
        }
        // The project makes the same hit quieter, so it is written anew.
        desk.edit(&desk.osu("hard.osu"), PLAIN, &format!("256,192,1500,1,8,{number}\n"));
        desk.edit(&desk.project("hard.osu"), PLAIN, "256,192,1500,1,0,0:0:0:50:\n");
        for _ in 0..2 {
            let plan = desk.export();
            assert_eq!((hard(&plan).kept, &hard(&plan).problem), (1, &None), "{number}");
            let file = OsuFile::read(std::fs::read(desk.osu("hard.osu")).unwrap()).file;
            let there = crate::pending::listing(&desk.folder(), &Default::default()).unwrap();
            let plays = played(&file, &there);
            assert!(sounds.iter().all(|sound| plays.contains(*sound)), "{number} plays {plays:?} in {}", text(&desk.osu("hard.osu")));
        }
    }
}

#[test]
fn a_difficulty_that_sat_out_in_the_new_folder_is_still_not_judged() {
    let mut desk = Desk::new("newer-moved-again");
    desk.edit(&desk.project("hard.osu"), PLAIN, OSU_CLAP);
    desk.export();
    std::fs::rename(desk.scratch.path("osu"), desk.scratch.path("moved")).unwrap();
    desk.target = "moved";
    desk.edit(&desk.project("hard.osu"), OSU_CLAP, PLAIN);
    desk.edit(&desk.osu("hard.osu"), CLAP, NO_CLAP);
    for _ in 0..2 {
        let plan = desk.export();
        assert_eq!((hard(&plan).chosen, hard(&plan).unsure, hard(&plan).kept), (false, true, 0));
    }
}

#[test]
fn a_clap_taken_back_to_the_first_version_stays_away() {
    let desk = Desk::new("newer-taken-back");
    let start = text(&desk.osu("hard.osu"));
    desk.edit(&desk.project("hard.osu"), PLAIN, OSU_CLAP);
    desk.export();
    std::fs::write(desk.osu("hard.osu"), &start).unwrap();
    let plan = desk.export();
    assert_eq!((hard(&plan).state, hard(&plan).kept), (State::Changed, 1));
    assert_eq!(text(&desk.osu("hard.osu")), start);
}

#[test]
fn an_object_that_is_new_in_osu_keeps_its_clap_where_a_hit_lands() {
    let desk = Desk::new("newer-slider");
    desk.edit(&desk.osu("hard.osu"), PLAIN, "100,100,1500,2,0,L|240:100,1,140,8|0,0:0|0:0,0:0:0:0:\n");
    let theirs = text(&desk.osu("hard.osu"));
    for _ in 0..2 {
        assert_eq!(hard(&desk.export()).kept, 1);
        assert_eq!(text(&desk.osu("hard.osu")), theirs);
    }
    desk.write(&desk.plan(&replace()), RUN).unwrap();
    assert_eq!(hard(&desk.plan(&Choices::default())).kept, 0, "the button counts for it, too");
    assert!(text(&desk.osu("hard.osu")).contains(",140,0|0,"), "{}", text(&desk.osu("hard.osu")));
}

#[test]
fn an_object_that_is_new_in_osu_keeps_a_number_set_and_volume_of_its_own() {
    for own in ["0:0:5:0:", "3:0:0:0:", "0:0:0:35:"] {
        let desk = Desk::new("newer-circle-number");
        for path in [desk.project("hard.osu"), desk.osu("hard.osu")] {
            desk.edit(&path, PLAIN, "100,100,1500,2,0,L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:\n");
        }
        desk.export();
        // A circle elsewhere instead of the slider.
        desk.edit(&desk.osu("hard.osu"), "100,100,1500,2,0,L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:\n", &format!("300,300,1500,1,0,{own}\n"));
        let theirs = text(&desk.osu("hard.osu"));
        assert_eq!(hard(&desk.export()).kept, 1, "{own}");
        assert_eq!(text(&desk.osu("hard.osu")), theirs);
    }
}

#[test]
fn an_object_that_is_new_in_osu_without_a_sound_gets_the_projects() {
    let desk = Desk::new("newer-slider-plain");
    desk.edit(&desk.osu("hard.osu"), CLAP, "100,100,1000,2,0,L|170:100,1,70,0|0,0:0|0:0,0:0:0:0:\n");
    assert_eq!(hard(&desk.export()).kept, 0);
    assert!(text(&desk.osu("hard.osu")).contains(",70,8|0,"), "{}", text(&desk.osu("hard.osu")));
}

/// The [Hard] has `objects` in the last Export, and `theirs` in osu! since.
fn remapped(name: &str, objects: &str, theirs: &str) -> Desk {
    let desk = Desk::new(name);
    for path in [desk.project("hard.osu"), desk.osu("hard.osu")] {
        std::fs::write(path, format!("{HEAD}{objects}")).unwrap();
    }
    desk.export();
    desk.edit(&desk.osu("hard.osu"), objects, theirs);
    desk
}

#[test]
fn an_object_that_is_new_in_osu_plays_only_its_clap_over_a_whistle() {
    let slider = "100,100,1500,2,0,L|240:100,1,140,8|0,0:0|0:0,0:0:0:0:\n";
    let desk = remapped("newer-slider-whistle", "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,2,0:0:0:0:\n", &format!("256,192,1000,1,0,0:0:0:0:\n{slider}"));
    let theirs = text(&desk.osu("hard.osu"));
    for _ in 0..2 {
        assert_eq!(hard(&desk.export()).kept, 1);
        assert_eq!(text(&desk.osu("hard.osu")), theirs);
    }
}

/// Its end is a new hit there, and the mapper changed no sound.
#[test]
fn a_slider_or_spinner_drawn_over_the_next_object_gets_its_clap() {
    let long = "256,192,1000,2,0,L|396:192,1,140,0|0,0:0|0:0,0:0:0:0:\n";
    for (name, objects, theirs, now) in [
        ("longer", "256,192,1000,2,0,L|326:192,1,70,0|0,0:0|0:0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n", long, ",140,0|8,"),
        ("repeat", "256,192,1000,2,0,L|326:192,2,70,0|0|8,0:0|0:0|0:0,0:0:0:0:\n", long, ",140,0|8,"),
        ("spinner", "256,192,1000,12,0,1250,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n", "256,192,1000,12,0,1500,0:0:0:0:\n", ",1000,12,8,1500,"),
    ] {
        let desk = remapped(&format!("newer-{name}"), objects, theirs);
        let plan = desk.export();
        assert_eq!((hard(&plan).kept, hard(&plan).no_object), (0, 1), "{name}: only the old end has no object");
        assert!(text(&desk.osu("hard.osu")).contains(now), "{name}: {}", text(&desk.osu("hard.osu")));
        assert_eq!(desk.export().changed_difficulties(), 0, "{name}");
    }
}

#[test]
fn a_slider_drawn_over_the_next_circle_keeps_the_clap_on_its_end() {
    let objects = "256,192,1000,2,0,L|326:192,1,70,0|8,0:0|0:0,0:0:0:0:\n256,192,1500,1,2,0:0:0:0:\n";
    let desk = remapped("newer-longer-clap", objects, "256,192,1000,2,0,L|396:192,1,140,0|8,0:0|0:0,0:0:0:0:\n");
    let theirs = text(&desk.osu("hard.osu"));
    for _ in 0..2 {
        assert_eq!(hard(&desk.export()).kept, 1);
        assert_eq!(text(&desk.osu("hard.osu")), theirs);
    }
}

#[test]
fn a_slider_that_starts_later_and_ends_at_the_same_time_has_the_same_end() {
    let end = |set: &str| format!("256,192,1000,2,0,L|396:192,1,140,0|8,0:0|{set},0:0:0:0:\n");
    let desk = remapped("newer-later-start", &end("3:0"), "256,192,1250,2,0,L|326:192,1,70,0|8,0:0|3:0,0:0:0:0:\n");
    desk.edit(&desk.project("hard.osu"), &end("3:0"), &end("1:0"));
    assert_eq!(hard(&desk.export()).kept, 0);
    assert!(text(&desk.osu("hard.osu")).contains(",70,0|8,0:0|1:0,"), "{}", text(&desk.osu("hard.osu")));
}

#[test]
fn an_object_that_is_new_in_osu_follows_a_new_volume_of_the_project() {
    let slider = "100,100,1500,2,0,L|240:100,1,140,8|0,0:0|0:0,0:0:0:0:\n";
    let desk = remapped("newer-slider-volume", "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,2,0:0:0:0:\n", &format!("256,192,1000,1,0,0:0:0:0:\n{slider}"));
    desk.edit(&desk.project("hard.osu"), "192,1500,1,2,0:0:0:0:", "192,1500,1,2,0:0:0:40:");
    assert_eq!(hard(&desk.export()).kept, 1);
    let file = OsuFile::read(std::fs::read(desk.osu("hard.osu")).unwrap()).file;
    let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, &[], RUN, &mut |_, _| {}) else { panic!("{file:?}") };
    let start = hits.moments().iter().find(|moment| moment.time().ms() == 1500.0).unwrap();
    assert_eq!((start.volume(), start.hits().count()), (40, 2), "a hitnormal and the clap");
}

/// Two circles at one time, in the project and in osu!.
fn stack(name: &str) -> (Desk, &'static str) {
    let (desk, second) = (Desk::new(name), "300,192,1000,1,2,2:2:2:0:\n");
    for path in [desk.project("hard.osu"), desk.osu("hard.osu")] {
        desk.edit(&path, CLAP, &format!("{CLAP}{second}"));
        // dawsu! can mix them into a new sound.
        for (n, sound) in ["soft-hitnormal2.wav", "soft-hitwhistle2.wav"].into_iter().enumerate() {
            std::fs::write(path.with_file_name(sound), wave(400 + n as i16)).unwrap();
        }
    }
    desk.export();
    (desk, second)
}

#[test]
fn one_of_two_circles_at_one_time_stays_deleted() {
    let (desk, second) = stack("newer-stack");
    desk.edit(&desk.osu("hard.osu"), second, "");
    let theirs = text(&desk.osu("hard.osu"));
    for _ in 0..3 {
        let plan = desk.export();
        assert_eq!((hard(&plan).changes, &hard(&plan).problem, hard(&plan).kept), (false, &None, 1));
        assert_eq!(text(&desk.osu("hard.osu")), theirs);
    }
}

#[test]
fn a_circle_added_at_the_time_of_another_keeps_both_sounds() {
    for new_first in [true, false] {
        let desk = Desk::new("newer-stack-added");
        let new = "300,192,1000,1,4,2:2:2:0:\n";
        desk.edit(&desk.osu("hard.osu"), CLAP, &if new_first { format!("{new}{CLAP}") } else { format!("{CLAP}{new}") });
        let theirs = text(&desk.osu("hard.osu"));
        for _ in 0..2 {
            let plan = desk.export();
            assert_eq!((hard(&plan).changes, &hard(&plan).problem), (false, &None), "{new_first}");
            assert_eq!(text(&desk.osu("hard.osu")), theirs);
        }
    }
}

/// A pattern that moves by a beat brings its sounds along, over the hits that the project has there.
#[test]
fn a_pattern_that_moved_in_osu_keeps_its_sounds() {
    let desk = Desk::new("newer-pattern");
    let circle = |n: usize, ms: usize| format!("{},50,{ms},1,{},0:0:0:0:\n", 10 + 40 * n, if n % 2 == 1 { 8 } else { 0 });
    let map = |time: &dyn Fn(usize) -> Option<usize>| HEAD.to_owned() + &(0..12).filter_map(|n| Some(circle(n, time(n)?))).collect::<String>();
    let start = map(&|n| Some(1000 + 500 * n));
    for path in [desk.project("hard.osu"), desk.osu("hard.osu")] {
        std::fs::write(path, &start).unwrap();
    }
    desk.export();
    let theirs = map(&|n| (n != 8).then_some(1000 + 500 * n + if (4..8).contains(&n) { 500 } else { 0 }));
    std::fs::write(desk.osu("hard.osu"), &theirs).unwrap();
    let plan = desk.export();
    assert_eq!((hard(&plan).unsure, hard(&plan).kept), (false, 4));
    assert_eq!(text(&desk.osu("hard.osu")), theirs);
}

#[test]
fn a_new_offset_in_osu_is_no_change_of_a_sound() {
    for offset in [3, 12] {
        let desk = Desk::new("newer-offset");
        for (from, to) in [("192,1000,", 1000 + offset), ("192,1500,", 1500 + offset)] {
            desk.edit(&desk.osu("hard.osu"), from, &format!("192,{to},"));
        }
        desk.edit(&desk.project("hard.osu"), PLAIN, OSU_CLAP);
        let plan = desk.export();
        assert_eq!((hard(&plan).kept, hard(&plan).no_object), if offset == 3 { (0, 0) } else { (0, 2) });
        assert_eq!(desk.claps("hard.osu"), [true, offset == 3]);
    }
}

#[test]
fn a_timed_sample_deleted_or_changed_in_osu_does_not_come_back() {
    for theirs in ["", "Sample,1250,0,\"tick.wav\",40\n", "Sample,1300,0,\"tick.wav\",70\n"] {
        let desk = Desk::new("newer-timed");
        desk.edit(&desk.osu("hard.osu"), TICK, theirs);
        // Another one of the project arrives.
        desk.edit(&desk.project("hard.osu"), TICK, &format!("{TICK}Sample,1400,0,\"tick.wav\",60\n"));
        for _ in 0..2 {
            let plan = desk.export();
            assert_eq!((hard(&plan).timed_in_osu, hard(&plan).timed_deleted), (usize::from(!theirs.is_empty()), 1));
            let hard = text(&desk.osu("hard.osu"));
            let mut events: Vec<&str> = hard.lines().filter(|line| line.starts_with("Sample,")).collect();
            events.sort_unstable();
            let mut expected = vec![theirs.trim_end(), "Sample,1400,0,\"tick.wav\",60"];
            expected.retain(|line| !line.is_empty());
            assert_eq!(events, expected);
        }
    }
}

#[test]
fn the_project_can_have_the_say_for_a_timed_sample() {
    let desk = Desk::new("newer-timed-replace");
    desk.edit(&desk.osu("hard.osu"), TICK, "");
    let plan = desk.plan(&replace());
    assert_eq!((hard(&plan).replaced, hard(&plan).timed_deleted, hard(&plan).changes), (true, 0, true));
    desk.write(&plan, RUN).unwrap();
    assert!(text(&desk.osu("hard.osu")).contains(TICK));
    assert_eq!((hard(&desk.export()).changes, hard(&desk.export()).timed_deleted), (false, 0));
}

#[test]
fn a_difficulty_that_dawsu_cannot_judge_gets_every_timed_sample() {
    let desk = Desk::new("newer-timed-unsure");
    desk.forget_versions();
    desk.edit(&desk.osu("hard.osu"), TICK, "");
    desk.edit(&desk.osu("hard.osu"), PLAIN, OSU_CLAP);
    desk.edit(&desk.project("hard.osu"), CLAP, NO_CLAP);
    let plan = desk.plan(&on("hard.osu"));
    assert_eq!((hard(&plan).unsure, hard(&plan).timed_deleted), (true, 0));
    desk.write(&plan, RUN).unwrap();
    assert!(text(&desk.osu("hard.osu")).contains(TICK));
}

#[test]
fn after_the_map_moved_a_changed_timed_sample_plays_once() {
    let mut desk = Desk::new("newer-timed-moved");
    desk.edit(&desk.project("hard.osu"), PLAIN, OSU_CLAP);
    desk.export();
    std::fs::rename(desk.scratch.path("osu"), desk.scratch.path("moved")).unwrap();
    desk.target = "moved";
    let later = "Sample,1300,0,\"tick.wav\",70\n";
    desk.edit(&desk.project("hard.osu"), TICK, later);
    assert_eq!(hard(&desk.export()).timed_in_osu, 0);
    let there = text(&desk.osu("hard.osu"));
    assert!(there.contains(later) && !there.contains(TICK), "{there}");
}
