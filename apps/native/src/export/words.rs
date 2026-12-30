//! The Export window's words.

use super::found::Found;
use dawsu_application::output::HitCounts;
use dawsu_hitsounding::ProblemKind;
use dawsu_hitsounding::copy::MomentOutcome;

/// A row whose read-back check failed.
pub(super) const MISTAKE: &str = "dawsu! made a mistake here, nothing is written";

/// How a status reads: fine, look here, wrong, or by the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Good,
    Warning,
    Error,
    Quiet,
}

impl Tone {
    pub(crate) fn ink(self) -> eframe::egui::Color32 {
        let p = crate::theme::palette();
        match self {
            Tone::Good => p.play,
            Tone::Warning => p.warning,
            Tone::Error => p.error,
            Tone::Quiet => p.muted,
        }
    }
}

/// `00:27.750`, with a minus sign before the song.
pub(super) fn time(ms: f64) -> String {
    if ms < 0.0 { format!("-{}", crate::transport::clock(-ms)) } else { crate::transport::clock(ms) }
}

/// `1,300 hits`.
fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{} {}", crate::start::grouped(count), if count == 1 { one } else { many })
}

pub(super) fn hits(count: usize) -> String {
    counted(count, "hit", "hits")
}

/// "Export to 2 difficulties".
pub(super) fn export_label(count: usize) -> String {
    if count == 0 { "Export".into() } else { format!("Export to {}", counted(count, "difficulty", "difficulties")) }
}

/// The button for an `.osz`, which opens the Save dialog first.
pub(super) const EXPORT_OSZ: &str = "Export .osz…";

/// The row of the new hitsound difficulty while only the cycle range is exported.
pub(super) const WHOLE_ONLY: &str = "only with Whole song";

/// What a row says after the difficulty's name.
pub(super) fn status(found: &Found) -> Vec<(Tone, String)> {
    if found.failed.is_some() {
        return vec![(Tone::Error, MISTAKE.into())];
    }
    if let Some(why) = &found.skipped {
        return vec![(Tone::Quiet, why.clone())];
    }
    let HitCounts { written, left_out, kept, replaced, no_object, .. } = found.hits;
    let fit = match (written, left_out) {
        (0, 0) if kept > 0 => return Vec::new(),
        (0, 0) if no_object + replaced == 0 => return vec![(Tone::Quiet, "no hits to copy".into())],
        (0, 0) => {
            let near = found.nearest_ms.map(|ms| format!("no hits land here, the nearest object is {ms:.0} ms away"));
            return vec![(Tone::Warning, near.unwrap_or_else(|| "this difficulty has no objects".into()))];
        }
        (_, 0) if written > 1 && kept + no_object + replaced == 0 => (Tone::Good, format!("✓ all {}", hits(written))),
        (_, 0) => (Tone::Good, format!("✓ {}", hits(written))),
        _ => (Tone::Warning, format!("{} of {}", crate::start::grouped(written), hits(written + left_out))),
    };
    let mut parts = vec![fit];
    if no_object > 0 {
        parts.push((Tone::Quiet, counted(no_object, "has no object here", "have no object here")));
    }
    if replaced > 0 {
        parts.push((Tone::Quiet, counted(replaced, "gave way to a later hit", "gave way to later hits")));
    }
    parts
}

/// Why some hits are not copied, for the open row. A difficulty with fewer objects is no mistake.
pub(super) fn no_object(hits: &HitCounts) -> Option<String> {
    let count = |n: usize| crate::start::grouped(n);
    let (has, is) = if hits.no_object == 1 { ("has", "is") } else { ("have", "are") };
    let (part, all) = (count(hits.no_object), counted(hits.total(), "hit", "hits"));
    (hits.no_object > 0).then(|| format!("{part} of {all} {has} no object in this difficulty and {is} not copied. That is normal when it has fewer objects."))
}

/// "12 changes of yours kept"
pub(super) fn own_kept(count: usize) -> String {
    counted(count, "change of yours kept", "changes of yours kept")
}

/// "12 changes of yours stay"
pub(super) fn own_stay(count: usize) -> String {
    counted(count, "change of yours stays", "changes of yours stay")
}

/// "3 changes of yours give way to the export."
pub(super) fn own_dropped(count: usize) -> String {
    format!("{}.", counted(count, "change of yours gives way to the export", "changes of yours give way to the export"))
}

/// Before the first Export into a difficulty with hitsounds, or into a folder of its own.
pub(super) fn unknown(count: usize, into_mapset: bool) -> String {
    let has = counted(count, "object here has its own sound or volume", "objects here have their own sound or volume");
    let them = if count == 1 { "it" } else { "them" };
    if into_mapset { format!("{has}. This first Export replaces {them}.") } else { format!("{has}. The copy in the folder does not get {them}.") }
}

/// "2 new objects had their own sound. They get the one of the open difficulty."
pub(super) fn gave_way(count: usize) -> String {
    let had = counted(count, "new object had its own sound. It gets", "new objects had their own sound. They get");
    format!("{had} the one of the open difficulty.")
}

/// Why an object with a change takes none of the new sounds.
pub(super) const OWN_WHOLE: &str = "The new sounds do not go together with your change on one object, so it stays as it is.";
/// A mark for a change of the mapper.
pub(super) const OWN: &str = "You changed this object, so your sounds stay.";

/// Why an object cannot hold a hit, after "2 hits don't fit: ".
pub(super) fn reason(kind: &ProblemKind) -> String {
    match kind {
        ProblemKind::LookupWindowTaken => "another green line or hit is too close".into(),
        ProblemKind::NeedsSampleMix(layers) if layers.is_empty() => "osu! always plays a sound here".into(),
        ProblemKind::NeedsSampleMix(_) => "the sounds need one mixed file, and it has no place here".into(),
        ProblemKind::NeedsGreenLine => "it needs a green line, and it has no place here".into(),
        ProblemKind::BodyVolumeNeedsHead => "the slider start and its slide need different green lines".into(),
        ProblemKind::SliderSoundOnHit(lane) => format!("{} is a slider sound, and osu! plays those only on a slide", dawsu_application::lane_name(lane)),
        ProblemKind::SoundUnavailable(lane) => format!("the file of {} is missing or cannot be read", dawsu_application::lane_name(lane)),
        ProblemKind::NoObject => "there is no object".into(),
        ProblemKind::LineRefused => "this object cannot be changed".into(),
    }
}

/// Why a hit is not copied, for its mark in the small timeline.
pub(super) fn why(outcome: &MomentOutcome) -> String {
    match outcome {
        MomentOutcome::DoesNotFit { reason: kind, .. } => format!("Doesn't fit: {}. The map keeps its sound here.", reason(kind)),
        MomentOutcome::OutsideTolerance { distance_ms, .. } => format!("No object here. The nearest is {distance_ms:.0} ms away."),
        MomentOutcome::NoTarget => "This difficulty has no objects.".into(),
        MomentOutcome::DisplacedByLaterMoment { .. } => "A later hit on the same object goes before it.".into(),
        MomentOutcome::KeptChange { .. } => OWN.into(),
        MomentOutcome::Matched { .. } | MomentOutcome::OnSliderBody { .. } => "Copied".into(),
    }
}

/// "2 hits don't fit: another green line or hit is too close."
pub(super) fn do_not_fit(count: usize, reason: &str) -> String {
    format!("{}: {reason}.", counted(count, "hit doesn't fit", "hits don't fit"))
}

/// "3 other objects keep their sound: …"
pub(super) fn others_keep(count: usize, reason: &str) -> String {
    format!("{}: {reason}.", counted(count, "other object keeps its sound", "other objects keep their sound"))
}

/// What the extra options did, or nothing.
pub(super) fn extras(muted: usize, fallback: usize, kept_from_silent: usize) -> Option<String> {
    let parts = [
        (muted, "slider end muted", "slider ends muted"),
        (fallback, "object without a hit gets the extra sound", "objects without a hit get the extra sound"),
        (kept_from_silent, "hit keeps its sound so it is not silent", "hits keep their sound so they are not silent"),
    ];
    let shown: Vec<_> = parts.into_iter().filter(|(count, ..)| *count > 0).map(|(count, one, many)| counted(count, one, many)).collect();
    (!shown.is_empty()).then(|| shown.join(" · "))
}

/// What holds Export back, said beside the button.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Block {
    pub(super) invalid: bool,
    /// Only the cycle range is wanted, and the markers make none.
    pub(super) no_range: bool,
    /// No difficulty is switched on.
    pub(super) none_on: bool,
    pub(super) writing: bool,
    pub(super) busy: bool,
    pub(super) checking: bool,
    /// The read-back check of a difficulty failed.
    pub(super) failed: bool,
    /// Every difficulty that is on was skipped.
    pub(super) none_written: bool,
}

pub(super) fn blocked(block: Block) -> Option<&'static str> {
    [
        (block.invalid, "Fix the red number in Settings first"),
        (block.no_range, "Fix the cycle range first"),
        (block.none_on, "Switch on a difficulty first"),
        (block.writing, "Exporting…"),
        (block.busy, "Another job is still running"),
        (block.checking, "Checking…"),
        (block.failed, "Switch the difficulty with the mistake off first"),
        (block.none_written, "None of these difficulties can be written"),
    ]
    .into_iter()
    .find_map(|(holds, text)| holds.then_some(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::SongTime;

    fn found(written: usize, left_out: usize, no_object: usize) -> Found {
        Found { hits: HitCounts { written, left_out, no_object, ..HitCounts::default() }, ..Found::default() }
    }

    #[test]
    fn every_case_has_its_own_status() {
        use Tone::*;
        assert_eq!(status(&found(18, 0, 0)), [(Good, "✓ all 18 hits".into())]);
        assert_eq!(status(&found(1, 0, 0)), [(Good, "✓ 1 hit".into())]);
        assert_eq!(status(&found(200, 0, 1300)), [(Good, "✓ 200 hits".into()), (Quiet, "1,300 have no object here".into())]);
        assert_eq!(status(&found(16, 2, 0)), [(Warning, "16 of 18 hits".into())]);
        assert_eq!(status(&found(0, 1, 1)), [(Warning, "0 of 1 hit".into()), (Quiet, "1 has no object here".into())]);
        assert_eq!(status(&Found { nearest_ms: Some(12.4), ..found(0, 0, 5) }), [(Warning, "no hits land here, the nearest object is 12 ms away".into())]);
        assert_eq!(status(&found(0, 0, 5)), [(Warning, "this difficulty has no objects".into())]);
        assert_eq!(status(&found(0, 0, 0)), [(Quiet, "no hits to copy".into())]);
        let mania = Found { skipped: Some("osu!mania difficulty, not supported".into()), ..Found::default() };
        assert_eq!(status(&mania), [(Quiet, "osu!mania difficulty, not supported".into())]);
        assert_eq!(status(&Found { failed: Some("a clap is gone".into()), ..found(18, 0, 0) }), [(Error, MISTAKE.into())]);
        let later = Found { hits: HitCounts { written: 4, replaced: 2, ..HitCounts::default() }, ..Found::default() };
        assert_eq!(status(&later), [(Good, "✓ 4 hits".into()), (Quiet, "2 gave way to later hits".into())]);
    }

    #[test]
    fn missing_objects_are_counted_from_every_hit() {
        assert_eq!(no_object(&HitCounts { written: 4, ..HitCounts::default() }), None);
        let hits = HitCounts { written: 300, left_out: 10, kept: 12, replaced: 6, no_object: 640, others_left_out: 99 };
        assert!(no_object(&hits).unwrap().starts_with("640 of 968 hits have no object in this difficulty and are not copied."), "other objects are not hits");
    }

    #[test]
    fn reasons_are_plain_and_carry_the_distance() {
        let t = SongTime::from_ms(0.0);
        assert_eq!(why(&MomentOutcome::OutsideTolerance { nearest_target: t, distance_ms: 6.0 }), "No object here. The nearest is 6 ms away.");
        let no_room = MomentOutcome::DoesNotFit { target_time: t, target_place: dawsu_hitsounding::Place::NoObject, reason: ProblemKind::LookupWindowTaken };
        assert_eq!(why(&no_room), "Doesn't fit: another green line or hit is too close. The map keeps its sound here.");
        assert_eq!(do_not_fit(2, &reason(&ProblemKind::LookupWindowTaken)), "2 hits don't fit: another green line or hit is too close.");
        assert_eq!(others_keep(1, "x"), "1 other object keeps its sound: x.");
        assert_eq!(extras(0, 0, 0), None);
        assert_eq!(extras(6, 1, 0).as_deref(), Some("6 slider ends muted · 1 object without a hit gets the extra sound"));
        assert_eq!((time(27_750.0).as_str(), time(-250.0).as_str()), ("00:27.750", "-00:00.250"));
    }

    #[test]
    fn the_button_says_how_many_and_what_holds_it_back() {
        assert_eq!([0, 1, 3].map(export_label), ["Export", "Export to 1 difficulty", "Export to 3 difficulties"]);
        assert_eq!(blocked(Block::default()), None);
        assert_eq!(blocked(Block { checking: true, ..Block::default() }), Some("Checking…"));
        assert_eq!(blocked(Block { checking: true, busy: true, ..Block::default() }), Some("Another job is still running"));
        assert_eq!(blocked(Block { none_on: true, checking: true, ..Block::default() }), Some("Switch on a difficulty first"));
        assert_eq!(blocked(Block { writing: true, checking: true, ..Block::default() }), Some("Exporting…"));
        assert_eq!(blocked(Block { failed: true, ..Block::default() }), Some("Switch the difficulty with the mistake off first"));
        assert_eq!(blocked(Block { none_written: true, ..Block::default() }), Some("None of these difficulties can be written"));
    }
}
