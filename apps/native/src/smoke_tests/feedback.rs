use super::{
    DEFAULT_WITH_OVERVIEW, build_harness_with_size, open_copied_map,
    project_file::{WAIT, click, says},
    step_until,
};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};
use std::fs;

fn open(s: &Scratch) -> Harness<'static, crate::Native> {
    let dir = s.path("Song");
    fs::create_dir_all(&dir).unwrap();
    super::media_browser::write_wav(&dir.join("song.wav"), 8000, 1, 16, 8000 * 225);
    // Vary the amplitude of the synthetic test signal, so a stale or flat overview is visible.
    let mut wav = fs::read(dir.join("song.wav")).unwrap();
    for (i, sample) in wav[44..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let level = 0.15 + 0.65 * ((i as f32 / 77000.).sin().abs()) * ((i as f32 / 7100.).cos().abs());
        let value = i16::from_le_bytes([sample[0], sample[1]]) as f32;
        sample.copy_from_slice(&((value * level) as i16).to_le_bytes());
    }
    fs::write(dir.join("song.wav"), wav).unwrap();
    for file in ["china.wav", "clap.wav"] {
        super::media_browser::write_wav(&dir.join(file), 44100, 1, 16, 44100);
    }
    let map = "osu file format v14\r\n[General]\r\nAudioFilename: song.wav\r\nMode: 0\r\n[Metadata]\r\nTitle:Afterglow\r\nArtist:Example\r\nCreator:Mapper\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\n[TimingPoints]\r\n0,500,4,2,0,80,1,0\r\n[HitObjects]\r\n100,100,92000,1,0,0:0:0:0:china.wav\r\n200,100,93000,1,0,0:0:0:0:clap.wav\r\n300,100,94000,1,0,0:0:0:0:clap.wav\r\n";
    fs::write(dir.join("Hard.osu"), map).unwrap();
    fs::write(dir.join("Insane.osu"), map.replace("Hard", "Insane").replace(",93000,1,", ",93500,1,").replace(",94000,1,", ",94500,1,")).unwrap();
    let mut h = build_harness_with_size(s, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut h, dir.join("Hard.osu"));
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(4);
    click(&mut h, "Notes");
    ready(&mut h);
    h
}
fn ready(h: &mut Harness<'_, crate::Native>) {
    step_until(h, WAIT, |n| n.feedback.ready());
    h.run_steps(3);
}

#[test]
fn closing_after_add_keeps_notes_until_a_failed_write_is_retried() {
    let s = Scratch::new("notes-close");
    let mut h = open(&s);
    let path = h.state().app.local_notes_path();
    let dir = path.parent().unwrap();
    fs::write(dir, b"blocked").unwrap();
    let id = crate::feedback::input_id("private-conversation", &h.state().app.notes_copy().unwrap());
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.step();
    h.input_mut().events.push(egui::Event::Paste("01:32:000 check the china".into()));
    h.run_steps(2);
    h.get_by_label("Add comments").click();
    step_until(&mut h, WAIT, |n| n.feedback.unsaved());
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    step_until(&mut h, WAIT, |n| n.feedback.write_failed() || n.closing.allowed);
    assert!(!h.state().closing.allowed);
    h.run_steps(3);
    fs::rename(dir, s.path("obstruction")).unwrap();
    h.get_by_label("Retry").click();
    step_until(&mut h, WAIT, |n| n.closing.allowed);
    let b = dawsu_application::local_notes::Book::load(&path).unwrap();
    assert_eq!(b.copies[0].comments[0].text, "01:32:000 check the china");
}
#[test]
fn mapper_15_paste_and_review() {
    let s = Scratch::new("mapper-15");
    let mut h = open(&s);
    let text =
        "Mira: 01:32:000 (1) - Keep the china?\n  It follows the ride.\nLee: 01:33:000 (2) - Check the quiet tail\nLee: 01:34:000 (3) - Soften this clap";
    let id = crate::feedback::input_id("private-conversation", &h.state().app.notes_copy().unwrap());
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.step();
    h.input_mut().events.push(egui::Event::Paste(text.into()));
    h.run_steps(3);
    click(&mut h, "Add comments");
    ready(&mut h);
    assert!(says(&h, "3/3") && says(&h, "1/3"));
    assert!(says(&h, "Mira: Keep the china?") && says(&h, "It follows the ride."));
    h.get_by_label("Original conversation").click();
    h.run_steps(4);
    assert!(says(&h, "Mira: 01:32:000 (1) - Keep the china?"));
    h.get_by_label("Original conversation").click();
    h.run_steps(4);
    click(&mut h, "Link china.wav");
    ready(&mut h);
    click(&mut h, "Intentional");
    ready(&mut h);
    assert!(says(&h, "Kept on purpose"));
    h.get_by_label_contains("Comment 3 ·").click();
    h.run_steps(3);
    click(&mut h, "Link clap.wav");
    ready(&mut h);
    click(&mut h, "Fixed");
    ready(&mut h);
    h.get_by_label_contains("Comment 2 ·").click();
    h.run_steps(3);
    click(&mut h, "Link clap.wav");
    ready(&mut h);
    assert!(says(&h, "Jump to hit") && says(&h, "01:34.000 · Fixed"));
    h.input_mut().events.push(egui::Event::PointerGone);
    h.run_steps(3);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-15");
    click(&mut h, "Jump to hit");
    step_until(&mut h, WAIT, |n| n.app.note_selection().is_some_and(|(_, lane, ms)| lane.contains("clap.wav") && ms == 93000));
}
#[test]
fn mapper_37_reminder_from_start() {
    let s = Scratch::new("mapper-37");
    let mut h = open(&s);
    step_until(&mut h, WAIT, |n| !n.app.active_waveform().is_empty());
    let lanes = h.state().app.document().unwrap().composer.lanes.len();
    h.state_mut().app.select_box(91999., 92001., &(0..lanes).collect::<Vec<_>>(), false, None);
    ready(&mut h);
    let id = crate::feedback::input_id("private-note", &h.state().app.notes_copy().unwrap());
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.step();
    super::replace_focused_text(&mut h, "Listen to the china under the ride.");
    h.run_steps(2);
    click(&mut h, "Pin reminder");
    ready(&mut h);
    assert!(says(&h, "Listen to the china"));
    h.state_mut().app.request_open(s.path("Song/Insane.osu"));
    step_until(&mut h, WAIT, |n| !n.app.is_busy() && n.app.document().is_some_and(|d| d.path.ends_with("Insane.osu")));
    h.state_mut().app.seek(220000.);
    drop(h);
    let mut h = build_harness_with_size(&s, DEFAULT_WITH_OVERVIEW);
    ready(&mut h);
    assert!(says(&h, "Listen to the china"));
    assert!(says(&h, "Afterglow") && says(&h, "Pick up here"));
    assert!(h.get_by_label("Resume hit").rect().bottom() < h.get_by_label("Any stars").rect().top(), "Start must paint below the reminder");
    let songs = s.path("Songs");
    let source = fs::read_to_string(s.path("Song/Hard.osu")).unwrap();
    for (title, artist) in [("Daybreak", "Sea Glass"), ("Soft Focus", "Mallow"), ("Last Train", "North Loop"), ("Blue Hour", "Sora")] {
        let dir = songs.join(title);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Hard.osu"), source.replace("Afterglow", title).replace("Example", artist)).unwrap();
        fs::copy(s.path("Song/song.wav"), dir.join("song.wav")).unwrap();
    }
    h.state_mut().app.update_preferences(|p| p.songs_folder = songs);
    let deadline = std::time::Instant::now() + WAIT;
    while !says(&h, "Song: Blue Hour") {
        assert!(std::time::Instant::now() < deadline, "Songs list did not populate");
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(4);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-37");
    click(&mut h, "Clear");
    click(&mut h, "Keep reminder");
    click(&mut h, "Edit reminder");
    super::replace_focused_text(&mut h, "Discard this change");
    click(&mut h, "Cancel");
    assert!(says(&h, "Listen to the china"));
    click(&mut h, "Edit reminder");
    super::replace_focused_text(&mut h, "Check the ride again");
    click(&mut h, "Save reminder");
    ready(&mut h);
    let saved = dawsu_application::local_notes::Book::load(&h.state().app.local_notes_path()).unwrap();
    assert_eq!(saved.copies[0].reminder.as_ref().unwrap().text, "Check the ride again");
    click(&mut h, "Resume hit");
    step_until(&mut h, WAIT, |n| n.app.document().is_some_and(|d| d.composer.selected.items().iter().any(|key| key.moment == 0)));
    assert!(h.state().app.document().unwrap().path.ends_with("Hard.osu"));
    assert_eq!(h.state().app.position_ms(), 92000.);
    assert!(h.state().app.note_selection().unwrap().1.contains("china.wav"));
    click(&mut h, "Notes");
    ready(&mut h);
    let id = crate::feedback::input_id("private-note", &h.state().app.notes_copy().unwrap());
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.step();
    super::replace_focused_text(&mut h, "Check once more");
    h.run_steps(2);
    h.get_by_label("Pin reminder").click();
    step_until(&mut h, WAIT, |n| n.feedback.unsaved());
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    step_until(&mut h, WAIT, |n| n.closing.allowed);
    let b = dawsu_application::local_notes::Book::load(&h.state().app.local_notes_path()).unwrap();
    assert_eq!(b.copies[0].reminder.as_ref().unwrap().text, "Check once more");
}
