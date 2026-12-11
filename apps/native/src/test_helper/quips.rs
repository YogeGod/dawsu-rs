//! The mascot's speech-bubble lines (owner decision 2026-12-11, "Tsundere mascot voice"): a
//! tsundere drum that roasts the developer ("Onii-sama") whenever something happens in the helper.
//! Lines are built in; no AI runs for them. They show as pink speech bubbles next to the mascot
//! (`bubble.rs`); there is no audio and no voice.
//!
//! **This is the TEST set** for the owner's test builds. The public (beta) set comes later and will
//! include these lines once the owner has tested them (owner decision). Every line roasts the
//! developer, never the person who reports the bug. Lines stay ASCII and at most [`MAX_CHARS`]
//! characters, so each fits a bubble.

/// The longest line, in characters.
#[cfg(test)]
pub(crate) const MAX_CHARS: usize = 90;

/// What happened in the helper; each event has its own group of lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// How many events there are; sizes the picker's "last line" memory, so a new event cannot index past it.
const EVENT_COUNT: usize = Event::StepFailed as usize + 1;

#[cfg(test)]
pub(crate) const ALL: [Event; 8] =
    [Event::BugSaved, Event::Picked, Event::IdeaSaved, Event::RecordBegun, Event::MascotClicked, Event::Reply, Event::Ticked, Event::StepFailed];

const BUG_SAVED: &[&str] = &[
    "It's not like I wanted to find Onii-sama's bug... b-baka! It's saved, okay?",
    "Another bug saved. Onii-sama, did you even run the tests? Hmph.",
    "Bug filed. Onii-sama's Save button has more bugs than a slider has ticks!",
    "I saved it! N-not for Onii-sama. For the poor hitsounders. Obviously.",
    "Bug saved. The borrow checker likes Onii-sama's code more than I do.",
    "Saved! Onii-sama should frame this one on the wall of shame. Twice.",
    "Hmph. Another one for the pile. Onii-sama really is hopeless, huh?",
    "Bug saved. At this rate the bug list needs its own green line, Onii-sama.",
    "It's in the box. Don't look at me like that, Onii-sama. Go fix it!",
];

const PICKED: &[&str] = &[
    "That one? Of course Onii-sama broke THAT one. Baka.",
    "I-I'm only pointing because Onii-sama is too slow to find it himself!",
    "This widget? Onii-sama laid it out like a 2-star map. Ugh.",
    "Got it. Even egui is embarrassed by what Onii-sama did here.",
    "Pointed! Onii-sama, that's not a button, that's a cry for help.",
    "Hmph, found it faster than Onii-sama finds a custom index. Again.",
    "Locked on. Onii-sama's padding is off by one. Like always.",
    "This thing? Onii-sama, even a slider tick knows where it belongs.",
    "Point taken. Onii-sama mixed up soft and drum sample sets here, didn't he?",
];

const IDEA_SAVED: &[&str] = &[
    "A UI idea? Fine. It's better than anything Onii-sama came up with.",
    "Idea saved. Not that Onii-sama will build it before osu! hits v2.",
    "Written down. Onii-sama, please read it before you touch egui again.",
    "S-saved it! Only because Onii-sama's design needs all the help it can get.",
    "Good idea. Way too good for Onii-sama's layout, honestly.",
    "Idea noted. I'll remind Onii-sama. Loudly. Every day.",
    "Hmph. Smarter than Onii-sama's last three commits put together.",
    "Saved. Onii-sama, this is what a layout that makes sense looks like.",
    "Noted! Onii-sama will say 'later'. Onii-sama always says 'later'.",
];

const RECORD_BEGUN: &[&str] = &[
    "Rolling! The crime scene is in frame. Onii-sama's crime, obviously.",
    "Recording? I-I'll watch, but only to laugh at Onii-sama's bug.",
    "We're rolling. Let's hear Onii-sama say it works on his machine now.",
    "Lights, camera, Onii-sama's mistakes! Take ninety-seven.",
    "Recording mode. Even the timing points will testify against Onii-sama.",
    "Catch it in the act! Onii-sama can't deny a recording. B-baka.",
    "Ugh, filming Onii-sama's mess again? Fine. I'm rolling.",
    "Shh, we're rolling. Onii-sama's bugs get shy when anyone is watching.",
];

const MASCOT_CLICKED: &[&str] = &[
    "W-what?! Don't poke me! Go poke Onii-sama's broken code instead!",
    "Hmph! I'm a drum, not a stress ball. Blame Onii-sama for making me.",
    "Stop that! Onii-sama didn't even give me a sample set. Crap.",
    "Poking me won't fix Onii-sama's bugs, you know!",
    "Kyaa! Hands off! Unless it's another of Onii-sama's bugs?",
    "I'm a plain normal-hitnormal and I still sound better than Onii-sama's code.",
    "What? I'm busy judging Onii-sama's Rust. It's... a lot.",
    "Again?! I-it's not like I like the attention or anything!",
    "Click me again and I'll put a whistle on every note. Onii-sama won't notice.",
];

const REPLY: &[&str] = &[
    "Claude answered. Someone smart has to think for Onii-sama, right?",
    "A reply! Claude fixed more in one message than Onii-sama did all week.",
    "Claude wrote back. Read it before Onii-sama breaks something else.",
    "New answer. Claude is patient. Unlike me. Hmph.",
    "Claude replied. It's not like I was waiting too... b-baka!",
    "An answer arrived! Even Claude sighed at Onii-sama's timing points.",
    "Claude's here. Onii-sama, take notes. Real ones.",
    "Reply's in. At least someone here understands the borrow checker.",
];

const TICKED: &[&str] = &[
    "One thing tested. Onii-sama's code survived. I'm... surprised.",
    "Ticked! Don't get cocky, Onii-sama. There's a whole list left.",
    "Checked off. Huh. Onii-sama got one right. Mark the calendar.",
    "Tick! It works. Probably by accident, knowing Onii-sama.",
    "Done! I-I'm not proud of Onii-sama or anything. Hmph.",
    "Another tick. Onii-sama, don't touch it now. Just don't.",
    "That one works? Damn, Onii-sama. Beginner's luck.",
    "Checked. Save kept every line byte-identical? Onii-sama, is that you?",
];

const STEP_FAILED: &[&str] = &[
    "Broken?! Onii-sama shipped THAT? Of course he did. Baka.",
    "A cross! Onii-sama wrote 'it works' in the steps. Liar.",
    "It's broken. You found it, Onii-sama built it. Guess who's in trouble.",
    "Hmph. Onii-sama's feature failed. I'm not surprised. Not even a little.",
    "Failed! Onii-sama, did you test this or just pray to the borrow checker?",
    "Good catch. Onii-sama's code missed this note like a 2-star player.",
    "Another red cross for Onii-sama's wall of shame. W-write it down!",
    "Broken on arrival. Onii-sama, the steps file is not a wish list!",
];

impl Event {
    fn slot(self) -> usize {
        self as usize
    }

    /// This event's lines.
    pub(crate) fn lines(self) -> &'static [&'static str] {
        match self {
            Event::BugSaved => BUG_SAVED,
            Event::Picked => PICKED,
            Event::IdeaSaved => IDEA_SAVED,
            Event::RecordBegun => RECORD_BEGUN,
            Event::MascotClicked => MASCOT_CLICKED,
            Event::Reply => REPLY,
            Event::Ticked => TICKED,
            Event::StepFailed => STEP_FAILED,
        }
    }
}

/// Picks a random line of an event's group, never the same line twice in a row in one group.
/// A small xorshift: no new dependency, and a seed makes it exact in tests.
#[derive(Debug, Clone)]
pub(crate) struct Picker {
    state: u64,
    last: [Option<usize>; EVENT_COUNT],
}

impl Default for Picker {
    fn default() -> Picker {
        Picker::new(0x9E37_79B9_7F4A_7C15)
    }
}

impl Picker {
    pub(crate) fn new(seed: u64) -> Picker {
        Picker { state: seed.max(1), last: [None; EVENT_COUNT] }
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

    /// A line for `event`, not the one this group gave last time.
    pub(crate) fn pick(&mut self, event: Event) -> &'static str {
        let lines = event.lines();
        let n = lines.len() as u64;
        debug_assert!(n > 0, "every quip group has at least one line");
        let i = match self.last[event.slot()] {
            // One of the other n - 1 lines: skip past the last one.
            Some(last) if n > 1 => {
                let i = (self.next() % (n - 1)) as usize;
                if i >= last { i + 1 } else { i }
            }
            _ => (self.next() % n) as usize,
        };
        self.last[event.slot()] = Some(i);
        lines[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn quip_groups_have_lines_that_fit_a_bubble() {
        let mut total = 0;
        let mut seen = HashSet::new();
        for event in ALL {
            let lines = event.lines();
            assert!(lines.len() >= 2, "{event:?} needs at least 2 lines so it never repeats");
            for line in lines {
                assert!(line.chars().count() <= MAX_CHARS, "{event:?} line too long ({}): {line}", line.chars().count());
                assert!(line.is_ascii(), "{event:?} line is not ASCII: {line}");
                assert!(!line.trim().is_empty());
                assert!(seen.insert(*line), "line used twice: {line}");
            }
            total += lines.len();
        }
        assert!(total >= 60, "about 60 lines: {total}");
        assert_eq!(ALL.iter().map(|e| e.slot()).collect::<HashSet<_>>().len(), ALL.len(), "one slot each");
    }

    #[test]
    fn quip_picks_never_repeat_twice_in_a_row_and_reach_every_line() {
        let mut picker = Picker::new(42);
        for event in ALL {
            let mut last = None;
            let mut reached = HashSet::new();
            for _ in 0..2_000 {
                let line = picker.pick(event);
                assert!(event.lines().contains(&line));
                assert_ne!(Some(line), last, "{event:?} repeated a line");
                last = Some(line);
                reached.insert(line);
            }
            assert_eq!(reached.len(), event.lines().len(), "{event:?}: every line comes up");
        }
    }

    #[test]
    fn quip_groups_remember_their_own_last_line() {
        let mut picker = Picker::new(7);
        let bug = picker.pick(Event::BugSaved);
        for _ in 0..50 {
            let _ = picker.pick(Event::Reply);
        }
        assert_ne!(picker.pick(Event::BugSaved), bug, "another group in between does not reset the rule");
    }

    #[test]
    fn quip_picker_is_repeatable_for_a_seed() {
        let picks = |seed| {
            let mut p = Picker::new(seed);
            (0..20).map(|_| p.pick(Event::MascotClicked)).collect::<Vec<_>>()
        };
        assert_eq!(picks(5), picks(5));
        assert_ne!(picks(5), picks(6), "another seed, other lines");
        let mut zero = Picker::new(0);
        zero.stir(0);
        let _ = zero.pick(Event::Ticked); // a zero state would stay zero forever
        assert_ne!(zero.state, 0);
    }

    #[test]
    fn picker_memory_covers_every_event() {
        assert_eq!(ALL.len(), EVENT_COUNT);
        let mut p = Picker::new(7);
        for e in ALL {
            assert!(e.slot() < EVENT_COUNT);
            let _ = p.pick(e);
        }
    }
}
