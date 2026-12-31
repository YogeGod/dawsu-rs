use super::*;

#[test]
fn folder_is_normalised() {
    assert_eq!(folder_of(Path::new(r"\\?\C:\Songs\Set\a.osu")), folder_of(Path::new(r"C:\Songs\Set\b.osu")));
    if cfg!(windows) {
        assert_eq!(folder_of(Path::new(r"C:\songs\SET\a.osu")), folder_of(Path::new(r"C:\Songs\Set\b.osu")));
    }
}

#[test]
fn a_background_changed_in_osu_shows_after_the_map_is_read_again() {
    use crate::smoke_tests::{build_harness, open_copied_map_to_overview, step_until};
    let scratch = dawsu_test_support::Scratch::new("overview-new-background");
    let (map, other) = (scratch.path("Song [Hard].osu"), scratch.path("Song [Easy].osu"));
    let write = |map: &Path, picture: &str, width: u32| {
        image::RgbaImage::from_pixel(width, 8, image::Rgba([200, 40, 40, 255])).save(scratch.path(picture)).unwrap();
        let events = format!("[Events]\n0,0,\"{picture}\",0,0\n");
        std::fs::write(
            map,
            format!("osu file format v14\n[General]\nMode:0\n{events}[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"),
        )
        .unwrap();
    };
    let width = |native: &Native| native.overview.background.texture().map(|t| t.size()[0]);
    write(&map, "first.png", 8);
    let mut h = build_harness(&scratch);
    open_copied_map_to_overview(&mut h, map.clone());
    step_until(&mut h, std::time::Duration::from_secs(5), |native| width(native) == Some(8));
    for (map, picture, size) in [(&map, "another.png", 16), (&other, "third.png", 24)] {
        write(map, picture, size);
        h.state_mut().app.request_open(map.clone());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while width(h.state()) != Some(size as usize) && std::time::Instant::now() < end {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(width(h.state()), Some(size as usize), "the Overview still shows the old picture");
    }
}
