//! The mascot's speech-bubble lines (owner decision 2026-12-11, "Tsundere mascot voice"): a
//! tsundere drum that roasts the developer ("Yoge") whenever something happens in the helper.
//! Lines are built in; no AI runs for them. They show as pink speech bubbles next to the mascot
//! (`bubble.rs`); the bubbles have no audio. (Two short voice clips, `voice.rs`, play on the
//! greeting and on a saved bug; they are not these lines.)
//!
//! Two sets ([`LineSet`]). The TEST set is for the owner's test builds and talks to the developer
//! directly. The PUBLIC set is for beta builds: it reuses the owner's tested TEST lines that talk
//! ABOUT Yoge, plus a few new ones (owner decision, step 2). Every line roasts the developer,
//! never the person who reports the bug. Lines stay ASCII and at most [`MAX_CHARS`] characters, so
//! each fits a bubble.

/// The longest line, in characters.
#[cfg(test)]
pub(crate) const MAX_CHARS: usize = 90;

/// What happened in the helper; each event has its own group of lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Keep the full set of mascot states for animation and line tests.
#[cfg_attr(not(feature = "test-helper"), allow(dead_code))]
pub(crate) enum Event {
    /// A bug report was saved.
    BugSaved,
    /// "Point at it" picked an element.
    Picked,
    /// A UI idea was saved.
    IdeaSaved,
    /// Record or Enter started a clip.
    RecordBegun,
    /// The owner clicked the mascot.
    MascotClicked,
    /// Claude's reply arrived.
    Reply,
    /// A "What to test" item was ticked.
    Ticked,
    /// A "What to test" item was marked broken (the ✗ box).
    StepFailed,
}

/// Which lines the mascot says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LineSet {
    /// The owner's test builds: lines talk to the developer ("Yoge") directly.
    #[default]
    Test,
    /// Beta builds: lines talk to the tester ABOUT Yoge, the developer. No line calls the
    /// tester "Yoge", says "baka" or swears. Test builds preview them with "Beta tester
    /// lines" in the More menu.
    Public,
}

/// How many events there are; sizes the picker's "last line" memory, so a new event cannot index past it.
const EVENT_COUNT: usize = Event::StepFailed as usize + 1;

#[cfg(test)]
pub(crate) const ALL: [Event; 8] =
    [Event::BugSaved, Event::Picked, Event::IdeaSaved, Event::RecordBegun, Event::MascotClicked, Event::Reply, Event::Ticked, Event::StepFailed];

const BUG_SAVED: &[&str] = &[
    "It's not like I wanted to find Yoge's bug... b-baka! It's saved, okay?",
    "Another bug saved. Yoge, did you even run the tests? Hmph.",
    "Bug filed. Yoge's Save button has more bugs than a slider has ticks!",
    "I saved it! N-not for Yoge. For the poor hitsounders. Obviously.",
    "Bug saved. The borrow checker likes Yoge's code more than I do.",
    "Saved! Yoge should frame this one on the wall of shame. Twice.",
    "Hmph. Another one for the pile. Yoge really is hopeless, huh?",
    "Bug saved. At this rate the bug list needs its own green line, Yoge.",
    "It's in the box. Don't look at me like that, Yoge. Go fix it!",
];

const PICKED: &[&str] = &[
    "That one? Of course Yoge broke THAT one. Baka.",
    "I-I'm only pointing because Yoge is too slow to find it himself!",
    "This widget? Yoge laid it out like a 2-star map. Ugh.",
    "Got it. Even egui is embarrassed by what Yoge did here.",
    "Pointed! Yoge, that's not a button, that's a cry for help.",
    "Hmph, found it faster than Yoge finds a custom index. Again.",
    "Locked on. Yoge's padding is off by one. Like always.",
    "This thing? Yoge, even a slider tick knows where it belongs.",
    "Point taken. Yoge mixed up soft and drum sample sets here, didn't he?",
];

const IDEA_SAVED: &[&str] = &[
    "A UI idea? Fine. It's better than anything Yoge came up with.",
    "Idea saved. Not that Yoge will build it before osu! hits v2.",
    "Written down. Yoge, please read it before you touch egui again.",
    "S-saved it! Only because Yoge's design needs all the help it can get.",
    "Good idea. Way too good for Yoge's layout, honestly.",
    "Idea noted. I'll remind Yoge. Loudly. Every day.",
    "Hmph. Smarter than Yoge's last three commits put together.",
    "Saved. Yoge, this is what a layout that makes sense looks like.",
    "Noted! Yoge will say 'later'. Yoge always says 'later'.",
];

const RECORD_BEGUN: &[&str] = &[
    "Rolling! The crime scene is in frame. Yoge's crime, obviously.",
    "Recording? I-I'll watch, but only to laugh at Yoge's bug.",
    "We're rolling. Let's hear Yoge say it works on his machine now.",
    "Lights, camera, Yoge's mistakes! Take ninety-seven.",
    "Recording mode. Even the timing points will testify against Yoge.",
    "Catch it in the act! Yoge can't deny a recording. B-baka.",
    "Ugh, filming Yoge's mess again? Fine. I'm rolling.",
    "Shh, we're rolling. Yoge's bugs get shy when anyone is watching.",
];

const MASCOT_CLICKED: &[&str] = &[
    "W-what?! Don't poke me! Go poke Yoge's broken code instead!",
    "Hmph! I'm a drum, not a stress ball. Blame Yoge for making me.",
    "Stop that! Yoge didn't even give me a sample set. Crap.",
    "Poking me won't fix Yoge's bugs, you know!",
    "Kyaa! Hands off! Unless it's another of Yoge's bugs?",
    "I'm a plain normal-hitnormal and I still sound better than Yoge's code.",
    "What? I'm busy judging Yoge's Rust. It's... a lot.",
    "Again?! I-it's not like I like the attention or anything!",
    "Click me again and I'll put a whistle on every note. Yoge won't notice.",
];

const REPLY: &[&str] = &[
    "Claude answered. Someone smart has to think for Yoge, right?",
    "A reply! Claude fixed more in one message than Yoge did all week.",
    "Claude wrote back. Read it before Yoge breaks something else.",
    "New answer. Claude is patient. Unlike me. Hmph.",
    "Claude replied. It's not like I was waiting too... b-baka!",
    "An answer arrived! Even Claude sighed at Yoge's timing points.",
    "Claude's here. Yoge, take notes. Real ones.",
    "Reply's in. At least someone here understands the borrow checker.",
];

const TICKED: &[&str] = &[
    "One thing tested. Yoge's code survived. I'm... surprised.",
    "Ticked! Don't get cocky, Yoge. There's a whole list left.",
    "Checked off. Huh. Yoge got one right. Mark the calendar.",
    "Tick! It works. Probably by accident, knowing Yoge.",
    "Done! I-I'm not proud of Yoge or anything. Hmph.",
    "Another tick. Yoge, don't touch it now. Just don't.",
    "That one works? Damn, Yoge. Beginner's luck.",
    "Checked. Save kept every line byte-identical? Yoge, is that you?",
];

const STEP_FAILED: &[&str] = &[
    "Broken?! Yoge shipped THAT? Of course he did. Baka.",
    "A cross! Yoge wrote 'it works' in the steps. Liar.",
    "It's broken. You found it, Yoge built it. Guess who's in trouble.",
    "Hmph. Yoge's feature failed. I'm not surprised. Not even a little.",
    "Failed! Yoge, did you test this or just pray to the borrow checker?",
    "Good catch. Yoge's code missed this note like a 2-star player.",
    "Another red cross for Yoge's wall of shame. W-write it down!",
    "Broken on arrival. Yoge, the steps file is not a wish list!",
];

// The PUBLIC set (beta builds). Most lines are the owner's tested TEST lines, word for word; the
// rest are new. Each talks to the tester ABOUT Yoge (the developer), never to the tester as
// Yoge.
const PUBLIC_BUG_SAVED: &[&str] = &[
    "Bug filed. Yoge's Save button has more bugs than a slider has ticks!",
    "I saved it! N-not for Yoge. For the poor hitsounders. Obviously.",
    "Bug saved. The borrow checker likes Yoge's code more than I do.",
    "Saved! Yoge should frame this one on the wall of shame. Twice.",
    "Hmph. Another one for the pile. Yoge really is hopeless, huh?",
    "Thanks for the report! Yoge will fix it. Eventually. Probably. Hmph.",
    "Saved! You did Yoge's job. Again. Hmph.",
    "Got it. Yoge owes you one. Yoge owes everyone one, really.",
];

const PUBLIC_PICKED: &[&str] = &[
    "I-I'm only pointing because Yoge is too slow to find it himself!",
    "This widget? Yoge laid it out like a 2-star map. Ugh.",
    "Got it. Even egui is embarrassed by what Yoge did here.",
    "Hmph, found it faster than Yoge finds a custom index. Again.",
    "Locked on. Yoge's padding is off by one. Like always.",
    "Point taken. Yoge mixed up soft and drum sample sets here, didn't he?",
    "Good eye! Yoge walked past this one a hundred times.",
];

const PUBLIC_IDEA_SAVED: &[&str] = &[
    "A UI idea? Fine. It's better than anything Yoge came up with.",
    "Idea saved. Not that Yoge will build it before osu! hits v2.",
    "S-saved it! Only because Yoge's design needs all the help it can get.",
    "Good idea. Way too good for Yoge's layout, honestly.",
    "Idea noted. I'll remind Yoge. Loudly. Every day.",
    "Hmph. Smarter than Yoge's last three commits put together.",
    "Noted! Yoge will say 'later'. Yoge always says 'later'.",
    "Your idea is in. Don't let Yoge take the credit for it!",
];

const PUBLIC_RECORD_BEGUN: &[&str] = &[
    "Rolling! The crime scene is in frame. Yoge's crime, obviously.",
    "Recording? I-I'll watch, but only to laugh at Yoge's bug.",
    "We're rolling. Let's hear Yoge say it works on his machine now.",
    "Lights, camera, Yoge's mistakes! Take ninety-seven.",
    "Recording mode. Even the timing points will testify against Yoge.",
    "Ugh, filming Yoge's mess again? Fine. I'm rolling.",
    "Shh, we're rolling. Yoge's bugs get shy when anyone is watching.",
];

const PUBLIC_MASCOT_CLICKED: &[&str] = &[
    "W-what?! Don't poke me! Go poke Yoge's broken code instead!",
    "Hmph! I'm a drum, not a stress ball. Blame Yoge for making me.",
    "Poking me won't fix Yoge's bugs, you know!",
    "Kyaa! Hands off! Unless it's another of Yoge's bugs?",
    "I'm a plain normal-hitnormal and I still sound better than Yoge's code.",
    "What? I'm busy judging Yoge's Rust. It's... a lot.",
    "Again?! I-it's not like I like the attention or anything!",
    "Click me again and I'll put a whistle on every note. Yoge won't notice.",
];

const PUBLIC_REPLY: &[&str] = &[
    "Claude answered. Someone smart has to think for Yoge, right?",
    "A reply! Claude fixed more in one message than Yoge did all week.",
    "Claude wrote back. Read it before Yoge breaks something else.",
    "New answer. Claude is patient. Unlike me. Hmph.",
    "An answer arrived! Even Claude sighed at Yoge's timing points.",
];

const PUBLIC_TICKED: &[&str] = &[
    "One thing tested. Yoge's code survived. I'm... surprised.",
    "Checked off. Huh. Yoge got one right. Mark the calendar.",
    "Tick! It works. Probably by accident, knowing Yoge.",
    "Done! I-I'm not proud of Yoge or anything. Hmph.",
    "Ticked! Thanks for testing. Yoge would have skipped it.",
];

const PUBLIC_STEP_FAILED: &[&str] = &[
    "A cross! Yoge wrote 'it works' in the steps. Liar.",
    "It's broken. You found it, Yoge built it. Guess who's in trouble.",
    "Hmph. Yoge's feature failed. I'm not surprised. Not even a little.",
    "Good catch. Yoge's code missed this note like a 2-star player.",
    "Another red cross for Yoge's wall of shame. W-write it down!",
    "Broken? Thank you for telling me. Yoge will hear about this.",
];

impl Event {
    fn slot(self) -> usize {
        self as usize
    }

    /// This event's lines in `set`.
    pub(crate) fn lines(self, set: LineSet) -> &'static [&'static str] {
        match (set, self) {
            (LineSet::Test, Event::BugSaved) => BUG_SAVED,
            (LineSet::Test, Event::Picked) => PICKED,
            (LineSet::Test, Event::IdeaSaved) => IDEA_SAVED,
            (LineSet::Test, Event::RecordBegun) => RECORD_BEGUN,
            (LineSet::Test, Event::MascotClicked) => MASCOT_CLICKED,
            (LineSet::Test, Event::Reply) => REPLY,
            (LineSet::Test, Event::Ticked) => TICKED,
            (LineSet::Test, Event::StepFailed) => STEP_FAILED,
            (LineSet::Public, Event::BugSaved) => PUBLIC_BUG_SAVED,
            (LineSet::Public, Event::Picked) => PUBLIC_PICKED,
            (LineSet::Public, Event::IdeaSaved) => PUBLIC_IDEA_SAVED,
            (LineSet::Public, Event::RecordBegun) => PUBLIC_RECORD_BEGUN,
            (LineSet::Public, Event::MascotClicked) => PUBLIC_MASCOT_CLICKED,
            (LineSet::Public, Event::Reply) => PUBLIC_REPLY,
            (LineSet::Public, Event::Ticked) => PUBLIC_TICKED,
            (LineSet::Public, Event::StepFailed) => PUBLIC_STEP_FAILED,
        }
    }
}

/// Picks a random line of an event's group, never the same line twice in a row in one group
/// (each set keeps its own memory).
/// A small xorshift: no new dependency, and a seed makes it exact in tests.
#[derive(Debug, Clone)]
pub(crate) struct Picker {
    state: u64,
    last: [[Option<usize>; EVENT_COUNT]; 2],
}

impl Default for Picker {
    fn default() -> Picker {
        Picker::new(0x9E37_79B9_7F4A_7C15)
    }
}

impl Picker {
    pub(crate) fn new(seed: u64) -> Picker {
        Picker { state: seed.max(1), last: [[None; EVENT_COUNT]; 2] }
    }

    fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// Mixes `entropy` (for example the egui time's bits) into the state, so runs differ.
    pub(crate) fn stir(&mut self, entropy: u64) {
        self.state = (self.state ^ entropy.wrapping_mul(0x9E37_79B9_7F4A_7C15)).max(1);
    }

    /// A line of `set` for `event`, not the one this group gave last time.
    pub(crate) fn pick(&mut self, set: LineSet, event: Event) -> &'static str {
        let lines = event.lines(set);
        let n = lines.len() as u64;
        debug_assert!(n > 0, "every quip group has at least one line");
        let i = match self.last[set as usize][event.slot()] {
            // One of the other n - 1 lines: skip past the last one.
            Some(last) if n > 1 => {
                let i = (self.next() % (n - 1)) as usize;
                if i >= last { i + 1 } else { i }
            }
            _ => (self.next() % n) as usize,
        };
        self.last[set as usize][event.slot()] = Some(i);
        lines[i]
    }
}

#[cfg(test)]
mod tests {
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
    }

    #[test]
    fn every_line_names_the_developer_yoge_never_onii() {
        // Owner decision (2026-12-12): "Instead of saying Onii-chan, say Yoge."
        for set in SETS {
            let lines: Vec<&str> = ALL.iter().flat_map(|e| e.lines(set).iter().copied()).collect();
            for line in &lines {
                assert!(!line.to_ascii_lowercase().contains("onii"), "{set:?} line still says Onii: {line}");
            }
            assert!(lines.iter().filter(|l| l.contains("Yoge")).count() >= 20, "{set:?}: the drum talks about Yoge");
        }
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

    #[test]
    fn quip_picks_never_repeat_twice_in_a_row_and_reach_every_line() {
        let mut picker = Picker::new(42);
        for (set, event) in SETS.into_iter().flat_map(|set| ALL.map(|event| (set, event))) {
            let mut last = None;
            let mut reached = HashSet::new();
            for _ in 0..2_000 {
                let line = picker.pick(set, event);
                assert!(event.lines(set).contains(&line));
                assert_ne!(Some(line), last, "{set:?} {event:?} repeated a line");
                last = Some(line);
                reached.insert(line);
            }
            assert_eq!(reached.len(), event.lines(set).len(), "{set:?} {event:?}: every line comes up");
        }
    }

    #[test]
    fn quip_groups_remember_their_own_last_line() {
        let mut picker = Picker::new(7);
        let bug = picker.pick(LineSet::Test, Event::BugSaved);
        for _ in 0..50 {
            let _ = picker.pick(LineSet::Test, Event::Reply);
            let _ = picker.pick(LineSet::Public, Event::BugSaved);
        }
        assert_ne!(picker.pick(LineSet::Test, Event::BugSaved), bug, "another group or set in between does not reset the rule");
    }

    #[test]
    fn quip_picker_is_repeatable_for_a_seed() {
        let picks = |seed| {
            let mut p = Picker::new(seed);
            (0..20).map(|_| p.pick(LineSet::Test, Event::MascotClicked)).collect::<Vec<_>>()
        };
        assert_eq!(picks(5), picks(5));
        assert_ne!(picks(5), picks(6), "another seed, other lines");
        let mut zero = Picker::new(0);
        zero.stir(0);
        let _ = zero.pick(LineSet::Test, Event::Ticked); // a zero state would stay zero forever
        assert_ne!(zero.state, 0);
    }

    #[test]
    fn picker_memory_covers_every_event() {
        assert_eq!(ALL.len(), EVENT_COUNT);
        let mut p = Picker::new(7);
        for e in ALL {
            assert!(e.slot() < EVENT_COUNT);
            let _ = p.pick(LineSet::Public, e);
        }
    }
}
