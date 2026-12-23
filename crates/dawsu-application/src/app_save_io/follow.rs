//! When a map opens that osu! saved since the last Save here: puts what that Save stored about it
//! onto the changed file, and says what osu! changed. Nothing is written.

use crate::gain_recovery::{self, follow};
use crate::project::{Project, SessionSettings, circles_by_time};
use crate::{Document, OpenNote};
use dawsu_foundation::digest::sha256_hex;
use std::collections::BTreeSet;
use std::path::Path;

/// How many times a message names before it only counts the rest.
const NAMED: usize = 5;

/// What became of the stored records of an opened map.
pub(super) struct Followed {
    /// By how many ms osu! moved the whole map.
    pub(super) step: i64,
    layers: Result<follow::Layers, String>,
    /// Names the left-out hits that osu! changed, when the others are put back.
    pub(super) left_out: Option<String>,
}

impl Default for Followed {
    fn default() -> Self {
        Self { step: 0, layers: Ok(follow::Layers::default()), left_out: None }
    }
}

/// Finds the circles dawsu! made, the layered hits and the left-out hits of the last Save on the
/// opened map. `document` still holds the hits as the map plays them. A recovery copy that brings
/// its own last Save (`opens_last_save` is false) only needs the circles.
pub(super) fn follow(document: &mut Document, project: Option<&mut Project>, opens_last_save: bool) -> Followed {
    let Some(settings) = project.map(|project| &mut project.settings) else { return Followed::default() };
    if !opens_last_save {
        if document.owned_hs_circles.is_empty()
            && let Some(circles) = &settings.hs_circle_ownership
        {
            document.owned_hs_circles = circles.verified_lines(&document.compile_base);
        }
        return Followed::default();
    }
    let digest = sha256_hex(document.file.original_bytes());
    let circles = settings.hs_circle_ownership.as_ref();
    let changed = circles.is_some_and(|circles| !circles.is_for(&document.file))
        || settings.gain_recovery.as_ref().is_some_and(|layers| layers.is_elsewhere(&digest))
        || settings.unwritten.as_ref().is_some_and(|left_out| left_out.is_elsewhere(&digest))
        || settings.sound_sets.as_ref().is_some_and(|links| links.for_digest(&digest).is_none() && !links.is_empty());
    let step = if changed { step(document, settings) } else { 0 };
    if document.owned_hs_circles.is_empty()
        && let Some(circles) = circles
    {
        document.owned_hs_circles = circles.followed_lines(&document.file, step);
    }
    let left_out = settings.unwritten.as_mut().and_then(|left_out| left_out.follow(document, step));
    let layers = settings.gain_recovery.as_mut().map_or_else(|| Ok(follow::Layers::default()), |layers| layers.follow(document, step));
    if let Ok(layers) = &layers {
        document.owned_hs_circles.extend(&layers.owned);
    }
    Followed { step, layers, left_out }
}

fn step(document: &Document, settings: &SessionSettings) -> i64 {
    let mut recorded: Vec<_> = settings.gain_recovery.iter().flat_map(|layers| layers.points()).collect();
    recorded.extend(settings.unwritten.iter().flat_map(|left_out| left_out.points()));
    // A circle whose hits are recorded, too, is one witness and not two.
    let hits: BTreeSet<_> = recorded.iter().map(|point| point.time.round() as i64).collect();
    let circle = |time: i64| follow::Point { time: time as f64, key: follow::Key::Circle };
    let circles = settings.hs_circle_ownership.iter().flat_map(|circles| circles.times());
    recorded.extend(circles.filter(|time| !hits.contains(time)).map(|time| circle(*time)));
    let (mut now, _) = follow::hit_points(document.composer.hitsounds());
    now.extend(circles_by_time(&document.file).into_keys().map(circle));
    follow::step(&recorded, &now)
}

impl Followed {
    /// Puts the layered hits of the last Save back. `recovering`: unsaved work opens over them,
    /// so nothing is said about them.
    pub(super) fn restore_layers(&self, document: &mut Document, project: Option<&Project>, defaults: &Path, recovering: bool, warnings: &mut Vec<String>) {
        let Some(record) = project.and_then(|project| project.settings.gain_recovery.as_ref()) else { return };
        let result = match &self.layers {
            Err(error) => Err(error.clone()),
            // Nothing to put back: `note` says so. Hits inside one ms pause Save below instead.
            Ok(layers) if !layers.missed.is_empty() && !record.has_followed() && !record.has_collisions() => return,
            Ok(_) => gain_recovery::restore(document, record, defaults),
        };
        let Err(error) = result else { return };
        if recovering {
            return;
        }
        if self.layers.is_err() || record.has_collisions() || record.has_authored_for(document.file.original_bytes()) {
            let message = format!("Save paused to protect editable hits. {error}. Restore the original samples and reopen this difficulty.");
            warnings.push(message.clone());
            document.project_save_block = Some(message);
        }
        warnings.push(format!("Editable hit gains could not be restored: {error}"));
    }

    /// What osu! changed about the layered hits, for a message that stays. `rest_is_fine`: nothing
    /// else of the last Save is missing.
    pub(super) fn note(&self, document: &Document, project: Option<&Project>, rest_is_fine: bool) -> Option<OpenNote> {
        let missed = &self.layers.as_ref().ok().filter(|_| document.project_save_block.is_none())?.missed;
        if missed.is_empty() {
            return None;
        }
        if !project.and_then(|project| project.settings.gain_recovery.as_ref()).is_some_and(|record| record.has_followed()) {
            return Some(OpenNote {
                title: "Your layered hits were not put back".into(),
                body: "These hits are different in osu! now, so dawsu! plays what osu! saved. A copy of your version is kept when you Save.".into(),
            });
        }
        let mut times = missed.clone();
        times.sort_by(f64::total_cmp);
        let mut named = times.iter().take(NAMED).map(|time| dawsu_sound_sets::links::clock(*time)).collect::<Vec<_>>().join(", ");
        if times.len() > NAMED {
            named.push_str(&format!(" and {} more", times.len() - NAMED));
        }
        let (hits, they, play) = if times.len() == 1 { ("hit", "It", "plays") } else { ("hits", "They", "play") };
        let rest = if rest_is_fine { " All other hits are as you left them." } else { "" };
        Some(OpenNote {
            title: format!("{} {hits} changed in osu!", times.len()),
            body: format!("{they} now {play} what osu! saved, without your layers: {named}.{rest}"),
        })
    }
}
