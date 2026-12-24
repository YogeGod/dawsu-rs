//! Hitsounds that changed in osu! since the last Export stay there (owner, 2026-12-23).

use super::*;
use crate::played::played;
use std::collections::BTreeSet;

const NO_CLAP: &str = "256,192,1000,1,0,2:2:2:0:\n";
const OSU_CLAP: &str = "256,192,1500,1,8,0:0:0:0:\n";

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
