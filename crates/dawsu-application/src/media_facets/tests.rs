use super::*;
use dawsu_foundation::Hitsound;

fn entry(rel: &str) -> MediaSampleEntry {
    crate::browser_query::tests::entry(rel, 100.0)
}

#[test]
fn media_roles_and_tag_filters_use_whole_titles_then_file_names() {
    use crate::media_pool_query::{MediaQuery, query_media_pool};

    for (file, title, expected) in [
        ("kick.wav", Some("14.5\" Snare"), Role::Snare),
        ("kick.wav", Some("Hi-Hat 1/2 Open"), Role::Hat),
        ("kick.wav", Some("Open 1"), Role::Hat),
        ("kick.wav", Some("Take 1"), Role::Kick),
        ("snare.wav", None, Role::Snare),
    ] {
        let mut sample = entry(file);
        sample.title = title.map(str::to_owned);
        let entries = [sample];
        let role = build_facets(&entries, "Hitsounds").samples[0].role;
        let query = MediaQuery { tag: Some(expected.label().into()), ..Default::default() };
        let filtered = query_media_pool(&entries, &query, None, 0);
        assert_eq!((role, filtered.total_matched), (expected, 1), "{file} with title {title:?}");
    }
}

const ANIME: [&str; 8] = [
    "drum-hitnormal.ogg",
    "soft-hitclap.ogg",
    "drum-hitclap.ogg",
    "drum-hitfinish.ogg",
    "drum-hitwhistle.ogg",
    "soft-hitfinish.ogg",
    "soft-hitwhistle.ogg",
    "soft-sliderslide.wav",
];

const PRACTICE: [&str; 15] = [
    "Kick.wav",
    "Snare.wav",
    "SnareOpenRimShot.wav",
    "RimShot.wav",
    "Tom1.wav",
    "Tom2.wav",
    "Tom3.wav",
    "HHClose.wav",
    "HHOpen.wav",
    "Ride.wav",
    "RideCup.wav",
    "CrashLeft.wav",
    "CrashRight.wav",
    "China.wav",
    "Splash.wav",
];

fn facets_of<'a>(f: &'a FacetIndex, entries: &[MediaSampleEntry], rel: &str) -> (&'a SampleFacets, &'a PackInfo) {
    let i = entries.iter().position(|e| e.rel_path == rel).unwrap();
    let s = &f.samples[i];
    (s, &f.packs[s.pack])
}

#[test]
fn a_downloaded_pack_folder_gets_its_preset_name_credits_roles_and_slots() {
    let mut entries: Vec<MediaSampleEntry> = ANIME.iter().map(|n| entry(&format!("midorijeon [PRESETS]/[BASIC] Anime/{n}"))).collect();
    entries.extend(PRACTICE.iter().map(|n| entry(&format!("Drum-Hitnormal/Practice 1/{n}"))));
    entries.push(entry("Lasse/kick_punchy_02.wav"));
    entries.push(entry("loose snare.wav"));
    let f = build_facets(&entries, "Hitsounds");

    let (kick, pack) = facets_of(&f, &entries, "midorijeon [PRESETS]/[BASIC] Anime/drum-hitnormal.ogg");
    assert_eq!(pack.name, "midorijeon [BASIC] Anime");
    assert_eq!(pack.folder, "midorijeon [PRESETS]/[BASIC] Anime");
    let credit = pack.credit.as_ref().expect("credits from the preset");
    assert_eq!(credit.authors, "midorijeon");
    assert!(credit.source.starts_with("https://"));
    assert_eq!((kick.role, kick.role_source), (Role::Kick, RoleSource::PackListen), "roles from the author's guide: listen to check");
    assert_eq!(kick.slot.unwrap().label(), "drum-hitnormal");

    let (pk, ppack) = facets_of(&f, &entries, "Drum-Hitnormal/Practice 1/Kick.wav");
    assert_eq!(ppack.name, "Drum-Hitnormal Practice 1");
    assert_eq!(pk.role_source, RoleSource::Pack, "roles from the file names");
    assert_eq!(pk.slot.unwrap().label(), "normal-hitnormal", "the preset's slot for a file with no slot name");
    assert_eq!(facets_of(&f, &entries, "Drum-Hitnormal/Practice 1/Ride.wav").0.role, Role::Cymbal);
    assert_eq!(facets_of(&f, &entries, "Drum-Hitnormal/Practice 1/HHOpen.wav").0.role, Role::Hat);

    let (lasse, lpack) = facets_of(&f, &entries, "Lasse/kick_punchy_02.wav");
    assert_eq!((lpack.name.as_str(), lpack.credit.is_none()), ("Lasse", true), "an unknown pack is its top folder");
    assert_eq!((lasse.role, lasse.role_source, lasse.slot), (Role::Kick, RoleSource::FileName, None));
    let (loose, rpack) = facets_of(&f, &entries, "loose snare.wav");
    assert_eq!((rpack.name.as_str(), loose.role), ("Hitsounds", Role::Snare), "files at the root are the place's own folder");
    assert_eq!(f.packs.len(), 4);
}

#[test]
fn a_pack_one_level_down_never_credits_its_unmatched_siblings() {
    // The root counts `Practice 1`'s files one level down, so it also matches the preset. That
    // match must not reach `Lasse/kick.wav` or a loose root file.
    let mut entries: Vec<MediaSampleEntry> = PRACTICE.iter().map(|n| entry(&format!("Practice 1/{n}"))).collect();
    entries.push(entry("Lasse/kick.wav"));
    entries.push(entry("Lasse/snare_tight.wav"));
    entries.push(entry("loose snare.wav"));
    let f = build_facets(&entries, "Hitsounds");

    let (_, ppack) = facets_of(&f, &entries, "Practice 1/Kick.wav");
    assert_eq!((ppack.name.as_str(), ppack.folder.as_str()), ("Drum-Hitnormal Practice 1", "Practice 1"));
    assert!(ppack.credit.is_some());
    for rel in ["Lasse/kick.wav", "Lasse/snare_tight.wav"] {
        let (s, pack) = facets_of(&f, &entries, rel);
        assert_eq!((pack.name.as_str(), pack.credit.is_none(), pack.maybe.is_empty()), ("Lasse", true, true), "{rel}: {pack:?}");
        assert_eq!(s.role_source, RoleSource::FileName, "{rel}");
    }
    let (_, rpack) = facets_of(&f, &entries, "loose snare.wav");
    assert_eq!((rpack.name.as_str(), rpack.credit.is_none()), ("Hitsounds", true), "{rpack:?}");
    assert_eq!(f.packs.iter().filter(|p| p.credit.is_some()).count(), 1, "{:?}", f.packs);
}

#[test]
fn a_parent_match_credits_only_the_files_the_preset_names() {
    // The pack's files are split over two subfolders (neither alone is 60 %), so only the parent
    // matches. An extra file in a subfolder is not the preset's.
    let mut entries: Vec<MediaSampleEntry> = Vec::new();
    entries.push(entry("Drum-Hitnormal Practice 1/b/zz_my_extra_kick.wav"));
    entries.extend(PRACTICE[..7].iter().map(|n| entry(&format!("Drum-Hitnormal Practice 1/a/{n}"))));
    entries.extend(PRACTICE[7..].iter().map(|n| entry(&format!("Drum-Hitnormal Practice 1/b/{n}"))));
    let f = build_facets(&entries, "Hitsounds");
    let (_, named) = facets_of(&f, &entries, "Drum-Hitnormal Practice 1/a/Kick.wav");
    assert!(named.credit.is_some(), "{named:?}");
    let (_, named_b) = facets_of(&f, &entries, "Drum-Hitnormal Practice 1/b/Ride.wav");
    assert!(named_b.credit.is_some(), "{named_b:?}");
    let (extra, epack) = facets_of(&f, &entries, "Drum-Hitnormal Practice 1/b/zz_my_extra_kick.wav");
    assert!(epack.credit.is_none(), "an unnamed file gets no credits: {epack:?}");
    assert_eq!(extra.role_source, RoleSource::FileName);
}

#[test]
fn a_pack_folder_with_a_copy_in_a_subfolder_keeps_its_own_credits() {
    // The pack's files sit in its folder, and an .ogg copy of them in `ogg/`. Both match.
    let mut entries: Vec<MediaSampleEntry> = PRACTICE.iter().map(|n| entry(&format!("Drum-Hitnormal Practice 1/{n}"))).collect();
    entries.extend(PRACTICE.iter().map(|n| entry(&format!("Drum-Hitnormal Practice 1/ogg/{}", n.replace(".wav", ".ogg")))));
    let f = build_facets(&entries, "Hitsounds");
    for rel in ["Drum-Hitnormal Practice 1/Kick.wav", "Drum-Hitnormal Practice 1/ogg/Kick.ogg"] {
        let (s, pack) = facets_of(&f, &entries, rel);
        assert!(pack.credit.is_some(), "{rel}: {pack:?}");
        assert_eq!(s.role_source, RoleSource::Pack, "{rel}");
    }
}

#[test]
fn a_half_match_or_a_nameless_slot_folder_is_not_a_preset() {
    // 8 of 15 Practice files: 53 %, under the 60 % share.
    let entries: Vec<MediaSampleEntry> = PRACTICE[..8].iter().map(|n| entry(&format!("Mine/{n}"))).collect();
    let f = build_facets(&entries, "Hitsounds");
    assert!(f.packs.iter().all(|p| p.credit.is_none()), "{:?}", f.packs);

    // A folder of osu! slot names with no word of a preset's name is any slot-named kit.
    let entries: Vec<MediaSampleEntry> = ANIME.iter().map(|n| entry(&format!("My kit/{n}"))).collect();
    let f = build_facets(&entries, "Hitsounds");
    assert_eq!(f.packs.len(), 1);
    assert_eq!((f.packs[0].name.as_str(), f.packs[0].credit.is_none()), ("My kit", true));
    let clap = &f.samples[1];
    assert_eq!(clap.slot, Some(Slot { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: 1 }), "the slot still comes from the name");
}

#[test]
fn the_anime_folder_never_turns_into_the_electronic_kit() {
    // Electronic has the Anime files plus a "2" copy of each: the Anime folder holds half of it.
    let entries: Vec<MediaSampleEntry> = ANIME.iter().map(|n| entry(&format!("[BASIC] Anime/{n}"))).collect();
    let f = build_facets(&entries, "Hitsounds");
    assert_eq!(f.packs[0].name, "midorijeon [BASIC] Anime");
    let entries: Vec<MediaSampleEntry> =
        ANIME.iter().flat_map(|n| [n.to_string(), n.replacen('.', "2.", 1)]).map(|n| entry(&format!("[BASIC] Electronic/{n}"))).collect();
    let f = build_facets(&entries, "Hitsounds");
    assert_eq!(f.packs[0].name, "midorijeon [BASIC] Electronic");
    let i = entries.iter().position(|e| e.file_name == "drum-hitnormal2.ogg").unwrap();
    assert_eq!(f.samples[i].slot.unwrap().label(), "drum-hitnormal2");
}

#[test]
fn every_built_in_preset_role_maps_to_a_drum_role() {
    for p in built_in_pack_presets() {
        for s in &p.samples {
            let role = Role::from_text(&s.role);
            let is_melodic = ["whistle", "slide"].iter().any(|w| s.role.to_lowercase().contains(w));
            assert_eq!(role == Role::Other, is_melodic, "{}: {:?} -> {role:?}", p.id, s.role);
        }
    }
    assert_eq!(Role::from_text("Snare 2 or Clap"), Role::Snare);
    assert_eq!(Role::from_text("Bass Drum (drum set)"), Role::Kick);
    assert_eq!(Role::from_text("High Floor Tom"), Role::Tom);
    assert_eq!(Role::from_text("Perc"), Role::Perc);
    assert_eq!(Role::from_text("Whistle (normal)"), Role::Other);
}

#[test]
fn osu_named_kits_need_their_name_or_author_and_ties_give_no_credit() {
    // Metal and midorijeon use the same 12 file names.
    let twelve = [
        "normal-hitnormal.ogg",
        "drum-hitnormal.ogg",
        "normal-hitclap.ogg",
        "soft-hitclap.ogg",
        "drum-hitclap.ogg",
        "drum-hitfinish.ogg",
        "drum-hitwhistle.ogg",
        "soft-hitfinish.ogg",
        "normal-hitfinish.ogg",
        "soft-hitwhistle.ogg",
        "normal-hitwhistle.ogg",
        "soft-sliderslide.wav",
    ];
    let at = |dir: &str| twelve.iter().map(|n| entry(&format!("{dir}/{n}"))).collect::<Vec<_>>();
    let f = build_facets(&at("midorijeon [PRESETS]/[BASIC] Metal"), "Hitsounds");
    assert_eq!(f.packs[0].name, "midorijeon [BASIC] Metal", "the folder's name decides between equal file lists");
    let f = build_facets(&at("midorijeon stuff/kit"), "Hitsounds");
    assert!(f.packs[0].credit.is_none(), "same names, no folder name: a tie, no credits");
    assert!(f.packs[0].maybe.contains(&"midorijeon [BASIC] Metal".to_string()) && f.packs[0].maybe.contains(&"midorijeon [BASIC] midorijeon".to_string()));
    // A plain skin folder of osu! names: no author, no preset name, no credits, no guesses.
    let f = build_facets(&at("Skins/Default"), "Hitsounds");
    assert!(f.packs[0].credit.is_none() && f.packs[0].maybe.is_empty(), "{:?}", f.packs[0]);
    // Serendipity lists no files: a folder of slot names is never Serendipity's by names alone.
    let f = build_facets(&at("Custom"), "Hitsounds");
    assert!(f.packs.iter().all(|p| p.credit.is_none()));
}

#[test]
fn a_place_that_is_the_pack_folder_keeps_the_credits() {
    let entries: Vec<MediaSampleEntry> = ANIME.iter().map(|n| entry(n)).collect();
    let f = build_facets(&entries, "[BASIC] Anime");
    assert_eq!(f.packs.len(), 1);
    assert_eq!(f.packs[0].name, "midorijeon [BASIC] Anime");
    assert_eq!(f.packs[0].folder, "");
}

#[test]
fn an_empty_index_has_no_packs() {
    assert_eq!(build_facets(&[], ""), FacetIndex::default());
}
