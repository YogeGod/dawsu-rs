use super::*;

fn row(id: &str, range: Option<[u8; 2]>, strength: Option<u8>) -> ZoneRow {
    ZoneRow { id: id.into(), name: id.into(), strength, range, has_hits: false }
}

fn shape(zones: &VelocityZones) -> Vec<(&str, u8, u8, u8)> {
    zones.zones().iter().map(|z| (z.name.as_str(), z.low, z.high, z.velocity)).collect()
}

fn assert_covers(zones: &VelocityZones) {
    let parts = zones.zones();
    assert!((1..=MAX_PARTS).contains(&parts.len()));
    assert_eq!((parts[0].low, parts[parts.len() - 1].high), (1, 127));
    assert!(parts.windows(2).all(|p| p[0].high + 1 == p[1].low), "{parts:?}");
    assert!(parts.iter().all(|z| z.low <= z.velocity && z.velocity <= z.high), "{parts:?}");
    for velocity in 1..=127 {
        let zone = &parts[zones.at(velocity)];
        assert!((zone.low..=zone.high).contains(&velocity));
    }
}

#[test]
fn a_split_keeps_the_sound_that_plays_now_and_adds_softer_and_harder_ones() {
    let mut zones = VelocityZones::from_rows("Snare", vec![row("Snare", None, None)]).unwrap();
    assert_eq!((zones.is_edited(), zones.strength(0)), (false, None), "a sound nobody touched plays by volume");
    assert_eq!(zones.split("Ghost"), Some(0));
    assert_eq!((zones.strength(0), zones.strength(1)), (Some(32), Some(100)));
    assert_eq!(shape(&zones), [("Snare Ghost", 1, 64, 32), ("Snare", 65, 127, 100)]);
    assert_eq!(zones.zones()[1].row.as_deref(), Some("Snare"), "the old row stays with its velocity");
    zones.move_edge(0, 45);
    assert_eq!(zones.split("Ghost"), Some(1));
    assert_eq!(shape(&zones), [("Snare Ghost", 1, 45, 32), ("Snare Medium", 46, 86, 66), ("Snare", 87, 127, 100)]);
    zones.set_velocity(2, 90);
    zones.move_edge(1, 60);
    assert_eq!(zones.split("Ghost"), Some(3));
    assert_eq!(zones.zones()[3].name, "Snare Hard", "a part over the old sound is a harder one");
}

#[test]
fn an_edge_and_a_velocity_stay_inside_their_parts() {
    let mut zones = VelocityZones::new("Ride");
    zones.split("Soft");
    zones.move_edge(0, 127);
    assert_eq!(shape(&zones), [("Ride Soft", 1, 125, 32), ("Ride", 126, 127, 126)]);
    zones.move_edge(0, 0);
    assert_eq!(shape(&zones), [("Ride Soft", 1, 2, 2), ("Ride", 3, 127, 126)]);
    zones.set_velocity(1, 1);
    assert_eq!(zones.zones()[1].velocity, 3);
    let before = zones.clone();
    zones.move_edge(1, 60);
    zones.set_velocity(9, 60);
    assert_eq!(zones, before, "there is no edge above the hardest part");
}

#[test]
fn a_removed_part_goes_to_its_neighbor_unless_it_has_hits() {
    let rows = vec![row("soft", Some([1, 40]), Some(20)), row("mid", Some([41, 90]), Some(70)), row("hard", Some([91, 127]), Some(120))];
    let mut zones = VelocityZones::from_rows("Snare", rows).unwrap();
    zones.zones[1].has_hits = true;
    assert!(!zones.remove(1) && !zones.is_edited());
    assert!(zones.remove(2) && zones.remove(0));
    assert_eq!(shape(&zones), [("mid", 1, 127, 70)]);
    assert_eq!((zones.input_range(0), zones.can_remove(0)), (None, false));
    assert_eq!(zones.removed_rows(), ["hard", "soft"]);
}

#[test]
fn rows_that_overlap_are_no_parts_and_a_gap_is_filled() {
    assert_eq!(VelocityZones::from_rows("Snare", vec![row("a", None, None), row("b", None, None)]), None);
    assert_eq!(VelocityZones::from_rows("Snare", vec![row("a", Some([1, 60]), None), row("b", Some([60, 127]), None)]), None);
    assert_eq!(VelocityZones::from_rows("Snare", Vec::new()), None);
    let zones = VelocityZones::from_rows("Snare", vec![row("b", Some([70, 120]), Some(75)), row("a", Some([5, 50]), Some(9))]).unwrap();
    assert_eq!(shape(&zones), [("a", 1, 69, 9), ("b", 70, 127, 75)]);
    assert!(!zones.is_edited(), "reading a map changes nothing in it");
}

#[test]
fn remembered_parts_take_the_rows_with_their_names() {
    let kit = || VelocityZones::from_rows("Snare", vec![row("Ghost", Some([1, 50]), Some(30)), row("Snare", Some([51, 127]), Some(100))]).unwrap();
    let current = |id: &str, name: &str| ZoneRow { name: name.into(), ..row(id, None, None) };
    let mut zones = kit();
    assert!(zones.follow(current("now", "snare")) && zones.is_edited(), "the snare gives up its soft half");
    assert_eq!(zones.zones().iter().map(|z| z.row.as_deref().unwrap()).collect::<Vec<_>>(), ["Ghost", "now"]);
    assert!(!kit().follow(current("a", "Rimshot")));
    assert!(!kit().follow(current("Snare", "Snare")), "the mapper merged the parts of this kit");
    assert!(!VelocityZones::new("Snare").follow(current("a", "Snare")));
}

#[test]
fn any_edits_leave_every_velocity_with_one_sound() {
    let mut seed = 7u32;
    let mut next = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % below
    };
    let mut zones = VelocityZones::new("Snare");
    for _ in 0..20_000 {
        let index = next(9) as usize;
        match next(4) {
            0 => {
                zones.split("Ghost");
            }
            1 => zones.move_edge(index, next(256) as u8),
            2 => zones.set_velocity(index, next(256) as u8),
            _ => {
                zones.remove(index);
            }
        }
        assert_covers(&zones);
        let mut names: Vec<_> = zones.zones().iter().map(|z| z.name.to_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), zones.zones().len(), "two parts of one note with one name");
    }
}
