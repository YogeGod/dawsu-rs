//! One advisory per compatibility issue, collected by the open worker.
use super::{Answer, PartKind, Sample, answer};
use dawsu_osu_format::OsuFile;

pub fn compatibility_warnings(file: &OsuFile) -> Vec<String> {
    let mut warnings = Vec::new();
    if file.timing_points().iter().any(|tp| tp.sample_set() == Some(0)) {
        warnings.push("Timing point sample set 0 plays Soft in osu!stable and Normal in osu!lazer.".into());
    }
    let resolved = answer(file, &[]);
    let mut inherited = std::collections::HashSet::new();
    let explicit = file.hit_objects_shared().iter().any(|o| {
        let Some(h) = o.hit_sample().filter(|h| h.filename.as_ref().is_some_and(|f| !f.is_empty())) else { return false };
        if h.normal_set == 0 {
            inherited.insert(o.line());
        }
        o.hitsound() & 14 != 0 || matches!(h.normal_set, 2 | 3)
    });
    // A filename sample loses its bank when resolved. Reuse its object's timing lookup.
    let inherited_non_normal = !explicit
        && !inherited.is_empty()
        && matches!(&resolved, Answer::Objects(objects) if objects.iter().any(|o| {
            inherited.contains(&o.line) && o.sample_point.as_ref().is_some_and(|p| matches!(p.bank.as_str(), "soft" | "drum"))
        }));
    if explicit || inherited_non_normal {
        warnings.push(
            "Check custom filenames with additions or non-Normal banks in both clients. On circles, osu!stable skips the clap while osu!lazer layers it."
                .into(),
        );
    }
    let Answer::Objects(objects) = resolved else { return warnings };
    let quiet = |s: &Sample| (5..=7).contains(&s.lazer.volume);
    let mut low = false;
    let mut ticks = false;
    for o in objects {
        low |= o.samples.iter().any(quiet);
        if let Some(slider) = o.slider {
            // A 5% slider end is a conventional mute. Other hits at the same time still count.
            low |= slider.tail_samples.iter().any(|s| s.lazer.volume != 5 && quiet(s));
            for part in slider.parts {
                low |= part.samples.iter().any(quiet);
                if part.kind == PartKind::Tick
                    && let Some(base) = o.samples.first()
                {
                    ticks |=
                        part.samples.iter().any(|s| s.lazer.custom_sample_bank() != base.lazer.custom_sample_bank() || s.lazer.volume != base.lazer.volume);
                }
            }
        }
    }
    if ticks {
        warnings.push("Slider ticks change index or volume. osu!stable follows timing changes while osu!lazer uses the slider start.".into());
    }
    if low {
        warnings.push("Some hits are at 5–7%. Check their loudness in both clients before sharing.".into());
    }
    warnings
}
