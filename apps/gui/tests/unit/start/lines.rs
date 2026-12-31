use super::*;

fn list(recent: usize, found: usize, open: Option<(Section, usize, f32)>) -> Lines {
    let blocks = [
        Block::Heading(Section::Recent),
        Block::Songs { section: Section::Recent, count: recent },
        Block::Heading(Section::Found),
        Block::Songs { section: Section::Found, count: found },
    ];
    Lines::new(blocks, open)
}

fn shown(lines: &Lines, from: f32, to: f32) -> Vec<(Section, Range<usize>)> {
    lines
        .visible(from, to)
        .filter_map(|(_, block, rows)| match block {
            Block::Songs { section, .. } if !rows.is_empty() => Some((*section, rows)),
            _ => None,
        })
        .collect()
}

#[test]
fn only_the_rows_on_screen_of_a_huge_library() {
    let lines = list(4, 20_000, None);
    assert_eq!(lines.height, 2.0 * HEADING_H + 20_004.0 * ROW_H);
    assert_eq!(shown(&lines, 0.0, 800.0), [(Section::Recent, 0..4), (Section::Found, 0..13)]);
    let deep = lines.song(Section::Found, 12_345).unwrap().0;
    assert_eq!(shown(&lines, deep, deep + 800.0), [(Section::Found, 12_345..12_364)]);
    let end = lines.height;
    assert_eq!(shown(&lines, end - 44.0, end), [(Section::Found, 19_999..20_000)]);
}

#[test]
fn every_row_on_screen_is_listed_with_a_tall_one_open() {
    for (section, at) in [(Section::Recent, 0), (Section::Recent, 3), (Section::Found, 0), (Section::Found, 7), (Section::Found, 29)] {
        let lines = list(4, 30, Some((section, at, 326.5)));
        let songs = (0..4).map(|i| (Section::Recent, i)).chain((0..30).map(|i| (Section::Found, i)));
        let places: Vec<_> = songs.map(|(s, i)| (s, i, lines.song(s, i).unwrap())).collect();
        for pair in places.windows(2).filter(|p| p[0].0 == p[1].0) {
            assert!((pair[0].2.0 + pair[0].2.1 - pair[1].2.0).abs() < 0.01, "rows touch: {pair:?}");
        }
        let mut from = 0.0;
        while from < lines.height {
            let to = from + 300.0;
            let listed = shown(&lines, from, to);
            for (s, i, (top, h)) in &places {
                let on_screen = top + h > from + 0.1 && *top < to - 0.1;
                let is_listed = listed.iter().any(|(section, rows)| section == s && rows.contains(i));
                assert!(!on_screen || is_listed, "{s:?} {i} at {top} is on screen {from}..{to} but not in {listed:?}");
                // At most one row too many at each end.
                assert!(!is_listed || (top + h > from - 2.0 * ROW_H && *top < to + 2.0 * ROW_H), "{s:?} {i} is far off screen");
            }
            from += 37.0;
        }
    }
}

#[test]
fn an_open_song_that_is_filtered_out_takes_no_room() {
    assert_eq!(list(0, 3, Some((Section::Found, 9, 300.0))).height, list(0, 3, None).height);
    assert_eq!(list(0, 3, None).song(Section::Found, 3), None);
}
