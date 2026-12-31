use crate::local_notes::*;
use dawsu_test_support::Scratch;
use std::fs;
#[test]
fn invalid_or_newer_records_are_never_overwritten() {
    let s = Scratch::new("private-notes");
    let path = s.path("notes.json");
    for bytes in ["{", "{\"version\":2,\"copies\":[]}"] {
        fs::write(&path, bytes).unwrap();
        assert!(Book::load(&path).is_err());
        assert!(Book::default().save(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
    }
}
#[test]
fn stale_writer_cannot_replace_newer_notes() {
    let s = Scratch::new("notes-race");
    let path = s.path("notes.json");
    let mut b = Book::load(&path).unwrap();
    b.save(&path).unwrap();
    let mut stale = Book::load(&path).unwrap();
    fs::write(&path, "changed").unwrap();
    assert!(stale.save(&path).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "changed");
}

#[test]
fn same_path_replacement_reopens_only_fixed_audio_and_keeps_tied_choices_explicit() {
    let scratch = Scratch::new("notes-changed");
    let map = "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:clap.wav\r\n200,192,1250,1,0,0:0:0:0:kick.wav\r\n";
    fs::write(scratch.path("Tie.osu"), map).unwrap();
    fs::write(scratch.path("audio.mp3"), b"song").unwrap();
    fs::write(scratch.path("clap.wav"), b"clap").unwrap();
    fs::write(scratch.path("kick.wav"), b"kick").unwrap();
    let (mut app, _) = super::open_text(&scratch, "Hard.osu", map);
    let mut book = Book::default();
    let notes = book.notes(app.notes_copy().unwrap());
    notes.add("00:01:000 clap\n00:01:250 kick\n00:01:000 reply").unwrap();
    let review = app.note_scan(notes).unwrap().run(&|| false).unwrap();
    assert_eq!(review.total, 2);
    assert_eq!(review.scores.iter().map(|s| s.matched.len()).collect::<Vec<_>>(), [2, 2]);
    assert!(notes.comments.iter().all(|c| c.rows[0].target.is_none()));
    for (g, ms, decision) in [(0, 1000, Decision::Fixed), (1, 1250, Decision::Fixed), (2, 1000, Decision::Intentional)] {
        let row = &mut notes.comments[g].rows[0];
        let hit = review.choices.iter().find(|c| c.hit.anchor.ms == ms && c.hit.audio.is_some()).unwrap();
        row.target = Some(hit.hit.clone());
        row.decision = decision;
    }
    assert!(!review.reopen(notes));
    fs::write(scratch.path("clap.wav"), b"swap").unwrap();
    let fresh = app.note_scan(notes).unwrap().run(&|| false).unwrap();
    assert!(fresh.reopen(notes));
    assert!(notes.comments[0].rows[0].decision == Decision::Open);
    assert!(notes.comments[1].rows[0].decision == Decision::Fixed);
    assert!(notes.comments[2].rows[0].decision == Decision::Intentional);
    app.jump_note(&fresh, notes.comments[1].rows[0].target.as_ref().unwrap()).unwrap();
    assert_eq!(app.note_selection().unwrap().2, 1250);
}
#[test]
fn failed_write_can_be_retried_and_notes_relinked_without_merging() {
    let s = Scratch::new("notes-retry");
    let dir = s.path("local-notes");
    let path = dir.join("notes.json");
    fs::write(&dir, b"occupied").unwrap();
    let first = CopyKey { path: s.path("first"), project: None };
    let second = CopyKey { path: s.path("second"), project: None };
    let mut book = Book::default();
    book.notes(first.clone()).add("private").unwrap();
    assert!(book.save(&path).is_err());
    fs::rename(&dir, s.path("preserved")).unwrap();
    book.save(&path).unwrap();
    let mut book = Book::load(&path).unwrap();
    book.relink(&first, second.clone()).unwrap();
    assert_eq!(book.notes(second.clone()).comments[0].text, "private");
    book.notes(first.clone()).add("other").unwrap();
    assert!(book.relink(&second, first).is_err());
    assert!(book.notes(second).add(&"a".repeat(MAX_PASTE + 1)).is_err());
}

#[test]
fn same_time_slider_node_and_circle_never_substitute_for_one_another() {
    let scratch = Scratch::new("notes-node");
    let map = "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n100,100,1000,2,0,L|240:100,2,140,0|0|0,0:0|0:0|0:0,0:0:0:0:\r\n200,192,1500,1,0,0:0:0:0:\r\n";
    fs::write(scratch.path("audio.mp3"), b"song").unwrap();
    fs::write(scratch.path("normal-hitnormal.wav"), b"hit").unwrap();
    let (mut app, _) = super::open_text(&scratch, "Hard.osu", map);
    let mut book = Book::default();
    let notes = book.notes(app.notes_copy().unwrap());
    notes.add("00:01:500 (1) - On the repeat\n00:01:500 (2) - On the circle").unwrap();
    let mut review = app.note_scan(notes).unwrap().run(&|| false).unwrap();
    assert_eq!(review.scores[0].matched.len(), 2);
    let target = review.choices.iter().find(|c| c.hit.anchor.node == Some(1)).unwrap().hit.clone();
    let index = review.resolve(&target).unwrap().moment;
    app.jump_note(&review, &target).unwrap();
    assert_eq!(app.note_selection().unwrap().0, index);
    review.choices.retain(|c| c.hit.anchor.node.is_none());
    assert!(review.resolve(&target).is_none());
    assert!(app.jump_note(&review, &target).is_err());
    assert_eq!(app.position_ms(), 1500.);
}
