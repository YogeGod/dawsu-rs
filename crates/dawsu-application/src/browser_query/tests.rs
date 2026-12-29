use super::*;
use crate::media_facets::build_facets;
use crate::media_pool::AudioCodec;
use dawsu_foundation::Hitsound;

pub(crate) fn entry(rel: &str, len: f64) -> MediaSampleEntry {
    MediaSampleEntry {
        title: None,
        rel_path: rel.into(),
        file_name: rel.rsplit('/').next().unwrap().into(),
        size_bytes: 1,
        mtime_ms: 0,
        duration_ms: len,
        sample_rate: 44_100,
        bit_depth: Some(16),
        channels: 1,
        codec: AudioCodec::Wav,
    }
}

fn library() -> Vec<MediaSampleEntry> {
    vec![
        entry("Lasse/kick_punchy.wav", 250.0),
        entry("Lasse/snare_tight.wav", 330.0),
        entry("Lasse/soft-hitclap.wav", 300.0),
        entry("Net0/drum-hitnormal.wav", 280.0),
        entry("Net0/drum-hitnormal2.wav", 290.0),
        entry("Net0/hat_closed.wav", 90.0),
        entry("Net0/soft-hitclap3.wav", 200.0),
    ]
}

fn names(entries: &[MediaSampleEntry], r: &BrowserResult) -> Vec<String> {
    r.rows.iter().map(|row| entries[row.entry_index].file_name.clone()).collect()
}

fn run(entries: &[MediaSampleEntry], filters: &BrowserFilters, tags: &HashMap<String, FileTags>) -> BrowserResult {
    let facets = build_facets(entries, "Hitsounds");
    query_browser(entries, &facets, &MediaQuery::default(), filters, tags, None, 0)
}

#[test]
fn groups_combine_with_and_picks_inside_a_group_with_or() {
    let lib = library();
    let none = HashMap::new();
    assert_eq!(run(&lib, &BrowserFilters::default(), &none).rows.len(), 7, "no filter: everything");

    let packs = BrowserFilters { packs: ["Net0".to_string()].into(), ..Default::default() };
    assert_eq!(names(&lib, &run(&lib, &packs, &none)), ["drum-hitnormal.wav", "drum-hitnormal2.wav", "hat_closed.wav", "soft-hitclap3.wav"]);

    let roles = BrowserFilters { roles: [Role::Kick, Role::Hat].into(), ..Default::default() };
    assert_eq!(names(&lib, &run(&lib, &roles, &none)), ["hat_closed.wav", "kick_punchy.wav"], "Kick OR Hat");

    let both = BrowserFilters { packs: ["Lasse".to_string()].into(), roles: [Role::Kick, Role::Hat].into(), ..Default::default() };
    assert_eq!(names(&lib, &run(&lib, &both, &none)), ["kick_punchy.wav"], "Lasse AND (Kick OR Hat)");

    let clap_cell = BrowserFilters { slots: [(SampleSet::Soft, Sound::Hit(Hitsound::Clap))].into(), ..Default::default() };
    assert_eq!(names(&lib, &run(&lib, &clap_cell, &none)), ["soft-hitclap.wav", "soft-hitclap3.wav"]);
    let clap_3 = BrowserFilters { slot_index: SlotIndexFilter::ThreeUp, ..clap_cell.clone() };
    assert_eq!(names(&lib, &run(&lib, &clap_3, &none)), ["soft-hitclap3.wav"]);
    let plain = BrowserFilters { slot_index: SlotIndexFilter::Plain, ..Default::default() };
    assert_eq!(names(&lib, &run(&lib, &plain, &none)), ["drum-hitnormal.wav", "soft-hitclap.wav"], "a file with no slot never matches an index pick");
    assert_eq!(clap_3.active_count(), 1);
}

#[test]
fn counts_use_the_other_groups_and_ignore_their_own() {
    let lib = library();
    let none = HashMap::new();
    let f = BrowserFilters { packs: ["Lasse".to_string()].into(), roles: [Role::Kick].into(), ..Default::default() };
    let facets = build_facets(&lib, "Hitsounds");
    let r = query_browser(&lib, &facets, &MediaQuery::default(), &f, &none, None, 0);
    let pack = |name: &str| facets.packs.iter().position(|p| p.name == name).unwrap();
    // Pack counts ignore the pack pick but keep Role = Kick.
    assert_eq!(r.counts.packs[pack("Lasse")], 1);
    // Role counts ignore the role pick but keep Pack = Lasse.
    assert_eq!(r.counts.roles.get(&Role::Kick), Some(&1));
    assert_eq!(r.counts.roles.get(&Role::Snare), Some(&1));
    assert_eq!(r.counts.roles.get(&Role::Hat), None);
}

#[test]
fn favorites_and_user_tags_filter_and_count() {
    let lib = library();
    let mut tags = HashMap::new();
    tags.insert("Lasse/kick_punchy.wav".to_string(), FileTags { favorite: true, tags: ["Punchy".to_string()].into() });
    tags.insert("Net0/hat_closed.wav".to_string(), FileTags { favorite: false, tags: ["Punchy".to_string(), "Anime kit".to_string()].into() });
    let fav = BrowserFilters { favorites_only: true, ..Default::default() };
    let r = run(&lib, &fav, &tags);
    assert_eq!(names(&lib, &r), ["kick_punchy.wav"]);
    assert_eq!(r.counts.user_tags.get("Punchy"), Some(&1), "tag counts keep the favorites filter");
    let tagged = BrowserFilters { user_tags: ["Anime kit".to_string(), "Punchy".to_string()].into(), ..Default::default() };
    let r = run(&lib, &tagged, &tags);
    assert_eq!(names(&lib, &r), ["hat_closed.wav", "kick_punchy.wav"]);
    assert_eq!(r.counts.favorites, 1);
}

#[test]
fn pack_sort_orders_by_pack_name_both_ways() {
    let lib = library();
    let facets = build_facets(&lib, "Hitsounds");
    let mut media = MediaQuery { sort_column: SortColumn::Folder, ..MediaQuery::default() };
    let r = query_browser(&lib, &facets, &media, &BrowserFilters::default(), &HashMap::new(), None, 0);
    assert_eq!(names(&lib, &r)[0], "kick_punchy.wav", "Lasse before Net0");
    media.sort_direction = SortDirection::Desc;
    let r = query_browser(&lib, &facets, &media, &BrowserFilters::default(), &HashMap::new(), None, 0);
    assert_eq!(names(&lib, &r)[0], "soft-hitclap3.wav");
}

#[test]
fn eight_thousand_samples_query_and_count_inside_the_budget() {
    let lib: Vec<MediaSampleEntry> = (0..8_000).map(|i| entry(&format!("Pack{}/kit{}/snare_{i:04}.wav", i % 20, i % 7), 100.0 + f64::from(i % 300))).collect();
    let started = std::time::Instant::now();
    let facets = build_facets(&lib, "Hitsounds");
    let filters = BrowserFilters { roles: [Role::Snare].into(), packs: ["Pack3".to_string()].into(), ..Default::default() };
    let r = query_browser(&lib, &facets, &MediaQuery { search: "snare".into(), ..MediaQuery::default() }, &filters, &HashMap::new(), None, 0);
    let took = started.elapsed();
    assert_eq!(r.rows.len(), 400);
    // Debug builds are about 5x slower than release; the browser runs this once per change.
    assert!(took.as_millis() < 250, "facets + query + counts over 8,000 samples took {took:?}");
}

#[test]
fn the_result_names_each_row_by_the_role_the_filter_used() {
    let entries = vec![entry("Lasse/one.wav", 200.0), entry("Lasse/kick_punchy.wav", 250.0)];
    let facets = build_facets(&entries, "Hitsounds");
    let fp = |rel: &str, tag: &str| dawsu_sample_analysis::sample_fingerprint::SampleFingerprint {
        rel_path: rel.into(),
        size: 1,
        mtime_ms: 0,
        tag: tag.into(),
        duration_ms: 200.0,
        vector: [0.0; dawsu_sample_analysis::sample_fingerprint::FINGERPRINT_DIM],
    };
    // The sound analysis hears a snare in "one.wav"; its file name says nothing.
    let analysis = SampleFingerprintIndex::from_entries(vec![fp("Lasse/one.wav", "Snare"), fp("Lasse/kick_punchy.wav", "Kick")]);
    let filters = BrowserFilters { roles: [Role::Snare].into(), ..BrowserFilters::default() };
    let r = query_browser(&entries, &facets, &MediaQuery::default(), &filters, &HashMap::new(), Some(&analysis), 0);
    assert_eq!(names(&entries, &r), ["one.wav"]);
    assert_eq!(r.roles.get(&0), Some(&Role::Snare), "the row shows the role it was filtered by");
    assert_eq!(r.roles.get(&1), Some(&Role::Kick), "a filtered-out row keeps its role too");
}

#[test]
fn hides_dawsu_mix_files_by_default_and_shows_when_toggled() {
    let entries = vec![entry("drum-hitnormal.wav", 100.0), entry("dawsu-mix-abc123-1.wav", 120.0)];
    let facets = build_facets(&entries, "Mapset");
    let mut filters = BrowserFilters::default();
    let hidden = query_browser(&entries, &facets, &MediaQuery::default(), &filters, &HashMap::new(), None, 0);
    assert_eq!(hidden.rows.len(), 1);
    assert_eq!(entries[hidden.rows[0].entry_index].file_name, "drum-hitnormal.wav");

    filters.show_generated_mixes = true;
    let shown = query_browser(&entries, &facets, &MediaQuery::default(), &filters, &HashMap::new(), None, 0);
    assert_eq!(shown.rows.len(), 2);
}

/// Review M4: the browser builds the facets and folder tree after a rescan, and the query after
/// every filter or search change, on worker threads. At the 8,000-file cap each still answers
/// within a quarter second, so the list follows typing without a visible wait. Measured in release
/// on 2026-12-13 with other builds running: facets 6-17 ms, tree 1-14 ms, query 3-12 ms.
#[test]
fn facets_tree_and_query_each_answer_quickly_at_the_file_cap() {
    let budget_ms = 250;
    let slot_names = ["drum-hitnormal", "soft-hitclap", "normal-hitwhistle", "drum-hitfinish", "soft-sliderslide", "normal-hitnormal2"];
    type Shape = (&'static str, Box<dyn Fn(usize) -> String>);
    let shapes: [Shape; 3] = [
        ("nested packs", Box::new(|i| format!("Pack{}/kit{}/snare_{i:04}.wav", i % 40, i % 9))),
        ("one flat folder", Box::new(|i| format!("All/hit_{i:04}.wav"))),
        ("osu!-named kits", Box::new(move |i| format!("Kits/kit{}/{}{}.wav", i / 6, slot_names[i % 6], i / 600))),
    ];
    for (shape, path) in &shapes {
        let lib: Vec<MediaSampleEntry> = (0..8_000).map(|i| entry(&path(i), 100.0 + (i % 300) as f64)).collect();
        let analysis = SampleFingerprintIndex::from_entries(
            lib.iter()
                .map(|e| dawsu_sample_analysis::sample_fingerprint::SampleFingerprint {
                    rel_path: e.rel_path.clone(),
                    size: 1,
                    mtime_ms: 0,
                    tag: "Snare".into(),
                    duration_ms: e.duration_ms,
                    vector: [0.0; dawsu_sample_analysis::sample_fingerprint::FINGERPRINT_DIM],
                })
                .collect(),
        );
        let tags: HashMap<String, FileTags> =
            lib.iter().step_by(40).map(|e| (e.rel_path.clone(), FileTags { favorite: true, tags: ["Punchy".to_string()].into() })).collect();

        let t = std::time::Instant::now();
        let facets = build_facets(&lib, "Hitsounds");
        let facets_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let tree = crate::media_pool_wave::folder_tree(&lib);
        let tree_ms = t.elapsed().as_secs_f64() * 1000.0;
        let filters = BrowserFilters { roles: [Role::Snare].into(), user_tags: ["Punchy".to_string()].into(), ..Default::default() };
        let t = std::time::Instant::now();
        let r = query_browser(&lib, &facets, &MediaQuery { search: "hit".into(), ..MediaQuery::default() }, &filters, &tags, Some(&analysis), 0);
        let query_ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("{shape}: facets {facets_ms:.2} ms, tree {tree_ms:.2} ms, query {query_ms:.2} ms ({} rows, {} folders)", r.rows.len(), tree.children.len());
        for (what, ms) in [("facets", facets_ms), ("tree", tree_ms), ("query", query_ms)] {
            assert!(ms < f64::from(budget_ms), "{shape}: {what} took {ms:.2} ms (budget {budget_ms} ms)");
        }
    }
}

/// Searching "kick" listed the claps and whistles of a kick folder before `Kick.wav`.
#[test]
fn a_plain_search_lists_the_named_file_before_folder_and_alias_matches() {
    let mut titled = entry("Pack/drum-hitnormal.wav", 100.0);
    titled.file_name = "Kick - drum-hitnormal.wav".into();
    let lib = vec![
        entry("Kick Kit/drum-hitclap.wav", 100.0),
        entry("Kick Kit/drum-hitwhistle.wav", 100.0),
        entry("Other/BD_hard.wav", 100.0),
        entry("Other/Kick.wav", 300.0),
        entry("Other/kick_punchy.wav", 200.0),
        entry("Other/a_kick.wav", 50.0),
        titled,
    ];
    let facets = build_facets(&lib, "Hitsounds");
    let run = |media: &MediaQuery| {
        let r = query_browser(&lib, &facets, media, &BrowserFilters::default(), &HashMap::new(), None, 0);
        r.rows.iter().map(|row| lib[row.entry_index].rel_path.rsplit('/').next().unwrap().to_owned()).collect::<Vec<_>>()
    };
    let search = |s: &str| MediaQuery { search: s.into(), ..Default::default() };
    let kick = run(&search(" kick "));
    assert_eq!(kick[..2], ["Kick.wav", "kick_punchy.wav"], "the exact name, then names that start with it");
    assert_eq!(kick[2..4], ["a_kick.wav", "drum-hitnormal.wav"], "then names and instruments with it inside");
    assert_eq!(kick[4..], ["BD_hard.wav", "drum-hitclap.wav", "drum-hitwhistle.wav"], "folder and alias matches stay, last");
    assert_eq!(run(&search("KICK.WAV"))[0], "Kick.wav", "the whole file name counts as exact");

    // A picked order, a path and a wildcard keep the order they had.
    let sorted = MediaQuery { sort_column: SortColumn::Length, ..search("kick") };
    assert_eq!(run(&sorted)[0], "a_kick.wav");
    let down = MediaQuery { sort_direction: SortDirection::Desc, ..search("kick") };
    assert_eq!(run(&down)[0], "kick_punchy.wav");
    assert_eq!(run(&search("Kick Kit/")), ["drum-hitclap.wav", "drum-hitwhistle.wav"]);
    assert_eq!(run(&search("*kick*")), ["a_kick.wav", "drum-hitnormal.wav", "Kick.wav", "kick_punchy.wav"]);
}
