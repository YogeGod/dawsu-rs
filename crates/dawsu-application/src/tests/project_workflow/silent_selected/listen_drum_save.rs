use super::super::listen_saved::*;
use super::super::sample_remix::{CLACK, SNARE, tone};
use super::*;

/// At 0.200 s, is the low normal heard under the selected snare as it is under the hat at 0.700 s?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn selected_snare() {
    let mut desk = Desk::new("listen-selected-snare", &["Snare"]);
    fs::write(desk.map.with_file_name("drum-hitclap5.wav"), tone(SNARE)).unwrap();
    fs::write(desk.map.with_file_name("drum-hitwhistle5.wav"), tone(CLACK)).unwrap();
    desk.reopen();
    desk.draw_both();
    desk.save();
    let new = saved(&desk.map, [1000, 4000]);
    let mut reference = passage();
    signal(&mut reference, 200, SNARE, 0.8);
    signal(&mut reference, 700, CLACK, 0.8);
    signal(&mut reference, 700, NORMAL, 0.64);
    let mut broken = reference.clone();
    signal(&mut broken, 200, NORMAL, 0.16);
    write("selected", &reference, &new, &broken);
}
