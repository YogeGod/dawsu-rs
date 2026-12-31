//! Cases mirror osu!lazer's `osu.Game.Tests/NonVisual/Filtering/FilterQueryParserTest.cs`
//! and `FilterMatchingTest.cs` at `ppy-osu-131fe72`.
use super::super::days_from_civil;
use super::*;

/// 2026-03-31 12:00 UTC.
const NOW: i64 = 1_774_958_400_000;

fn p(q: &str) -> Criteria {
    parse_query(q, NOW)
}

fn term_list(c: &Criteria) -> Vec<(&str, MatchMode)> {
    c.terms.iter().map(|t| (t.term.as_str(), t.mode)).collect()
}

#[test]
fn bare_words_quotes_and_full_phrases() {
    assert_eq!(p("looking for a beatmap").terms.len(), 4);
    let c = p("looking for \"a beatmap\"! like \"this\"");
    assert_eq!(
        term_list(&c),
        [
            ("a beatmap", MatchMode::FullPhrase),
            ("this", MatchMode::IsolatedPhrase),
            ("looking", MatchMode::Substring),
            ("for", MatchMode::Substring),
            ("like", MatchMode::Substring),
        ]
    );
    let c = p("looking for \"circles!\"!");
    assert_eq!(term_list(&c)[0], ("circles!", MatchMode::FullPhrase));
    assert_eq!(c.terms.len(), 3);
    let c = p("\"!");
    assert_eq!(term_list(&c), [("!", MatchMode::IsolatedPhrase)]);
}

#[test]
fn star_ar_hp_od_bpm_ranges() {
    for k in ["star", "stars", "sr"] {
        let c = p(&format!("{k}<4 easy"));
        assert_eq!(c.stars.max, Some(4.0));
        assert_eq!(c.stars.min, None);
        assert_eq!(term_list(&c), [("easy", MatchMode::Substring)]);
    }
    let c = p("stars>=6");
    assert_eq!(c.stars.min, Some(6.0));
    assert!(c.stars.lower_inclusive);
    let c = p("ar>=9 difficult");
    let min = c.ar.min.unwrap();
    assert!(min > 8.9 && min < 9.0 && c.ar.max.is_none());
    for q in ["dr>2 quite specific dr<:6", "hp>2 quite specific hp<=6"] {
        let c = p(q);
        assert_eq!(c.terms.len(), 2);
        assert!(c.hp.min.unwrap() > 2.0 && c.hp.min.unwrap() < 2.1);
        assert!(c.hp.max.unwrap() > 6.0 && c.hp.max.unwrap() < 6.1);
    }
    let c = p("od>4 easy od<8");
    assert!(c.od.min.unwrap() > 4.0 && c.od.max.unwrap() < 8.0 && c.od.max.unwrap() > 7.9);
    let c = p("bpm=200");
    assert_eq!((c.bpm.min, c.bpm.max), (Some(199.5), Some(200.5)));
    let c = p("bpm>:200 gotta go fast");
    assert_eq!((c.bpm.min, c.bpm.max), (Some(199.5), None));
    assert_eq!(c.terms.len(), 3);
    let c = p("cs!=4");
    assert!(c.cs.invert && !c.cs.is_in_range(4.0) && c.cs.is_in_range(5.0));
}

#[test]
fn length_formats_and_tolerance() {
    let ok = [
        ("23s", 23_000.0, 1000.0),
        ("9m", 540_000.0, 60_000.0),
        ("0.25h", 900_000.0, 3_600_000.0),
        ("70", 70_000.0, 1000.0),
        ("7m27s", 447_000.0, 1000.0),
        ("7:27", 447_000.0, 1000.0),
        ("1h2m3s", 3_723_000.0, 1000.0),
        ("1h2m3.5s", 3_723_500.0, 1000.0),
        ("1:2:3", 3_723_000.0, 1000.0),
        ("1:02:03", 3_723_000.0, 1000.0),
        ("6", 6000.0, 1000.0),
        ("6.5", 6500.0, 1000.0),
        ("6.5s", 6500.0, 1000.0),
        ("6.5m", 390_000.0, 60_000.0),
        ("6h5m", 21_900_000.0, 60_000.0),
        ("65m", 3_900_000.0, 60_000.0),
        ("90s", 90_000.0, 1000.0),
        ("80m20s", 4_820_000.0, 1000.0),
        ("1h20s", 3_620_000.0, 1000.0),
    ];
    for (q, ms, scale) in ok {
        let c = p(&format!("length={q} time"));
        assert_eq!(term_list(&c), [("time", MatchMode::Substring)], "{q}");
        assert_eq!(c.length.min, Some(ms - scale / 2.0), "{q}");
        assert_eq!(c.length.max, Some(ms + scale / 2.0), "{q}");
    }
    for q in ["7.5m27s", "7m27", "7m7m7m", "7m70s", "5s6m", "0:", ":0", "0:3:", "3:15.5"] {
        assert!(!p(&format!("length={q} time")).length.has_filter(), "{q}");
    }
    // lazer quirk: an empty value reads as 0 within half an hour.
    let c = p("length:");
    assert_eq!((c.length.min, c.length.max), (Some(-1_800_000.0), Some(1_800_000.0)));
    let c = p("length<3:00");
    assert_eq!(c.length.max, Some(179_500.0));
}

#[test]
fn divisor_ranked_and_submitted_are_checked_then_skipped() {
    let c = p("that's a time signature alright! divisor:12");
    assert_eq!(c.terms.len(), 5);
    assert_eq!(c.skipped, ["divisor"]);
    for q in [
        "ranked<2012",
        "ranked<2012.03",
        "ranked<2012/03/05",
        "ranked<2012-3-5",
        "ranked<=2012",
        "ranked>2012-3-5",
        "ranked>=2012",
        "ranked=2012-03",
        "ranked=2012-03-05",
        "submitted<2012",
        "created<2012-3-5",
        "submitted>=2012/03/05",
    ] {
        let c = p(q);
        assert_eq!(c.skipped.len(), 1, "{q}");
        assert!(c.terms.is_empty(), "{q}");
    }
    for q in [
        "ranked<0",
        "ranked=99999",
        "ranked>=2012-03-05-04",
        "submitted>=2012/03.05-04",
        "created<0",
        "ranked=2012-13",
        "ranked=2011-02-29",
        "ranked<=9999",
        "divisor<nah",
    ] {
        let c = p(q);
        assert!(c.skipped.is_empty(), "{q}");
        assert_eq!(c.terms.len(), 1, "{q} stays search text");
    }
    assert_eq!(p("ranked<9999").skipped, ["ranked"]);
}

#[test]
fn status_sets_follow_enum_order_and_prefixes() {
    let has = |c: &Criteria, v: i8| c.status.contains(v);
    assert!(has(&p("status=r"), 1));
    let c = p("I want the pp status=ranked");
    assert_eq!(c.terms.len(), 4);
    assert!(has(&c, 1) && !has(&c, 2));
    assert_eq!(p("status=ranked status=loved").status, StatusSet(0));
    let c = p("status!=r");
    assert!(!has(&c, 1) && has(&c, 4));
    let c = p("status=ranked,loved");
    assert!(has(&c, 1) && has(&c, 4) && !has(&c, 2));
    let c = p("status>=r");
    assert_eq!(STATUS_VALUES.iter().filter(|&&v| has(&c, v)).count(), 4);
    // Comma lists take only = and !=: not consumed, every status kept.
    assert_eq!(p("status>=r,l").status, StatusSet::ALL);
    // "l" is Loved: .NET lists names by unsigned value, so Loved comes before LocallyModified.
    let c = p("status>r status<l");
    assert_eq!(STATUS_VALUES.iter().filter(|&&v| has(&c, v)).copied().collect::<Vec<_>>(), [2, 3]);
    let c = p("status>r status=loved");
    assert!(has(&c, 4));
    assert_eq!(p("status=noidea").terms.len(), 1);
    assert!(has(&p("status=1"), 1) && !has(&p("status=1"), 2));
}

#[test]
fn text_keywords() {
    for k in ["creator", "author", "mapper"] {
        let c = p(&format!("beatmap specifically by {k}=my_fav"));
        assert_eq!(c.terms.len(), 3);
        assert_eq!(c.creator.term, "my_fav");
    }
    let c = p("find me songs with title=\"a certain title\" please");
    assert_eq!(c.terms.len(), 5);
    assert_eq!((c.title.term.as_str(), c.title.mode), ("a certain title", MatchMode::IsolatedPhrase));
    let c = p("find me songs by artist=singer please");
    assert_eq!((c.artist.term.as_str(), c.artist.mode), ("singer", MatchMode::Substring));
    let c = p("really like artist=\"name with space\" yes");
    assert_eq!(c.terms.len(), 3);
    assert_eq!(c.artist.term, "name with space");
    let c = p("artist=\"The Only One\"!");
    assert!(c.terms.is_empty());
    assert_eq!((c.artist.term.as_str(), c.artist.mode), ("the only one", MatchMode::FullPhrase));
    let c = p("weird artist=double\"quote");
    assert_eq!(c.terms.len(), 1);
    assert_eq!(c.artist.term, "double\"quote");
    assert_eq!(p("artist=><something").artist.term, "><something");
    assert_eq!(p("unrecognised=keyword").terms.len(), 1);
    for q in ["cs=nope", "bpm>=bad"] {
        assert_eq!(p(q).terms.len(), 1, "{q}");
    }
    let c = p("find me songs with source=\"unit tests\" please");
    assert_eq!((c.source.term.as_str(), c.source.mode), ("unit tests", MatchMode::IsolatedPhrase));
    let c = p("tag=\"simple\" tag=\"clean\"!");
    assert_eq!(
        c.tags.iter().map(|t| (t.term.as_str(), t.mode)).collect::<Vec<_>>(),
        [("simple", MatchMode::IsolatedPhrase), ("clean", MatchMode::FullPhrase),]
    );
    // Unicode words are keys too, and every copy of a consumed keyword leaves the text.
    assert_eq!(p("ar>5 x ar>5").terms.len(), 1);
    assert_eq!(p("ゴースト=1").terms.len(), 1);
}

#[test]
fn played_and_lastplayed() {
    for (v, played_match, never_match) in
        [("0", false, true), ("false", false, true), ("no", false, true), ("1", true, false), ("true", true, false), ("yes", true, false)]
    {
        let c = p(&format!("played={v}"));
        assert!(c.last_played.has_filter());
        assert_eq!(c.last_played.is_in_range(NOW), played_match, "{v}");
        assert_eq!(c.last_played.is_in_range(DATE_MIN), never_match, "{v}");
    }
    assert!(p("played!=1").last_played.is_in_range(DATE_MIN));
    for q in ["600", "0.5s", "120m", "48h120s", "10y24M", "10y60d120s", "0y0M2d", "1y1M2d"] {
        assert!(p(&format!("lastplayed<{q} time")).last_played.has_filter(), "{q}");
    }
    for q in [".5s", "7m27", "7m7m7m", "5s6m", "7d7y", "0:3:6", "0:3:", "\"three days\"", "0.1y0.1M2d", "0.99y0.99M2d", ""] {
        assert!(!p(&format!("played<{q} time")).last_played.has_filter(), "played<{q}");
        if !q.is_empty() && !q.starts_with('"') {
            assert!(!p(&format!("lastplayed<{q} time")).last_played.has_filter(), "lastplayed<{q}");
        }
    }
    let c = p("lastplayed>50");
    assert_eq!((c.last_played.min, c.last_played.max), (None, Some(NOW - 50 * DAY_MS)));
    let c = p("lastplayed<50");
    assert_eq!((c.last_played.min, c.last_played.max), (Some(NOW - 50 * DAY_MS), None));
    // 2026-03-31 minus 1 month is 2026-02-28 (the day clamps); then minus 1 year.
    let c = p("lastplayed>1M lastplayed<1y1M");
    let feb28 = days_from_civil(2026, 2, 28) * DAY_MS + 12 * 3_600_000;
    assert_eq!(c.last_played.max, Some(feb28));
    assert_eq!(c.last_played.min, Some(feb28 - 365 * DAY_MS));
    assert!(!p("lastplayed=50").last_played.has_filter());
    assert_eq!(p("lastplayed<10000y").last_played.min, Some(DATE_MIN + 1));
    // Leap day minus a year lands on the 28th.
    let leap = days_from_civil(2024, 2, 29) * DAY_MS;
    assert_eq!(add_months(leap, -12), Some(days_from_civil(2023, 2, 28) * DAY_MS));
    // lazer quirk: a never-played map counts as played long ago.
    assert!(p("lastplayed>5d").last_played.is_in_range(DATE_MIN));
}

#[test]
fn diff_brackets_follow_lazer() {
    let maps = [
        ("Title1", "Diff1"),
        ("Title1", "Diff2"),
        ("My[Favourite]Song", "Expert"),
        ("Title", "My Favourite Diff"),
        ("Another One", "diff ]with [[ brackets]]]"),
        ("Diff in title", "a"),
        ("a", "Diff in diff"),
    ];
    let visible = |q: &str| -> Vec<usize> {
        let c = p(q);
        maps.iter()
            .enumerate()
            .filter(|(_, (title, diff))| {
                let (t, d) = (title.to_lowercase(), diff.to_lowercase());
                c.terms.iter().all(|f| f.matches(&d) || f.matches(&t)) && c.diff.matches(&d)
            })
            .map(|(i, _)| i)
            .collect()
    };
    let cases: [(&str, &[usize]); 19] = [
        ("[1]", &[0]),
        ("[1", &[0]),
        ("My[Favourite", &[2]),
        ("My[Favourite]", &[2]),
        ("My[Favourite]Song", &[2]),
        ("Favourite]", &[2]),
        ("[Diff", &[0, 1, 3, 4, 6]),
        ("[Diff]", &[0, 1, 3, 4, 6]),
        ("[Favourite]", &[3]),
        ("Title1 [Diff]", &[0, 1]),
        ("Title1[Diff]", &[]),
        ("[diff ]with]", &[4]),
        ("[diff ]with [[ brackets]]]]", &[4]),
        ("[Diff in title]", &[]),
        ("[Diff in diff]", &[6]),
        ("diff=Diff", &[0, 1, 3, 4, 6]),
        ("diff=Diff1", &[0]),
        ("diff=\"Diff\"", &[3, 4, 6]),
        ("diff=!\"Diff\"", &[]),
    ];
    for (q, want) in cases {
        assert_eq!(visible(q), want, "{q}");
    }
}

#[test]
fn text_filter_matching_like_lazer() {
    // FilterMatchingTest's example beatmap, lowercased fields.
    let fields =
        ["the artist", "check unicode too", "title goes here", "titleunicode goes here", "the author", "unit tests", "look for tags too", "version as well"];
    let shown = |q: &str| {
        let c = p(q);
        c.terms.iter().all(|t| fields.iter().any(|f| t.matches(f)))
    };
    for (q, filtered) in [
        ("artist", false),
        ("artist title author", false),
        ("an artist", true),
        ("tags too", false),
        ("version", false),
        ("an auteur", true),
        ("unit", false),
        ("\"artist\"", false),
        ("\"arti\"", true),
        ("\"artist title author\"", true),
        ("\"artist\" \"title\" \"author\"", false),
        ("\"an artist\"", true),
        ("\"tags too\"", false),
        ("\"tags to\"", true),
        ("\"version\"", false),
        ("\"an auteur\"", true),
        ("\"Artist\"!", true),
        ("\"The Artist\"!", false),
        ("\"the artist\"!", false),
        ("\"unit tests\"!", false),
        ("\"\\\"", true),
    ] {
        assert_eq!(!shown(q), filtered, "{q}");
    }
    let title = "the artist \"quoted words\"";
    for (q, filtered) in [("\"quoted words\"", false), ("\"the artist\"", false), ("\"unknown\"", true)] {
        assert_eq!(!p(q).terms.iter().all(|t| t.matches(title)), filtered, "{q}");
    }
    let mut f = TextFilter::new("artist");
    f.exclude = true;
    assert!(!f.matches("the artist"));
    assert!(f.matches(""));
}
