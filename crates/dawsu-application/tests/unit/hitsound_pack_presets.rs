use super::*;
use dawsu_test_support::Scratch;

#[test]
fn lists_and_reads_hitsound_pack_folders_and_matches_drum_map_name() {
    let scratch = Scratch::new("hitsound-pack-presets");
    let pack_dir = scratch.path("Sample Packs/Hitsounds/midorijeon [BASIC] Metal Expanded");
    fs::create_dir_all(&pack_dir).unwrap();
    let wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x00\x00\x00\x00";
    fs::write(pack_dir.join("drum-hitnormal.wav"), wav).unwrap();
    fs::write(pack_dir.join("normal-hitclap2.wav"), wav).unwrap();
    fs::write(pack_dir.join("CREDITS.md"), "credits").unwrap();

    let items = list_pack_presets(&scratch.path("."), &[]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "midorijeon [BASIC] Metal Expanded");
    assert!(is_pack_preset_id(&items[0].id));
    assert!(pack_matches_drum_map_name(&items[0].name, "midorijeon [BASIC] Metal Expanded"));
    assert!(pack_matches_drum_map_name(&items[0].name, "midorijeon [BASIC] Metal Expanded.dawsudrum"));
    assert!(!pack_matches_drum_map_name(&items[0].name, "midorijeon [BASIC] Anime"));
    assert_eq!(items[0].slots, vec!["BeatmapFile|drum-hitnormal.wav", "BeatmapFile|normal-hitclap2.wav"]);

    let loaded = read_pack_preset(&items[0].id).expect("read pack preset");
    assert_eq!(loaded.audio.len(), 2);
    assert_eq!(loaded.audio[0].slot, "BeatmapFile|drum-hitnormal.wav");
}

#[test]
fn sample_packs_pointer_discovers_hitsound_and_drum_packs_in_custom_dir() {
    let scratch = Scratch::new("hitsound-pack-presets-pointer");
    let data_root = scratch.path("data");
    let custom_packs = scratch.path("custom-packs");
    let hs_pack = custom_packs.join("Hitsounds").join("Custom HS Pack");
    let drum_pack = custom_packs.join("Drums").join("Custom Drum Pack");
    fs::create_dir_all(&data_root).unwrap();
    fs::create_dir_all(&hs_pack).unwrap();
    fs::create_dir_all(&drum_pack).unwrap();
    let wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x00\x00\x00\x00";
    fs::write(hs_pack.join("drum-hitnormal.wav"), wav).unwrap();
    fs::write(drum_pack.join("soft-hitclap.wav"), wav).unwrap();
    fs::write(data_root.join(media_pool::SAMPLE_PACKS_POINTER_FILE), format!("{}\r\n", custom_packs.display())).unwrap();

    let items = list_pack_presets(&data_root, &[]);
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, vec!["Custom Drum Pack", "Custom HS Pack"]);
}

#[test]
fn deduplicates_identical_packs_across_installed_and_library_roots() {
    let scratch = Scratch::new("hitsound-pack-presets-dedup");
    let data_root = scratch.path("data");
    let bundled_hs = data_root.join("Sample Packs").join("Hitsounds").join("midorijeon [BASIC] Anime Expanded");
    let bundled_drums = data_root.join("Sample Packs").join("Drums").join("midorijeon [BASIC] Anime Expanded");
    let user_copy = scratch.path("user-lib").join("midorijeon [BASIC] Anime Expanded");
    for dir in [&bundled_hs, &bundled_drums, &user_copy] {
        fs::create_dir_all(dir).unwrap();
        let wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x00\x00\x00\x00";
        fs::write(dir.join("drum-hitnormal.wav"), wav).unwrap();
        fs::write(dir.join("soft-hitclap.wav"), wav).unwrap();
    }
    let items = list_pack_presets(&data_root, &[scratch.path("user-lib")]);
    assert_eq!(items.len(), 1, "identical pack across installed & user library roots must only appear once: {items:?}");
    assert_eq!(items[0].name, "midorijeon [BASIC] Anime Expanded");
}
