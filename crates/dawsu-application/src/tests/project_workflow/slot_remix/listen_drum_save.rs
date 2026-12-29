use super::super::listen_saved::*;
use super::*;

/// At 0.700 s, is the old higher snare audible with or instead of the lower replacement?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn later_mix() {
    let kit = kit("listen-slot-remix", false);
    let mut app = kit.open();
    kit.new_snare(&mut app, NEW_SNARE);
    kit.save(&mut app);
    let new = saved(&kit.map, [FIRST, LATER]);
    let mut reference = passage();
    signal(&mut reference, 200, NEW_SNARE, 0.8);
    signal(&mut reference, 200, KICK, 0.4 * 0.8); // osu! turns the hitnormal down.
    signal(&mut reference, 700, NEW_SNARE, 0.6);
    signal(&mut reference, 700, CLACK, 0.45);
    let mut broken = reference.clone();
    signal(&mut broken, 700, SNARE, 0.15);
    write("replacement", &reference, &new, &broken);
}
