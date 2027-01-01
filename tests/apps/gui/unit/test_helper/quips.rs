use super::*;
use std::collections::HashSet;

const SETS: [LineSet; 2] = [LineSet::Test, LineSet::Public];

#[test]
fn quip_groups_have_lines_that_fit_a_bubble() {
    for set in SETS {
        let mut total = 0;
        let mut seen = HashSet::new();
        for event in ALL {
            let lines = event.lines(set);
            assert!(lines.len() >= 2, "{set:?} {event:?} needs at least 2 lines so it never repeats");
            for line in lines {
                assert!(line.chars().count() <= MAX_CHARS, "{set:?} {event:?} line too long ({}): {line}", line.chars().count());
                assert!(line.is_ascii(), "{set:?} {event:?} line is not ASCII: {line}");
                assert!(!line.trim().is_empty());
                assert!(seen.insert(*line), "{set:?}: line used twice: {line}");
            }
            total += lines.len();
        }
        assert!(total >= 50, "{set:?}: about 50 lines or more: {total}");
    }
    assert_eq!(ALL.iter().map(|e| e.slot()).collect::<HashSet<_>>().len(), ALL.len(), "one slot each");
    assert_eq!(ALL.len(), EVENT_COUNT, "ALL lists every event");
}

#[test]
fn public_lines_roast_only_the_developer_and_reuse_the_tested_lines() {
    // "Yoge, ..." opening a sentence, or "..., Yoge." closing one, calls the reader
    // Yoge: in a beta build that is the tester, not the developer.
    let calls_reader = |line: &str| {
        line.match_indices("Yoge").any(|(i, m)| {
            let (before, after) = (&line[..i], &line[i + m.len()..]);
            let opens = before.is_empty() || [". ", "! ", "? "].iter().any(|p| before.ends_with(p));
            (opens && after.starts_with(',')) || (before.ends_with(", ") && after.chars().next().is_none_or(|c| ".!?,".contains(c)))
        })
    };
    let flagged = ALL.iter().flat_map(|e| e.lines(LineSet::Test)).filter(|l| calls_reader(l)).count();
    assert!(flagged >= 10, "the check finds the TEST set's direct address: {flagged}");
    let mut shared = 0;
    for event in ALL {
        let (public, test) = (event.lines(LineSet::Public), event.lines(LineSet::Test));
        for line in public {
            let lower = line.to_ascii_lowercase();
            assert!(!calls_reader(line), "{event:?} calls the tester Yoge: {line}");
            for word in ["baka", "crap", "damn"] {
                assert!(!lower.contains(word), "{event:?} says {word:?} to a tester: {line}");
            }
        }
        let reused = public.iter().filter(|l| test.contains(l)).count();
        assert!(reused >= 1, "{event:?}: the public set includes the owner's tested lines");
        shared += reused;
    }
    assert!(shared >= 40, "most public lines are tested TEST lines: {shared}");
}
